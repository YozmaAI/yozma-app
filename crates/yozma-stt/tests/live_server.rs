//! The Live client against a scripted local server: no network, no key, and full control over
//! when setup completes and how the connection ends.

use futures_util::{SinkExt, StreamExt};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use yozma_core::ErrorCode;
use yozma_core::ports::{SttEvent, SttFailure, SttProvider, SttRequest};
use yozma_core::settings::SttMode;
use yozma_stt::{GeminiLive, LiveConfig, Token, TokenFuture, TokenPool, TokenSource};

struct TestTokens;

impl TokenSource for TestTokens {
    fn mint(&self) -> TokenFuture {
        Box::pin(async { Ok(Token::new("auth_tokens/test".into(), Duration::from_secs(600))) })
    }
}

fn request() -> SttRequest {
    SttRequest { language_hints: vec!["uz-UZ".into(), "en-US".into()], vocabulary: vec![], mode: SttMode::Smart, ..Default::default() }
}

#[derive(Clone, Copy)]
enum Ending {
    Answer,
    CloseWithQuotaError,
    DropSilently,
    /// What Gemini really does when it hears no speech: the end of activity and nothing else,
    /// with the connection left open.
    NothingHeard,
    /// The real order on every clip measured.
    AnswerThenActivityEnd,
    EndOfActivityThenLateAnswer,
    TextButNeverComplete,
    /// An end of activity while the user is still talking must not end anything.
    EarlyActivityEnd,
}

const ACTIVITY_END_MESSAGE: &str =
    r#"{"serverContent":{"speechState":"NON_SPEECH"},"voiceActivity":{"type":"ACTIVITY_END","audioOffset":"3s"}}"#;
const COMPLETE_MESSAGE: &str = r#"{"serverContent":{"generationComplete":true}}"#;
const TEXT_MESSAGE: &str = r#"{"serverContent":{"inputTranscription":{"text":" Salom dunyo "}}}"#;
/// Long enough that an answer arriving at all can only be because of the end of activity.
const LEFT_OPEN: Duration = Duration::from_secs(3);

