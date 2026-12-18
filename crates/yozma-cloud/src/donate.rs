//! Donating voices, only for someone who said yes in the app. Each finished dictation's audio goes
//! with what the model heard; if the person then fixes the text where it landed, the fix follows.
//! Shared by the desktop and the phone: each says when donating is wanted and how big a voice may
//! be right now (a phone on mobile data sends only short ones).
//!
//! Best effort and quiet: nothing here may slow or fail a dictation. A voice that cannot be sent
//! is dropped, never kept for later, so nothing piles up on the computer. The backend refuses
//! everything while its switch is off or the consent has been taken back.

use crate::{Cloud, ErrorKind};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use yozma_core::record::SessionRecord;

/// Whether the person agreed to donate, as the app's settings say right now.
pub type Wanted = Arc<dyn Fn() -> bool + Send + Sync>;
/// The largest WAV worth sending right now, in bytes.
pub type SizeLimit = Arc<dyn Fn() -> usize + Send + Sync>;

/// What the backend takes in one request: seven minutes of 16 kHz mono.
const MOST_SAMPLES: usize = 7 * 60 * 16_000;
/// Fixes come a few seconds after a dictation, so only the last few need remembering.
const REMEMBERED: usize = 8;
/// After the backend says no, it is asked again only this much later.
const REFUSED_FOR: Duration = Duration::from_secs(30 * 60);

#[derive(Clone)]
pub struct Donor {
    cloud: Arc<Cloud>,
    wanted: Wanted,
    size_limit: SizeLimit,
    runtime: Handle,
    /// The text that was inserted and the donated voice it belongs to, newest last.
    recent: Arc<Mutex<VecDeque<(String, String)>>>,
    /// Dictations already handed over: a dictation can be saved as finished more than once.
    sent: Arc<Mutex<VecDeque<String>>>,
    /// When the backend last said donating is off or not agreed to.
    refused_at: Arc<Mutex<Option<Instant>>>,
}

impl Donor {
    pub fn new(cloud: Arc<Cloud>, wanted: Wanted, size_limit: SizeLimit, runtime: Handle) -> Self {
        Self { cloud, wanted, size_limit, runtime, recent: Arc::default(), sent: Arc::default(), refused_at: Arc::default() }
    }

    fn wanted(&self) -> bool {
        let refused = self.refused_at.lock().unwrap().is_some_and(|at| at.elapsed() < REFUSED_FOR);
        !refused && (self.wanted)() && self.cloud.is_signed_in()
    }

    /// After a dictation that went well. The audio is the engine's own copy, kept for this.
    pub fn finished(&self, record: &SessionRecord) {
        let (Some(audio), Some(final_text)) = (&record.audio, &record.final_text) else { return };
        if !self.wanted() {
            return;
        }
        {
            let mut sent = self.sent.lock().unwrap();
            if sent.contains(&record.id) {
                return;
            }
            sent.push_back(record.id.clone());
            while sent.len() > REMEMBERED {
                sent.pop_front();
            }
        }
        // Decoding and wrapping take a moment on a long dictation; the engine does not wait for it.
        let audio = audio.0.clone();
        let locale = record.locale_hint.split(',').next().filter(|hint| !hint.is_empty()).unwrap_or("uz").to_string();
        let transcript = record.raw.clone();
        let inserted = final_text.trim().to_string();
        let donor = self.clone();
        self.runtime.spawn(async move {
            let Some(samples) = yozma_core::adpcm::decode(&audio) else { return };
            if samples.is_empty() || samples.len() > MOST_SAMPLES {
                return;
            }
            let duration_ms = (samples.len() / 16) as u64;
            let wav = yozma_stt::wav_bytes(&samples);
            // Too big for now (a phone on mobile data): dropped, never kept for later.
            if wav.len() > (donor.size_limit)() {
                return;
            }
            match donor.send(&locale, duration_ms, wav, transcript.as_deref()).await {
                Ok(id) => donor.remember(inserted, id),
                Err(error) if error.kind == ErrorKind::VoiceRefused => {
                    log::info!("the backend takes no voices now");
                    *donor.refused_at.lock().unwrap() = Some(Instant::now());
                }
                Err(error) => log::warn!("a voice was not donated: {:?}", error.kind),
            }
        });
    }

    async fn send(&self, locale: &str, duration_ms: u64, wav: Vec<u8>, transcript: Option<&str>) -> Result<String, crate::CloudError> {
        let upload = self.cloud.voice_upload(locale, duration_ms, wav.len(), transcript).await?;
        self.cloud.put_voice(&upload.upload_url, wav).await?;
        self.cloud.voice_complete(&upload.id).await?;
        Ok(upload.id)
    }

    fn remember(&self, inserted: String, id: String) {
        let mut recent = self.recent.lock().unwrap();
        recent.push_back((inserted, id));
        while recent.len() > REMEMBERED {
            recent.pop_front();
        }
    }

    /// The person changed `inserted` into `corrected` where it landed. Windows only for now: a
    /// Mac cannot read the field yet.
    pub fn corrected(&self, inserted: &str, corrected: &str) {
        if !self.wanted() || corrected.trim().is_empty() || corrected.trim() == inserted.trim() {
            return;
        }
        let id = self.recent.lock().unwrap().iter().rev().find(|(text, _)| text == inserted.trim()).map(|(_, id)| id.clone());
        let Some(id) = id else { return };
        let (cloud, corrected) = (self.cloud.clone(), corrected.trim().to_string());
        self.runtime.spawn(async move {
            if let Err(error) = cloud.voice_correction(&id, &corrected).await {
                log::warn!("a fix did not reach a donated voice: {:?}", error.kind);
            }
        });
    }
}
