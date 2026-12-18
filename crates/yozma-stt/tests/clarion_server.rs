//! The Clarion client against a scripted local server: no network, no key, no free minute spent,
//! and full control over when the GPU "wakes up" and how the connection ends.

use futures_util::{SinkExt, StreamExt};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::{accept_async, accept_hdr_async};
use yozma_core::ErrorCode;
use yozma_core::ports::{SttEvent, SttFailure, SttProvider, SttRequest};
use yozma_core::settings::SttMode;
use yozma_stt::{ClarionConfig, ClarionRealtime, ConnectError, SocketFuture, SocketSource, connect_with_bearer};

const READY: &str = r#"{"type":"ready","session_id":"s","model":"uzasr-large-v0.3.0"}"#;
const DONE: &str = r#"{"type":"done","audio_seconds":1.0}"#;

fn request() -> SttRequest {
    SttRequest { language_hints: vec!["uz-UZ".into()], vocabulary: vec![], mode: SttMode::Verbatim, ..Default::default() }
}

fn final_message(utterance: u32, text: &str) -> String {
    format!(r#"{{"type":"final","utterance":{utterance},"start":0.0,"end":1.0,"text":"{text}"}}"#)
}

#[derive(Clone, Copy)]
enum Ending {
    /// Two phrases, the later one first, between ordinary `partial` and sound messages.
    Answer,
    /// What Clarion really does with silence: no phrase at all, only `done`.
    Silence,
    /// What Clarion really did after an idle spell: a close with 1013.
    CloseAgain,
    /// What Clarion really does to a socket left without audio.
    IdleError,
    DropSilently,
}

#[derive(Debug, Default, Clone)]
struct Received {
    frames: Vec<Vec<u8>>,
    texts: Vec<String>,
}

/// Runs one session. `ready_after` of `None` plays a GPU that never wakes up.
async fn serve(ready_after: Option<Duration>, ending: Ending) -> (String, Arc<Mutex<Received>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let received = Arc::new(Mutex::new(Received::default()));
    let log = received.clone();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = accept_async(stream).await.unwrap();
        let Some(delay) = ready_after else {
            // Nothing is ever read or answered, as long as the client stays.
            while socket.next().await.is_some_and(|message| message.is_ok()) {}
            return;
        };
        tokio::time::sleep(delay).await;
        socket.send(Message::text(READY)).await.unwrap();

        while let Some(Ok(message)) = socket.next().await {
            match message {
                Message::Binary(bytes) => log.lock().unwrap().frames.push(bytes.to_vec()),
                Message::Text(text) => {
                    let stop = text.contains("stop");
                    log.lock().unwrap().texts.push(text.to_string());
                    if stop {
                        break;
                    }
                }
                _ => {}
            }
        }
        match ending {
            Ending::Answer => {
                let messages = [
                    r#"{"type":"partial","utterance":0,"start":0.0,"text":"Salom","stable":""}"#.to_string(),
                    final_message(1, "dunyo!"),
                    r#"{"type":"event","label":"music","start":0.0,"end":1.0,"score":0.5}"#.to_string(),
                    final_message(0, "Salom,"),
                    DONE.to_string(),
                ];
                for message in messages {
                    let _ = socket.send(Message::text(message)).await;
                }
            }
            Ending::Silence => {
                let _ = socket.send(Message::text(DONE)).await;
            }
            Ending::CloseAgain => {
                let frame = CloseFrame { code: CloseCode::Again, reason: "".into() };
                let _ = socket.send(Message::Close(Some(frame))).await;
            }
            Ending::IdleError => {
                let _ = socket.send(Message::text(r#"{"type":"error","code":"idle_timeout","message":"No audio received in time"}"#)).await;
                let _ = socket.send(Message::text(DONE)).await;
            }
            Ending::DropSilently => {}
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    });
    (format!("ws://{address}"), received)
}

struct Direct(String);

impl SocketSource for Direct {
    fn connect(&self) -> SocketFuture {
        let url = self.0.clone();
        Box::pin(async move {
            connect_with_bearer(&url, "test-token").await.map_err(|error| match error {
                ConnectError::Failed(failure) => failure,
                ConnectError::Rejected { status, .. } => {
                    SttFailure { code: ErrorCode::SttFailed, try_fallback: true, detail: format!("rejected {status}") }
                }
            })
        })
    }
}

struct Refusing(SttFailure);

impl SocketSource for Refusing {
    fn connect(&self) -> SocketFuture {
        let failure = self.0.clone();
        Box::pin(async move { Err(failure) })
    }
}

type Incoming = mpsc::UnboundedReceiver<SttEvent>;

fn client(source: Arc<dyn SocketSource>, config: ClarionConfig) -> (ClarionRealtime, yozma_core::ports::SttEvents, Incoming) {
    let (sender, incoming) = mpsc::unbounded_channel();
    let events = Arc::new(move |event| {
        let _ = sender.send(event);
    });
    (ClarionRealtime::new(config, source, tokio::runtime::Handle::current()), events, incoming)
}

async fn next(incoming: &mut Incoming) -> SttEvent {
    tokio::time::timeout(Duration::from_secs(5), incoming.recv()).await.expect("an event in time").expect("the channel stays open")
}

#[tokio::test]
async fn audio_said_before_ready_waits_and_goes_out_in_order_then_the_phrases_join_in_spoken_order() {
    let (url, received) = serve(Some(Duration::from_millis(150)), Ending::Answer).await;
    let (clarion, events, mut incoming) = client(Arc::new(Direct(url)), ClarionConfig::default());
    let mut session = clarion.open(request(), events);
    session.push(&[1, 2]);
    session.push(&[3]);
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    session.push(&[-1]);
    session.finish();
    assert_eq!(next(&mut incoming).await, SttEvent::Final("Salom, dunyo!".into()));

    let received = received.lock().unwrap().clone();
    assert_eq!(received.frames, vec![vec![1, 0, 2, 0], vec![3, 0], vec![255, 255]], "little-endian PCM, nothing else");
    assert_eq!(received.texts, [r#"{"type":"stop"}"#]);
}

#[tokio::test]
async fn letting_go_before_ready_still_gets_the_answer_if_the_gpu_wakes_in_time() {
    let (url, received) = serve(Some(Duration::from_millis(200)), Ending::Answer).await;
    let (clarion, events, mut incoming) = client(Arc::new(Direct(url)), ClarionConfig::default());
    let mut session = clarion.open(request(), events);
    session.push(&[7]);
    session.finish();
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    assert_eq!(next(&mut incoming).await, SttEvent::Final("Salom, dunyo!".into()));
    let received = received.lock().unwrap().clone();
    assert_eq!(received.frames, vec![vec![7, 0]]);
    assert_eq!(received.texts, [r#"{"type":"stop"}"#], "the stop follows the audio");
}

const FAST: ClarionConfig = ClarionConfig {
    awake_within: Duration::from_millis(300),
    wakes_after: Duration::from_millis(1_000),
    ready_grace: Duration::from_millis(300),
    ready_limit: Duration::from_secs(30),
};

/// Lets go after `talking`, and says how long it then took to hand over to the fallback.
async fn hand_over_after(talking: Duration) -> Duration {
    let (url, _) = serve(None, Ending::Answer).await;
    let (clarion, events, mut incoming) = client(Arc::new(Direct(url)), FAST);
    let mut session = clarion.open(request(), events);
    session.push(&[1]);

    // Still talking: nothing gives up, however long the GPU takes.
    assert!(tokio::time::timeout(talking, incoming.recv()).await.is_err());

    let released = Instant::now();
    session.finish();
    match next(&mut incoming).await {
        SttEvent::Failed(failure) => {
            assert_eq!(failure.code, ErrorCode::SttTimeout);
            assert!(failure.try_fallback);
        }
        other => panic!("{other:?}"),
    }
    released.elapsed()
}

#[tokio::test]
async fn a_very_short_dictation_gives_an_awake_gpu_time_to_answer() {
    let waited = hand_over_after(Duration::from_millis(50)).await;
    assert!(waited >= Duration::from_millis(150) && waited < Duration::from_millis(1_000), "{waited:?}");
}

#[tokio::test]
async fn a_gpu_clearly_asleep_hands_over_at_once() {
    let waited = hand_over_after(Duration::from_millis(500)).await;
    assert!(waited < Duration::from_millis(150), "{waited:?}");
}

#[tokio::test]
async fn a_gpu_about_to_wake_gets_a_little_longer() {
    let waited = hand_over_after(Duration::from_millis(1_200)).await;
    assert!(waited >= Duration::from_millis(250) && waited < Duration::from_millis(1_000), "{waited:?}");
}

#[tokio::test]
async fn a_long_dictation_does_not_wait_forever_for_a_gpu_that_never_comes() {
    let (url, _) = serve(None, Ending::Answer).await;
    let config = ClarionConfig { ready_limit: Duration::from_millis(200), ..FAST };
    let (clarion, events, mut incoming) = client(Arc::new(Direct(url)), config);
    let _session = clarion.open(request(), events);
    match next(&mut incoming).await {
        SttEvent::Failed(failure) => assert!(failure.try_fallback, "{failure:?}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn silence_is_an_answer_and_goes_nowhere_else() {
    let (url, _) = serve(Some(Duration::ZERO), Ending::Silence).await;
    let (clarion, events, mut incoming) = client(Arc::new(Direct(url)), ClarionConfig::default());
    let mut session = clarion.open(request(), events);
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    session.push(&[0; 16]);
    session.finish();
    match next(&mut incoming).await {
        SttEvent::Failed(failure) => {
            assert_eq!(failure.code, ErrorCode::SttEmpty);
            assert!(!failure.try_fallback);
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_close_or_a_lost_connection_leaves_it_to_the_fallback() {
    for ending in [Ending::CloseAgain, Ending::IdleError, Ending::DropSilently] {
        let (url, _) = serve(Some(Duration::ZERO), ending).await;
        let (clarion, events, mut incoming) = client(Arc::new(Direct(url)), ClarionConfig::default());
        let mut session = clarion.open(request(), events);
        assert_eq!(next(&mut incoming).await, SttEvent::Ready);
        session.finish();
        match next(&mut incoming).await {
            SttEvent::Failed(failure) => {
                assert_eq!(failure.code, ErrorCode::SttFailed);
                assert!(failure.try_fallback, "{failure:?}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn what_the_source_says_stands_as_it_is() {
    let verdict = SttFailure { code: ErrorCode::QuotaExceeded, try_fallback: false, detail: "words are gone".into() };
    let (clarion, events, mut incoming) = client(Arc::new(Refusing(verdict.clone())), ClarionConfig::default());
    let _session = clarion.open(request(), events);
    assert_eq!(next(&mut incoming).await, SttEvent::Failed(verdict));
}

#[tokio::test]
async fn dropping_the_session_abandons_it_without_an_answer() {
    let (url, _) = serve(Some(Duration::from_millis(100)), Ending::Answer).await;
    let (clarion, events, mut incoming) = client(Arc::new(Direct(url)), ClarionConfig::default());
    let session = clarion.open(request(), events);
    drop(session);
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(event) = incoming.try_recv() {
        assert!(!matches!(event, SttEvent::Final(_)), "{event:?}");
    }
}

// The callback's error type belongs to tungstenite.
#[allow(clippy::result_large_err)]
#[tokio::test]
async fn the_token_travels_in_a_header_and_a_refusal_comes_back_with_its_reason() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new((String::new(), String::new())));
    let log = seen.clone();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let _ = accept_hdr_async(stream, move |request: &Request, _response: Response| -> Result<Response, ErrorResponse> {
            let header = request.headers().get("authorization").map_or(String::new(), |value| value.to_str().unwrap().to_string());
            *log.lock().unwrap() = (header, request.uri().to_string());
            let mut refusal = ErrorResponse::new(None);
            *refusal.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::TOO_MANY_REQUESTS;
            refusal.headers_mut().insert("x-yozma-error", "QUOTA_EXCEEDED".parse().unwrap());
            Err(refusal)
        })
        .await;
    });
    match connect_with_bearer(&format!("ws://{address}/v1/stt/realtime"), "secret-token").await {
        Err(ConnectError::Rejected { status, code }) => {
            assert_eq!(status, 429);
            assert_eq!(code.as_deref(), Some("QUOTA_EXCEEDED"));
        }
        other => panic!("{:?}", other.map(|_| "connected")),
    }
    let (header, uri) = seen.lock().unwrap().clone();
    assert_eq!(header, "Bearer secret-token");
    assert!(!uri.contains("secret-token"));
}

#[tokio::test]
async fn nobody_listening_counts_as_the_network_being_down() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    match connect_with_bearer(&format!("ws://{address}"), "token").await {
        Err(ConnectError::Failed(failure)) => {
            assert_eq!(failure.code, ErrorCode::NetOffline);
            assert!(!failure.try_fallback);
        }
        other => panic!("{:?}", other.map(|_| "connected")),
    }
}
