//! Clarion's realtime socket. There are no short-lived tokens, so the key stays on the backend and
//! the socket passes through it.
//!
//! The GPU behind the socket goes to sleep after half a minute without work and then answers
//! `ready` only after about ten seconds, sometimes never. Audio waits here until then and goes out
//! in order. If the user has already let go by then there is no point in keeping them waiting:
//! this gives up so the fallback can answer. The attempt itself has already woken the GPU for
//! the next dictation.

use crate::protocol::pcm_bytes;
use crate::redact::redact;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use yozma_core::ErrorCode;
use yozma_core::audio::wipe_samples;
use yozma_core::ports::{SttEvent, SttEvents, SttFailure, SttProvider, SttRequest, SttSession};

const STOP: &str = r#"{"type":"stop"}"#;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

pub type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
pub type SocketFuture = Pin<Box<dyn Future<Output = Result<Socket, SttFailure>> + Send>>;

/// Where the socket comes from: the backend for real users.
pub trait SocketSource: Send + Sync + 'static {
    fn connect(&self) -> SocketFuture;
}

#[derive(Debug)]
pub enum ConnectError {
    /// Whoever answered said no. The reason travels in a header, because a client whose handshake
    /// was refused gets no reliable body. The caller knows what the code means.
    Rejected {
        status: u16,
        code: Option<String>,
    },
    Failed(SttFailure),
}

const ERROR_HEADER: &str = "x-yozma-error";

/// Opens a socket with a bearer token in a header, where it cannot end up in a logged URL.
pub async fn connect_with_bearer(url: &str, token: &str) -> Result<Socket, ConnectError> {
    let failed = |detail: String| ConnectError::Failed(SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail });
    let mut request = url.into_client_request().map_err(|error| failed(redact(&error.to_string())))?;
    let header = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| failed("unusable token".into()))?;
    request.headers_mut().insert("authorization", header);
    let connected = tokio::time::timeout(CONNECT_TIMEOUT, crate::net::connect_socket(request)).await;
    match connected {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(tungstenite::Error::Http(response))) => {
            let code = response.headers().get(ERROR_HEADER).and_then(|value| value.to_str().ok()).map(String::from);
            Err(ConnectError::Rejected { status: response.status().as_u16(), code })
        }
        // The network itself, and the other route goes over the same network.
        Ok(Err(error @ (tungstenite::Error::Io(_) | tungstenite::Error::Tls(_)))) => {
            Err(ConnectError::Failed(SttFailure { code: ErrorCode::NetOffline, try_fallback: false, detail: redact(&error.to_string()) }))
        }
        Ok(Err(error)) => Err(failed(redact(&error.to_string()))),
        Err(_) => Err(ConnectError::Failed(SttFailure {
            code: ErrorCode::SttTimeout,
            try_fallback: true,
            detail: "connecting took too long".into(),
        })),
    }
}

#[derive(Debug, Clone)]
pub struct ClarionConfig {
    /// By now an awake GPU has answered. Measured 210-652 ms directly and 725-1030 ms through a
    /// local Worker, so this leaves room for the real one.
    pub awake_within: Duration,
    /// A sleeping GPU has never answered before this: 8.1 s at the very least, 9.6 s usually.
    pub wakes_after: Duration,
    /// Once it is due, how much longer a user who has let go is kept waiting for it.
    pub ready_grace: Duration,
    /// How long `ready` may take at all, while they are still talking.
    pub ready_limit: Duration,
}

impl Default for ClarionConfig {
    fn default() -> Self {
        Self {
            awake_within: Duration::from_millis(2_500),
            wakes_after: Duration::from_millis(6_500),
            ready_grace: Duration::from_millis(1_500),
            ready_limit: Duration::from_secs(60),
        }
    }
}

