//! Plugs the backend into the speech providers.

use crate::client::{Cloud, CloudError, ErrorKind, parse};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use std::sync::Arc;
use std::time::Duration;
use yozma_core::ports::SttRequest;
use yozma_stt::{
    ConnectError, FileRoute, SocketFuture, SocketSource, Token, TokenFuture, TokenSource, TranscribeFuture, WarmFuture,
    connect_with_bearer, transcription_mode,
};

/// A little longer than the backend waits for Google, so its answer is what gets reported.
const TRANSCRIBE_TIMEOUT: Duration = Duration::from_secs(35);

pub struct CloudTokens(pub Arc<Cloud>);

impl TokenSource for CloudTokens {
    fn mint(&self) -> TokenFuture {
        let cloud = self.0.clone();
        Box::pin(async move {
            let session = cloud.speech_session().await.map_err(|error| error.stt_failure())?;
            Ok(Token::new(session.token, Duration::from_secs(session.usable_for_seconds)))
        })
    }
}

/// The socket to Clarion, through the backend, which checks the login and the limit and adds the
/// key. What it says stands: a refusal is about the person, a failure leaves the other route open.
pub struct CloudSocket(pub Arc<Cloud>);

impl SocketSource for CloudSocket {
    fn connect(&self) -> SocketFuture {
        let cloud = self.0.clone();
        Box::pin(async move {
            let url = cloud.socket_url("/v1/stt/realtime");
            for last_try in [false, true] {
                let token = cloud.access_token().await.map_err(|error| error.stt_failure())?;
                match connect_with_bearer(&url, &token).await {
                    Ok(socket) => return Ok(socket),
                    Err(ConnectError::Failed(failure)) => return Err(failure),
                    Err(ConnectError::Rejected { status, code }) => {
                        let error = CloudError::from_socket_refusal(status, code.as_deref());
                        if error.kind != ErrorKind::AuthExpired || last_try {
                            return Err(error.stt_failure());
                        }
                        cloud.forget_access(&token).await;
                    }
                }
            }
            unreachable!("the last try always returns")
        })
    }
}

/// The fallback route: audio and dictionary terms pass through the backend, which keeps neither.
pub struct CloudFile(pub Arc<Cloud>);

#[derive(Deserialize)]
struct Transcript {
    text: String,
}

/// A stretch of a dictation, through the backend to its main model (or Clarion on an older
/// backend). It carries the same hints as a whole file, so the model knows the language and the
/// person's own words.
pub struct CloudChunk(pub Arc<Cloud>);

impl FileRoute for CloudChunk {
    fn transcribe(&self, wav: Vec<u8>, request: SttRequest) -> TranscribeFuture {
        send_file(self.0.clone(), "/v1/stt/chunk", wav, request)
    }

    fn warm(&self) -> Option<WarmFuture> {
        let cloud = self.0.clone();
        Some(Box::pin(async move { cloud.warm().await }))
    }
}

impl FileRoute for CloudFile {
    fn transcribe(&self, wav: Vec<u8>, request: SttRequest) -> TranscribeFuture {
        send_file(self.0.clone(), "/v1/stt/transcribe", wav, request)
    }

    fn warm(&self) -> Option<WarmFuture> {
        let cloud = self.0.clone();
        Some(Box::pin(async move { cloud.warm().await }))
    }
}

fn send_file(cloud: Arc<Cloud>, path: &'static str, wav: Vec<u8>, request: SttRequest) -> TranscribeFuture {
    Box::pin(async move {
        let mut url = url::Url::parse(&cloud.url(path)).expect("the base was checked");
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("mode", transcription_mode(&request)).append_pair("languages", &request.language_hints.join(","));
            // Hints a server that does not know them ignores: the kind of app, never the app.
            if let Some(app) = request.app {
                query.append_pair("app", app);
            }
            if let Some(style) = request.style {
                query.append_pair("style", style);
            }
        }
        // In a header because the body is the audio, and in base64 because terms are not ASCII.
        let vocabulary =
            (!request.vocabulary.is_empty()).then(|| STANDARD.encode(serde_json::to_vec(&request.vocabulary).unwrap_or_default()));
        let heard = heard_header(&request);
        let bytes = cloud
            .authorized(|http| {
                let mut request = http.post(url.clone()).header("content-type", "audio/wav").body(wav.clone()).timeout(TRANSCRIBE_TIMEOUT);
                if let Some(terms) = &vocabulary {
                    request = request.header("x-yozma-vocabulary", terms);
                }
                if let Some(heard) = &heard {
                    request = request.header("x-yozma-heard", heard);
                }
                request
            })
            .await
            .map_err(|error| error.stt_failure())?;
        let transcript: Transcript = parse(&bytes).map_err(|error| error.stt_failure())?;
        Ok(transcript.text)
    })
}

/// How terms were misheard, as `{"Payme": ["peymi"]}` in base64, beside the vocabulary. A header of
/// its own, so a server that does not read it simply ignores it.
fn heard_header(request: &SttRequest) -> Option<String> {
    let heard: serde_json::Map<String, serde_json::Value> = request
        .heard_as
        .iter()
        .filter(|(term, _)| request.vocabulary.contains(term))
        .map(|(term, forms)| (term.clone(), serde_json::Value::from(forms.iter().take(5).cloned().collect::<Vec<_>>())))
        .collect();
    (!heard.is_empty()).then(|| STANDARD.encode(serde_json::to_vec(&heard).unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mishearings_travel_only_for_terms_that_are_sent() {
        let request = SttRequest {
            vocabulary: vec!["Payme".into()],
            heard_as: vec![("Payme".into(), vec!["peymi".into()]), ("Other".into(), vec!["x".into()])],
            ..SttRequest::default()
        };
        let decoded = STANDARD.decode(heard_header(&request).unwrap()).unwrap();
        assert_eq!(String::from_utf8(decoded).unwrap(), r#"{"Payme":["peymi"]}"#);
        assert_eq!(heard_header(&SttRequest::default()), None);
    }
}
