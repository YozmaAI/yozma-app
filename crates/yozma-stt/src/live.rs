//! Gemini Live over a WebSocket.
//!
//! Connecting takes over a second, longer than a short sentence. Audio pushed in the meantime
//! simply waits in the session's channel and goes out, in order, once setup has completed.

use crate::protocol::{ACTIVITY_END, ACTIVITY_START, encode_and_wipe, parse_server_message, setup_message};
use crate::redact::redact;
use crate::tokens::{Token, TokenPool};
use futures_util::{SinkExt, StreamExt};
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use yozma_core::ErrorCode;
use yozma_core::ports::{SttEvent, SttEvents, SttFailure, SttProvider, SttRequest, SttSession};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// After the server's end of activity, in case a transcript is still on its way. It has never
/// been seen to arrive after that, so this is only a margin.
const LATE_ANSWER_GRACE: Duration = Duration::from_millis(500);

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

#[derive(Debug, Clone)]
pub struct LiveConfig {
    /// `wss://host`, without a path.
    pub base_url: String,
    pub model: String,
}

impl Default for LiveConfig {
    fn default() -> Self {
        Self { base_url: "wss://generativelanguage.googleapis.com".into(), model: "gemini-3.5-transcribe-live".into() }
    }
}

impl LiveConfig {
    /// Ephemeral tokens only work on the v1alpha constrained method.
    fn url(&self, token: &str) -> String {
        format!(
            "{}/ws/google.ai.generativelanguage.v1alpha.GenerativeService.BidiGenerateContentConstrained?access_token={token}",
            self.base_url
        )
    }
}

pub struct GeminiLive {
    config: LiveConfig,
    tokens: Arc<TokenPool>,
    runtime: Handle,
    tokens_from_backend: bool,
}

impl GeminiLive {
    pub fn new(config: LiveConfig, tokens: Arc<TokenPool>, runtime: Handle) -> Self {
        Self { config, tokens, runtime, tokens_from_backend: false }
    }

    /// With tokens from the backend, what Google says about one is not about the person: their
    /// login and weekly limit were checked when it was minted. A rejected token or Google's own
    /// quota is worth trying the other route, and signing in again would not help.
    pub fn with_backend_tokens(mut self) -> Self {
        self.tokens_from_backend = true;
        self
    }
}

fn from_backend_token(mut failure: SttFailure) -> SttFailure {
    if matches!(failure.code, ErrorCode::AuthExpired | ErrorCode::QuotaExceeded) {
        failure.code = ErrorCode::SttFailed;
        failure.try_fallback = true;
    }
    failure
}

enum Command {
    Audio(Vec<i16>),
    Finish,
}

struct LiveSession {
    commands: mpsc::UnboundedSender<Command>,
    task: AbortHandle,
}

impl SttSession for LiveSession {
    fn push(&mut self, samples: &[i16]) {
        let _ = self.commands.send(Command::Audio(samples.to_vec()));
    }

    fn finish(&mut self) {
        let _ = self.commands.send(Command::Finish);
    }
}

impl Drop for LiveSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl SttProvider for GeminiLive {
    fn name(&self) -> &str {
        "gemini-live"
    }

    fn model(&self) -> &str {
        &self.config.model
    }

    fn prepare(&self) {
        self.tokens.refill();
    }

    fn open(&self, request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        let (commands, incoming) = mpsc::unbounded_channel();
        let config = self.config.clone();
        let tokens = self.tokens.clone();
        let tokens_from_backend = self.tokens_from_backend;
        let task = self.runtime.spawn(async move {
            // Whatever the source says about minting stands as it is: that is about the person.
            let token = match tokens.take().await {
                Ok(token) => token,
                Err(failure) => return events(SttEvent::Failed(failure)),
            };
            match drive(config, token, request, incoming, events.clone()).await {
                Ok(text) => events(SttEvent::Final(text)),
                Err(failure) if tokens_from_backend => events(SttEvent::Failed(from_backend_token(failure))),
                Err(failure) => events(SttEvent::Failed(failure)),
            }
        });
        Box::new(LiveSession { commands, task: task.abort_handle() })
    }
}

fn connect_failure(error: &tungstenite::Error) -> SttFailure {
    let detail = redact(&error.to_string());
    match error {
        tungstenite::Error::Http(response) => crate::tokens::http_failure(response.status().as_u16(), detail),
        // The network itself, so another route over the same network would not help.
        tungstenite::Error::Io(_) | tungstenite::Error::Tls(_) => SttFailure { code: ErrorCode::NetOffline, try_fallback: false, detail },
        _ => SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail },
    }
}

fn close_failure(frame: Option<&CloseFrame>) -> SttFailure {
    let Some(frame) = frame else {
        return SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: "connection closed".into() };
    };
    let reason = frame.reason.to_string();
    let detail = redact(&format!("closed: {} {reason}", u16::from(frame.code)));
    let lower = reason.to_ascii_lowercase();
    if lower.contains("resource_exhausted") || lower.contains("quota") {
        SttFailure { code: ErrorCode::QuotaExceeded, try_fallback: false, detail }
    } else if lower.contains("unauthenticated")
        || lower.contains("permission_denied")
        || lower.contains("api key")
        || lower.contains("token")
    {
        SttFailure { code: ErrorCode::AuthExpired, try_fallback: false, detail }
    } else {
        SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail }
    }
}

fn dropped(error: &tungstenite::Error) -> SttFailure {
    // Mid-session the network may well be fine and the connection alone died: worth a fallback.
    SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: redact(&error.to_string()) }
}

async fn send_text(socket: &mut Socket, text: String) -> Result<(), SttFailure> {
    socket.send(Message::text(text)).await.map_err(|error| dropped(&error))
}