impl ClarionConfig {
    /// How long to go on waiting for `ready` when the user lets go this long after connecting.
    /// Asleep and far from awake, the wait would be for nothing: the fallback answers at once.
    fn wait_after_release(&self, connecting_for: Duration) -> Duration {
        if connecting_for < self.awake_within {
            self.awake_within - connecting_for
        } else if connecting_for < self.wakes_after {
            Duration::ZERO
        } else {
            self.ready_grace
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ServerMessage {
    Ready,
    Final {
        utterance: u64,
        text: String,
    },
    Done,
    /// Not in Clarion's documentation, seen with `idle_timeout`. `done` and a close follow it.
    Error {
        code: String,
    },
    /// `partial`, sound events and anything added later.
    Other,
}

fn parse_server_message(bytes: &[u8]) -> Option<ServerMessage> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    Some(match value["type"].as_str()? {
        "ready" => ServerMessage::Ready,
        "final" => ServerMessage::Final {
            utterance: value["utterance"].as_u64().unwrap_or(0),
            text: value["text"].as_str().unwrap_or_default().to_string(),
        },
        "done" => ServerMessage::Done,
        "error" => ServerMessage::Error { code: value["code"].as_str().unwrap_or_default().to_string() },
        _ => ServerMessage::Other,
    })
}

pub struct ClarionRealtime {
    config: ClarionConfig,
    source: Arc<dyn SocketSource>,
    runtime: Handle,
}

impl ClarionRealtime {
    pub fn new(config: ClarionConfig, source: Arc<dyn SocketSource>, runtime: Handle) -> Self {
        Self { config, source, runtime }
    }
}

enum Command {
    Audio(Vec<i16>),
    Finish,
}

struct ClarionSession {
    commands: mpsc::UnboundedSender<Command>,
    task: AbortHandle,
}

impl SttSession for ClarionSession {
    fn push(&mut self, samples: &[i16]) {
        let _ = self.commands.send(Command::Audio(samples.to_vec()));
    }

    fn finish(&mut self) {
        let _ = self.commands.send(Command::Finish);
    }
}

impl Drop for ClarionSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl SttProvider for ClarionRealtime {
    fn name(&self) -> &str {
        "clarion-realtime"
    }

    fn model(&self) -> &str {
        "uzasr-large"
    }

    fn open(&self, _request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        // Neither language hints nor a vocabulary: the API has no such parameters.
        let (commands, incoming) = mpsc::unbounded_channel();
        let config = self.config.clone();
        let source = self.source.clone();
        let task = self.runtime.spawn(async move {
            match drive(config, source, incoming, events.clone()).await {
                Ok(text) => events(SttEvent::Final(text)),
                Err(failure) => events(SttEvent::Failed(failure)),
            }
        });
        Box::new(ClarionSession { commands, task: task.abort_handle() })
    }
}

/// Audio that arrived before the socket was ready. Wiped whichever way this ends.
#[derive(Default)]
struct Held(Vec<Vec<i16>>);

impl Drop for Held {
    fn drop(&mut self) {
        for samples in &mut self.0 {
            wipe_samples(samples);
        }
    }
}

fn close_failure(frame: Option<&CloseFrame>) -> SttFailure {
    // What Clarion says here is about our key, our balance or its GPU, never about the person.
    let detail = frame
        .map_or_else(|| "connection closed".to_string(), |frame| redact(&format!("closed: {} {}", u16::from(frame.code), frame.reason)));
    SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail }
}

fn dropped(error: &tungstenite::Error) -> SttFailure {
    SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: redact(&error.to_string()) }
}

fn message_bytes(message: &Message) -> Option<&[u8]> {
    match message {
        Message::Text(text) => Some(text.as_bytes()),
        Message::Binary(bytes) => Some(bytes),
        _ => None,
    }
}

async fn send_audio(socket: &mut Socket, mut samples: Vec<i16>) -> Result<(), SttFailure> {
    let bytes = pcm_bytes(&samples);
    wipe_samples(&mut samples);
    socket.send(Message::binary(bytes)).await.map_err(|error| dropped(&error))
}

async fn send_stop(socket: &mut Socket) -> Result<(), SttFailure> {
    socket.send(Message::text(STOP)).await.map_err(|error| dropped(&error))
}

/// Connects and waits for `ready`: both are slow, and the second one much more so.
async fn open_ready(source: &dyn SocketSource) -> Result<Socket, SttFailure> {
    let mut socket = source.connect().await?;
    loop {
        match socket.next().await {
            Some(Ok(Message::Close(frame))) => return Err(close_failure(frame.as_ref())),
            Some(Ok(message)) => {
                if message_bytes(&message).and_then(parse_server_message) == Some(ServerMessage::Ready) {
                    return Ok(socket);
                }
            }
            Some(Err(error)) => return Err(dropped(&error)),
            None => return Err(close_failure(None)),
        }
    }
}

async fn drive(
    config: ClarionConfig,
    source: Arc<dyn SocketSource>,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: SttEvents,
) -> Result<String, SttFailure> {
    let mut held = Held::default();
    let mut finished = false;
    let started = tokio::time::Instant::now();
    let mut give_up_at = started + config.ready_limit;

    let opening = open_ready(source.as_ref());
    tokio::pin!(opening);
    let mut socket = loop {
        tokio::select! {
            biased;
            opened = &mut opening => break opened?,
            command = commands.recv(), if !finished => match command {
                Some(Command::Audio(samples)) => held.0.push(samples),
                Some(Command::Finish) => {
                    finished = true;
                    let now = tokio::time::Instant::now();
                    give_up_at = give_up_at.min(now + config.wait_after_release(now - started));
                }
                // The session was dropped; the task is about to be aborted.
                None => return Ok(String::new()),
            },
            () = tokio::time::sleep_until(give_up_at) => {
                return Err(SttFailure {
                    code: ErrorCode::SttTimeout,
                    try_fallback: true,
                    detail: "the model is not ready yet".into(),
                });
            },
        }
    };

    events(SttEvent::Ready);
    // One at a time, so what a failed send leaves behind is still wiped with the rest.
    for index in 0..held.0.len() {
        send_audio(&mut socket, std::mem::take(&mut held.0[index])).await?;
    }
    if finished {
        send_stop(&mut socket).await?;
    }

    let mut phrases = BTreeMap::new();
    loop {
        tokio::select! {
            // Sending comes first so the end of the audio never waits behind incoming messages.
            biased;
            command = commands.recv(), if !finished => match command {
                Some(Command::Audio(samples)) => send_audio(&mut socket, samples).await?,
                Some(Command::Finish) => {
                    send_stop(&mut socket).await?;
                    finished = true;
                }
                None => return Ok(String::new()),
            },
            message = socket.next() => match message {
                Some(Ok(Message::Close(frame))) => return Err(close_failure(frame.as_ref())),
                Some(Ok(message)) => match message_bytes(&message).and_then(parse_server_message) {
                    Some(ServerMessage::Final { utterance, text }) => {
                        phrases.insert(utterance, text);
                    }
                    Some(ServerMessage::Done) => {
                        let _ = socket.close(None).await;
                        return conclude(&phrases, finished);
                    }
                    Some(ServerMessage::Error { code }) => {
                        let _ = socket.close(None).await;
                        return Err(SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: redact(&format!("clarion said {code}")) });
                    }
                    _ => {}
                },
                Some(Err(error)) => return Err(dropped(&error)),
                None => return Err(close_failure(None)),
            },
        }
    }
}

