//! Watches for calls while Yozma runs: offers to write one down when it begins, and ends the
//! recording when it is over. The rules are in `yozma_core::calls`.

use crate::Meetings;
use std::time::{Duration, Instant};
use yozma_core::calls::{CallApp, CallEnd, CallWatch, is_call};
use yozma_win::mic_use::MicUse;

const LOOK_EVERY: Duration = Duration::from_secs(1);
/// Nobody has the microphone open: the usual state, looked at less often.
const LOOK_EVERY_IDLE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallNews {
    /// An app is in a call that is not being recorded.
    Began(CallApp),
    /// The call last told about is over, or is being recorded now: there is nothing to offer.
    Gone,
    /// The call is over, and so is the recording of it, with this id.
    Over(i64),
}

impl Meetings {
    /// Until Yozma closes. `tell` is called on the watching thread.
    pub fn watch_calls(&self, tell: impl Fn(CallNews) + Send + 'static) {
        let weak = self.downgrade();
        let spawned = std::thread::Builder::new().name("yozma-calls".into()).spawn(move || {
            let mic = match MicUse::new() {
                Ok(mic) => mic,
                Err(error) => return log::info!("calls: this system does not tell who has the microphone: {error}"),
            };
            let (mut watch, mut offered, mut ending) = (CallWatch::default(), None::<String>, None::<(i64, CallEnd)>);
            loop {
                let Some(meetings) = weak.upgrade() else { return };
                let users = mic.now().inspect_err(|error| log::debug!("calls: {error}")).ok();
                let apps: Option<Vec<CallApp>> =
                    users.map(|users| users.into_iter().map(|user| CallApp { id: user.id, name: user.name }).collect());
                let (state, now) = (meetings.state(), Instant::now());
                let busy = state.recording.is_some() || state.finishing.is_some();

                if let Some(apps) = &apps {
                    if offered.as_ref().is_some_and(|id| busy || !apps.iter().any(|app| app.id == *id)) {
                        offered = None;
                        tell(CallNews::Gone);
                    }
                    if let Some(app) = watch.look(apps, busy, now) {
                        log::info!("calls: {} is in a call", app.id);
                        offered = Some(app.id.clone());
                        tell(CallNews::Began(app));
                    }
                }

                match state.recording {
                    None => ending = None,
                    Some(id) => {
                        let (watched, end) = ending.get_or_insert_with(|| (id, CallEnd::default()));
                        if *watched != id {
                            (*watched, *end) = (id, CallEnd::default());
                        }
                        // Without the computer's sound, a muted microphone cannot be told from the end.
                        let held = apps.as_ref().filter(|_| !state.only_mic).map(|apps| apps.iter().any(is_call));
                        if end.look(held, meetings.others_are_heard(), now) {
                            log::info!("calls: the call is over, the recording ends");
                            meetings.stop();
                            tell(CallNews::Over(id));
                        }
                    }
                }
                drop(meetings);
                std::thread::sleep(if apps.is_some_and(|apps| apps.is_empty()) && ending.is_none() { LOOK_EVERY_IDLE } else { LOOK_EVERY });
            }
        });
        if let Err(error) = spawned {
            log::error!("calls: no thread: {error}");
        }
    }
}
