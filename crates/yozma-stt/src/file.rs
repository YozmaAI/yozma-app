//! One-shot transcription, used once when the Live connection fails. The audio already in
//! memory is sent as a whole. Real users reach Google through the backend; the direct route with
//! a local key exists only for development, and on the free tier allows 3 requests a minute.

use crate::protocol::{file_request_body, file_response_text, wav_bytes};
use crate::tokens::{http_failure, request_failure};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;
use yozma_core::ErrorCode;
use yozma_core::audio::wipe_samples;
use yozma_core::ports::{SttEvent, SttEvents, SttFailure, SttProvider, SttRequest, SttSession};

const MODEL: &str = "gemini-3.5-transcribe";
const TIMEOUT: Duration = Duration::from_secs(30);

pub type TranscribeFuture = Pin<Box<dyn Future<Output = Result<String, SttFailure>> + Send>>;
pub type WarmFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

/// Which way the audio travels to the model.
pub trait FileRoute: Send + Sync + 'static {
    /// `wav` is a 16 kHz mono file in memory. Never written anywhere.
    fn transcribe(&self, wav: Vec<u8>, request: SttRequest) -> TranscribeFuture;
    /// Gets the way ready while the speaker talks, so the first stretch does not wait for it.
    fn warm(&self) -> Option<WarmFuture> {
        None
    }
}

/// Straight to Google with the key from the local `.env`.
pub struct LocalKeyFile {
    key: String,
    client: reqwest::Client,
}

impl LocalKeyFile {
    pub fn new(key: &str) -> Self {
        Self { key: key.to_string(), client: crate::net::http_client() }
    }
}

impl FileRoute for LocalKeyFile {
    fn transcribe(&self, wav: Vec<u8>, request: SttRequest) -> TranscribeFuture {
        let client = self.client.clone();
        let key = self.key.clone();
        Box::pin(async move { transcribe_directly(client, key, file_request_body(&wav, &request)).await })
    }
}

pub struct GeminiFile {
    route: Arc<dyn FileRoute>,
    runtime: Handle,
}

impl GeminiFile {
    pub fn new(route: Arc<dyn FileRoute>, runtime: Handle) -> Self {
        Self { route, runtime }
    }
}

struct FileSession {
    samples: Vec<i16>,
    request: Option<SttRequest>,
    route: Arc<dyn FileRoute>,
    runtime: Handle,
    events: SttEvents,
}

impl SttProvider for GeminiFile {
    fn name(&self) -> &str {
        "gemini-file"
    }

    fn model(&self) -> &str {
        MODEL
    }

    fn open(&self, request: SttRequest, events: SttEvents) -> Box<dyn SttSession> {
        // There is no connection to wait for: it can take audio right away.
        events(SttEvent::Ready);
        Box::new(FileSession {
            samples: Vec::new(),
            request: Some(request),
            route: self.route.clone(),
            runtime: self.runtime.clone(),
            events,
        })
    }
}

async fn transcribe_directly(client: reqwest::Client, key: String, body: String) -> Result<String, SttFailure> {
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{MODEL}:generateContent");
    let response = client
        .post(url)
        .header("x-goog-api-key", key)
        .header("content-type", "application/json")
        .body(body)
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|error| request_failure(&error))?;
    let status = response.status().as_u16();
    let bytes = response.bytes().await.map_err(|error| request_failure(&error))?;
    if status != 200 {
        return Err(http_failure(status, format!("file endpoint answered {status}")));
    }
    file_response_text(&bytes).ok_or_else(|| SttFailure {
        code: ErrorCode::SttFailed,
        try_fallback: false,
        detail: "unreadable file response".into(),
    })
}

impl SttSession for FileSession {
    fn push(&mut self, samples: &[i16]) {
        self.samples.extend_from_slice(samples);
    }

    fn finish(&mut self) {
        let Some(request) = self.request.take() else { return };
        let wav = wav_bytes(&self.samples);
        wipe_samples(&mut self.samples);
        let transcription = self.route.transcribe(wav, request);
        let events = self.events.clone();
        self.runtime.spawn(async move {
            match transcription.await {
                Ok(text) => events(SttEvent::Final(text)),
                Err(mut failure) => {
                    // This already is the last resort.
                    failure.try_fallback = false;
                    events(SttEvent::Failed(failure));
                }
            }
        });
    }
}

impl Drop for FileSession {
    fn drop(&mut self) {
        wipe_samples(&mut self.samples);
    }
}
