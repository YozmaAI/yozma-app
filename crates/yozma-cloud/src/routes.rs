//! Which provider hears which dictation, when everything goes through the backend. The desktop
//! app and the phone build the same routes from here, so they never drift apart.

use crate::{Cloud, CloudChunk, CloudFile, CloudSocket, CloudTokens};
use std::sync::Arc;
use tokio::runtime::Handle;
use yozma_core::ports::{PlanLimits, SttProvider};
use yozma_stt::{ClarionConfig, ClarionRealtime, DictationRouter, FileRoute, GeminiFile, GeminiLive, LiveConfig, TokenPool};

pub struct BackendSpeech {
    pub primary: Arc<dyn SttProvider>,
    /// For whoever chose Russian.
    pub russian: Arc<dyn SttProvider>,
    pub fallback: Arc<dyn SttProvider>,
    pub tokens: Arc<TokenPool>,
}

/// Clarion hears Uzbek best and keeps mixed-in words, but writes Russian in Latin letters, so
/// whoever chose Russian dictates to Gemini Live. Gemini's file route catches what Clarion misses.
/// Also keeps `limits` in step with what the backend says the plan allows.
pub fn backend_speech(cloud: &Arc<Cloud>, limits: &Arc<PlanLimits>, runtime: &Handle) -> BackendSpeech {
    let plan = limits.clone();
    cloud.on_access(move |access| {
        if let Some(seconds) = access.max_dictation_seconds {
            plan.set(seconds, access.clarion_first);
        }
        // The server sends paid plans to Clarion first, and only them: the same line marks a paid plan.
        plan.set_paid(access.clarion_first);
        plan.set_file_first(access.file_first);
        plan.set_live_text(access.live_text.unwrap_or(access.clarion_first));
        plan.set_cloud_speech(access.cloud_speech.unwrap_or(access.clarion_first));
    });
    let tokens = TokenPool::new(Arc::new(CloudTokens(cloud.clone())), runtime.clone());
    let clarion = ClarionRealtime::new(ClarionConfig::default(), Arc::new(CloudSocket(cloud.clone())), runtime.clone());
    let russian = GeminiLive::new(LiveConfig::default(), tokens.clone(), runtime.clone()).with_backend_tokens();
    let google: Arc<dyn FileRoute> = Arc::new(CloudFile(cloud.clone()));
    let stretches: Arc<dyn FileRoute> = Arc::new(CloudChunk(cloud.clone()));
    let file: Arc<dyn SttProvider> = Arc::new(GeminiFile::new(google.clone(), runtime.clone()));
    let route = |paid: Arc<dyn SttProvider>, stretches: Arc<dyn FileRoute>, spare: Option<Arc<dyn FileRoute>>| {
        DictationRouter::new(paid, file.clone(), limits.clone(), stretches, spare, runtime.clone())
    };
    BackendSpeech {
        // When the backend's own model is switched on, Uzbek goes there as files from the start.
        primary: Arc::new(route(Arc::new(clarion), stretches.clone(), Some(google.clone())).following_file_first()),
        // Clarion writes Russian in Latin letters, so a long Russian dictation stays with Google.
        // When the backend's main model takes files, Russian goes there from the start too.
        russian: Arc::new(route(Arc::new(russian), google.clone(), None).following_file_first()),
        fallback: Arc::new(route(file.clone(), stretches, Some(google)).following_file_first()),
        tokens,
    }
}