fn conclude(phrases: &BTreeMap<u64, String>, finished: bool) -> Result<String, SttFailure> {
    if !finished {
        // Its own session limit, while the user is still talking. All the audio is still in the
        // engine's memory, and the other route can take the whole of it.
        return Err(SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: "the session ended early".into() });
    }
    let text = phrases.values().map(|phrase| phrase.trim()).filter(|phrase| !phrase.is_empty()).collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        // Unlike Gemini Live this is an answer, the best model we have heard the audio and found
        // no speech. Sending the same silence on to Google would not help anyone.
        return Err(SttFailure { code: ErrorCode::SttEmpty, try_fallback: false, detail: "the model heard no speech".into() });
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_messages_are_read_from_the_documented_shape() {
        assert_eq!(parse_server_message(br#"{"type":"ready","session_id":"x","model":"uzasr-large-v0.3.0"}"#), Some(ServerMessage::Ready));
        assert_eq!(
            parse_server_message(br#"{"type":"final","utterance":2,"start":0.0,"end":2.4,"text":"Salom, dunyo!"}"#),
            Some(ServerMessage::Final { utterance: 2, text: "Salom, dunyo!".into() })
        );
        assert_eq!(parse_server_message(br#"{"type":"done","audio_seconds":2.9}"#), Some(ServerMessage::Done));
        assert_eq!(
            parse_server_message(br#"{"type":"error","code":"idle_timeout","message":"No audio received in time"}"#),
            Some(ServerMessage::Error { code: "idle_timeout".into() })
        );
        assert_eq!(parse_server_message(br#"{"type":"partial","utterance":0,"text":"Sa"}"#), Some(ServerMessage::Other));
        assert_eq!(parse_server_message(br#"{"type":"something new"}"#), Some(ServerMessage::Other));
        assert_eq!(parse_server_message(b"not json"), None);
        assert_eq!(parse_server_message(br#"{"no":"type"}"#), None);
    }

    #[test]
    fn letting_go_waits_only_where_an_answer_is_likely() {
        let config = ClarionConfig::default();
        let wait = |millis| config.wait_after_release(Duration::from_millis(millis));
        assert_eq!(wait(500), Duration::from_millis(2_000), "an awake GPU may still answer");
        assert_eq!(wait(3_000), Duration::ZERO, "asleep and seconds from awake");
        assert_eq!(wait(6_499), Duration::ZERO);
        assert_eq!(wait(9_000), Duration::from_millis(1_500), "it may answer any moment now");
    }

    #[test]
    fn phrases_join_in_spoken_order() {
        let phrases = BTreeMap::from([(1, " dunyo! ".to_string()), (0, "Salom,".to_string()), (2, "  ".to_string())]);
        assert_eq!(conclude(&phrases, true).unwrap(), "Salom, dunyo!");
    }

    #[test]
    fn no_phrase_at_all_is_an_answer_and_does_not_go_to_the_fallback() {
        let failure = conclude(&BTreeMap::new(), true).unwrap_err();
        assert_eq!(failure.code, ErrorCode::SttEmpty);
        assert!(!failure.try_fallback);
    }

    #[test]
    fn ending_while_the_user_still_talks_hands_over_to_the_fallback() {
        let phrases = BTreeMap::from([(0, "Salom".to_string())]);
        let failure = conclude(&phrases, false).unwrap_err();
        assert_eq!(failure.code, ErrorCode::SttFailed);
        assert!(failure.try_fallback);
    }

    #[test]
    fn close_details_do_not_leak_tokens() {
        let frame =
            CloseFrame { code: tungstenite::protocol::frame::coding::CloseCode::Again, reason: "bad access_token=secret123".into() };
        let failure = close_failure(Some(&frame));
        assert!(!failure.detail.contains("secret123"));
        assert!(failure.try_fallback);
    }
}