fn message_bytes(message: &Message) -> Option<&[u8]> {
    match message {
        Message::Text(text) => Some(text.as_bytes()),
        Message::Binary(bytes) => Some(bytes),
        _ => None,
    }
}

async fn wait_for_setup(socket: &mut Socket) -> Result<(), SttFailure> {
    loop {
        match socket.next().await {
            Some(Ok(Message::Close(frame))) => return Err(close_failure(frame.as_ref())),
            Some(Ok(message)) => {
                if message_bytes(&message).and_then(parse_server_message).is_some_and(|parsed| parsed.setup_complete) {
                    return Ok(());
                }
            }
            Some(Err(error)) => return Err(dropped(&error)),
            None => return Err(close_failure(None)),
        }
    }
}

async fn drive(
    config: LiveConfig,
    token: Token,
    request: SttRequest,
    mut commands: mpsc::UnboundedReceiver<Command>,
    events: SttEvents,
) -> Result<String, SttFailure> {
    let url = config.url(token.value());
    drop(token);

    let connected = tokio::time::timeout(CONNECT_TIMEOUT, async {
        let (mut socket, _) = crate::net::connect_socket(url.as_str()).await.map_err(|error| connect_failure(&error))?;
        send_text(&mut socket, setup_message(&config.model, &request)).await?;
        wait_for_setup(&mut socket).await?;
        Ok::<_, SttFailure>(socket)
    })
    .await;
    let mut socket = match connected {
        Ok(result) => result?,
        Err(_) => {
            return Err(SttFailure { code: ErrorCode::SttTimeout, try_fallback: true, detail: "connecting took too long".into() });
        }
    };

    events(SttEvent::Ready);
    send_text(&mut socket, ACTIVITY_START.to_string()).await?;

    let mut transcript = String::new();
    let mut finished = false;
    let mut conclude_at: Option<tokio::time::Instant> = None;
    loop {
        tokio::select! {
            // Sending comes first so the end of the audio never waits behind incoming messages.
            biased;
            command = commands.recv(), if !finished => match command {
                Some(Command::Audio(samples)) => send_text(&mut socket, encode_and_wipe(samples)).await?,
                Some(Command::Finish) => {
                    send_text(&mut socket, ACTIVITY_END.to_string()).await?;
                    finished = true;
                }
                // The session was dropped; the task is about to be aborted.
                None => return Ok(String::new()),
            },
            // Without this the engine would wait out its whole deadline for a transcript that is
            // not coming, and only then try the other route.
            _ = tokio::time::sleep_until(conclude_at.unwrap_or_else(tokio::time::Instant::now)), if conclude_at.is_some() => {
                let _ = socket.close(None).await;
                if transcript.trim().is_empty() {
                    // The file model sometimes hears what this one did not, so it is worth a try.
                    return Err(SttFailure { code: ErrorCode::SttEmpty, try_fallback: true, detail: "the model heard no speech".into() });
                }
                return Ok(transcript.trim().to_string());
            },
            message = socket.next() => match message {
                Some(Ok(Message::Close(frame))) => return Err(close_failure(frame.as_ref())),
                Some(Ok(message)) => {
                    if let Some(parsed) = message_bytes(&message).and_then(parse_server_message) {
                        if let Some(text) = parsed.text {
                            transcript.push_str(&text);
                        }
                        if parsed.complete && finished {
                            let _ = socket.close(None).await;
                            return Ok(transcript.trim().to_string());
                        }
                        if parsed.activity_ended && finished && conclude_at.is_none() {
                            conclude_at = Some(tokio::time::Instant::now() + LATE_ANSWER_GRACE);
                        }
                    }
                }
                Some(Err(error)) => return Err(dropped(&error)),
                None => return Err(close_failure(None)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    fn frame(reason: &str) -> CloseFrame {
        CloseFrame { code: CloseCode::Policy, reason: reason.into() }
    }

    #[test]
    fn the_url_uses_the_constrained_v1alpha_method() {
        let url = LiveConfig::default().url("auth_tokens/abc");
        assert!(url.starts_with("wss://generativelanguage.googleapis.com/ws/"));
        assert!(url.contains(".v1alpha.GenerativeService.BidiGenerateContentConstrained?access_token=auth_tokens/abc"));
    }

    #[test]
    fn close_reasons_become_something_the_user_can_act_on() {
        assert_eq!(close_failure(Some(&frame("RESOURCE_EXHAUSTED: quota"))).code, ErrorCode::QuotaExceeded);
        assert_eq!(close_failure(Some(&frame("Token expired"))).code, ErrorCode::AuthExpired);
        let other = close_failure(Some(&frame("internal")));
        assert_eq!(other.code, ErrorCode::SttFailed);
        assert!(other.try_fallback);
        assert!(close_failure(None).try_fallback);
    }

    #[test]
    fn with_backend_tokens_googles_verdict_is_not_about_the_person() {
        let rejected = from_backend_token(close_failure(Some(&frame("Token expired"))));
        assert_eq!(rejected.code, ErrorCode::SttFailed);
        assert!(rejected.try_fallback);
        let quota = from_backend_token(close_failure(Some(&frame("RESOURCE_EXHAUSTED"))));
        assert_eq!(quota.code, ErrorCode::SttFailed);
        assert!(quota.try_fallback);
        let offline = SttFailure { code: ErrorCode::NetOffline, try_fallback: false, detail: String::new() };
        assert_eq!(from_backend_token(offline.clone()), offline, "the network is still the network");
    }

    #[test]
    fn close_details_do_not_leak_tokens() {
        let failure = close_failure(Some(&frame("bad access_token=auth_tokens/secret123")));
        assert!(!failure.detail.contains("secret123"));
    }
}