/// Runs one session and records every JSON message the client sent, in order.
async fn serve(setup_delay: Duration, ending: Ending) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let received = Arc::new(Mutex::new(Vec::new()));
    let log = received.clone();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = accept_async(stream).await.unwrap();

        let setup = socket.next().await.unwrap().unwrap();
        log.lock().unwrap().push(setup.to_text().unwrap().to_string());
        tokio::time::sleep(setup_delay).await;
        socket.send(Message::binary(r#"{"setupComplete":{}}"#.as_bytes().to_vec())).await.unwrap();
        if matches!(ending, Ending::EarlyActivityEnd) {
            socket.send(Message::text(ACTIVITY_END_MESSAGE)).await.unwrap();
        }

        while let Some(Ok(message)) = socket.next().await {
            let text = message.to_text().unwrap_or_default().to_string();
            log.lock().unwrap().push(text.clone());
            if text.contains("activityEnd") {
                break;
            }
        }
        match ending {
            Ending::Answer => {
                for piece in [
                    r#"{"serverContent":{"inputTranscription":{"text":" Salom"}}}"#,
                    r#"{"serverContent":{"inputTranscription":{"text":" dunyo "}}}"#,
                ] {
                    socket.send(Message::text(piece)).await.unwrap();
                }
                socket.send(Message::text(r#"{"serverContent":{"generationComplete":true}}"#)).await.unwrap();
            }
            Ending::CloseWithQuotaError => {
                let frame = CloseFrame { code: CloseCode::Policy, reason: "RESOURCE_EXHAUSTED".into() };
                let _ = socket.send(Message::Close(Some(frame))).await;
            }
            Ending::DropSilently => {}
            Ending::NothingHeard => {
                socket.send(Message::text(ACTIVITY_END_MESSAGE)).await.unwrap();
                tokio::time::sleep(LEFT_OPEN).await;
            }
            Ending::AnswerThenActivityEnd => {
                for message in [TEXT_MESSAGE, COMPLETE_MESSAGE, ACTIVITY_END_MESSAGE] {
                    let _ = socket.send(Message::text(message)).await;
                }
            }
            Ending::EndOfActivityThenLateAnswer => {
                socket.send(Message::text(ACTIVITY_END_MESSAGE)).await.unwrap();
                tokio::time::sleep(Duration::from_millis(100)).await;
                for message in [TEXT_MESSAGE, COMPLETE_MESSAGE] {
                    let _ = socket.send(Message::text(message)).await;
                }
                tokio::time::sleep(LEFT_OPEN).await;
            }
            Ending::TextButNeverComplete => {
                for message in [TEXT_MESSAGE, ACTIVITY_END_MESSAGE] {
                    socket.send(Message::text(message)).await.unwrap();
                }
                tokio::time::sleep(LEFT_OPEN).await;
            }
            Ending::EarlyActivityEnd => {
                for message in [TEXT_MESSAGE, COMPLETE_MESSAGE] {
                    let _ = socket.send(Message::text(message)).await;
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    });
    (format!("ws://{address}"), received)
}

fn provider(base_url: String) -> GeminiLive {
    let tokens = TokenPool::new(Arc::new(TestTokens), tokio::runtime::Handle::current());
    GeminiLive::new(LiveConfig { base_url, model: "test-model".into() }, tokens, tokio::runtime::Handle::current())
}

fn channel() -> (Arc<dyn Fn(SttEvent) + Send + Sync>, mpsc::UnboundedReceiver<SttEvent>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    (
        Arc::new(move |event| {
            let _ = sender.send(event);
        }),
        receiver,
    )
}

async fn next(receiver: &mut mpsc::UnboundedReceiver<SttEvent>) -> SttEvent {
    tokio::time::timeout(Duration::from_secs(5), receiver.recv()).await.expect("event in time").expect("channel open")
}

#[tokio::test(flavor = "multi_thread")]
async fn audio_spoken_during_setup_arrives_afterwards_in_order() {
    let (url, received) = serve(Duration::from_millis(150), Ending::Answer).await;
    let live = provider(url);
    let (events, mut incoming) = channel();
    let mut session = live.open(request(), events);

    // All of this happens before the server has finished setup.
    session.push(&[1; 1_600]);
    session.push(&[2; 1_600]);
    session.push(&[3; 1_600]);
    session.finish();

    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    assert_eq!(next(&mut incoming).await, SttEvent::Final("Salom dunyo".into()));

    let messages = received.lock().unwrap().clone();
    assert!(messages[0].contains(r#""setup""#));
    assert!(messages[0].contains("models/test-model"));
    assert!(messages[0].contains(r#""SMART""#));
    assert!(messages[1].contains("activityStart"), "activity starts before any audio");
    let audio: Vec<&String> = messages.iter().filter(|message| message.contains(r#""audio""#)).collect();
    assert_eq!(audio.len(), 3, "no chunk was lost");
    use base64::Engine as _;
    let first_samples = |message: &str| -> u8 {
        let value: serde_json::Value = serde_json::from_str(message).unwrap();
        base64::engine::general_purpose::STANDARD.decode(value["realtimeInput"]["audio"]["data"].as_str().unwrap()).unwrap()[0]
    };
    assert_eq!(audio.iter().map(|message| first_samples(message)).collect::<Vec<_>>(), [1, 2, 3], "and the order held");
    assert!(messages.last().unwrap().contains("activityEnd"), "activity ends after all audio");
}

#[tokio::test(flavor = "multi_thread")]
async fn audio_pushed_after_setup_flows_straight_through() {
    let (url, received) = serve(Duration::ZERO, Ending::Answer).await;
    let live = provider(url);
    let (events, mut incoming) = channel();
    let mut session = live.open(request(), events);
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    session.push(&[9; 1_600]);
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(received.lock().unwrap().iter().any(|message| message.contains(r#""audio""#)));
    session.finish();
    assert_eq!(next(&mut incoming).await, SttEvent::Final("Salom dunyo".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quota_close_reports_quota_without_a_fallback() {
    let (url, _) = serve(Duration::ZERO, Ending::CloseWithQuotaError).await;
    let live = provider(url);
    let (events, mut incoming) = channel();
    let mut session = live.open(request(), events);
    session.finish();
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    match next(&mut incoming).await {
        SttEvent::Failed(SttFailure { code, try_fallback, .. }) => {
            assert_eq!(code, ErrorCode::QuotaExceeded);
            assert!(!try_fallback);
        }
        other => panic!("expected a failure, got {other:?}"),
    }
}

/// Runs a whole dictation and returns the outcome and how long it took after the audio ended.
async fn dictate(ending: Ending) -> (SttEvent, Duration) {
    let (url, _) = serve(Duration::ZERO, ending).await;
    let live = provider(url);
    let (events, mut incoming) = channel();
    let mut session = live.open(request(), events);
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    session.push(&[1; 1_600]);
    tokio::time::sleep(Duration::from_millis(100)).await;
    session.finish();
    let ended = Instant::now();
    let outcome = next(&mut incoming).await;
    (outcome, ended.elapsed())
}

#[tokio::test(flavor = "multi_thread")]
async fn hearing_no_speech_is_known_at_once_and_goes_to_the_fallback() {
    let (outcome, took) = dictate(Ending::NothingHeard).await;
    match outcome {
        SttEvent::Failed(failure) => {
            assert_eq!(failure.code, ErrorCode::SttEmpty);
            assert!(failure.try_fallback, "the file model sometimes hears what Live did not");
        }
        other => panic!("expected a failure, got {other:?}"),
    }
    assert!(took < Duration::from_millis(1_500), "took {took:?}, while the engine's deadline is 8 s and more");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_real_order_of_messages_gives_the_text_straight_away() {
    let (outcome, took) = dictate(Ending::AnswerThenActivityEnd).await;
    assert_eq!(outcome, SttEvent::Final("Salom dunyo".into()));
    assert!(took < Duration::from_millis(400), "no waiting for the margin: {took:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transcript_right_after_the_end_of_activity_is_not_lost() {
    let (outcome, _) = dictate(Ending::EndOfActivityThenLateAnswer).await;
    assert_eq!(outcome, SttEvent::Final("Salom dunyo".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn text_without_a_completion_message_still_counts() {
    let (outcome, took) = dictate(Ending::TextButNeverComplete).await;
    assert_eq!(outcome, SttEvent::Final("Salom dunyo".into()));
    assert!(took < Duration::from_millis(1_500), "took {took:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_end_of_activity_before_the_user_finished_changes_nothing() {
    let (url, _) = serve(Duration::ZERO, Ending::EarlyActivityEnd).await;
    let live = provider(url);
    let (events, mut incoming) = channel();
    let mut session = live.open(request(), events);
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    // Well past the margin, with the user still talking.
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert!(incoming.try_recv().is_err(), "nothing was concluded");
    session.push(&[1; 1_600]);
    session.finish();
    assert_eq!(next(&mut incoming).await, SttEvent::Final("Salom dunyo".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn with_backend_tokens_a_quota_close_goes_to_the_fallback() {
    let (url, _) = serve(Duration::ZERO, Ending::CloseWithQuotaError).await;
    let live = provider(url).with_backend_tokens();
    let (events, mut incoming) = channel();
    let mut session = live.open(request(), events);
    session.finish();
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    match next(&mut incoming).await {
        SttEvent::Failed(failure) => {
            assert_eq!(failure.code, ErrorCode::SttFailed, "the weekly limit was not what ran out");
            assert!(failure.try_fallback);
        }
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_that_just_dies_may_try_the_fallback() {
    let (url, _) = serve(Duration::ZERO, Ending::DropSilently).await;
    let live = provider(url);
    let (events, mut incoming) = channel();
    let mut session = live.open(request(), events);
    session.finish();
    assert_eq!(next(&mut incoming).await, SttEvent::Ready);
    match next(&mut incoming).await {
        SttEvent::Failed(failure) => assert!(failure.try_fallback, "{failure:?}"),
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_listening_means_offline_and_no_fallback() {
    // Bound and dropped, so the port is known to refuse.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let live = provider(format!("ws://{address}"));
    let (events, mut incoming) = channel();
    let _session = live.open(request(), events);
    match next(&mut incoming).await {
        SttEvent::Failed(failure) => {
            assert_eq!(failure.code, ErrorCode::NetOffline);
            assert!(!failure.try_fallback);
            assert!(!failure.detail.contains("auth_tokens/test"), "{}", failure.detail);
        }
        other => panic!("expected a failure, got {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_session_ends_it_without_an_answer() {
    let (url, _) = serve(Duration::from_millis(100), Ending::Answer).await;
    let live = provider(url);
    let (events, mut incoming) = channel();
    let session = live.open(request(), events);
    drop(session);
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(event) = incoming.try_recv() {
        assert!(!matches!(event, SttEvent::Final(_)), "{event:?}");
    }
}
