//! When a call begins and when it is over, told from who has the microphone open: the same for
//! Meet in a browser, Zoom, Telegram or anything else, with nothing to know about each.
//!
//! The rules and their numbers come from two MIT-licensed projects (see NOTICE.md): noticing a call
//! from Anarlog, and noticing its end from OpenWhispr.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// A search by voice or a permission prompt holds the microphone for less than this.
const HELD_FOR: Duration = Duration::from_secs(15);
/// After asking about an app, how long before asking about it again.
const COOLDOWN: Duration = Duration::from_secs(10 * 60);

/// Programs that open the microphone for something other than a call: dictation, recorders,
/// assistants and the system itself. By program name, in lower case and without `.exe` or `.app`.
const NOT_CALLS: &[&str] = &[
    // Yozma itself: its other copies too, not only the one that is asking.
    "yozma",
    "yozma-desktop",
    // Dictation and assistants.
    "wispr flow",
    "willow",
    "superwhisper",
    "voiceink",
    "macwhisper",
    "aqua voice",
    "siri",
    "corespeechd",
    "corespeechd_system",
    "assistantd",
    "dictationim",
    "chatgpt",
    "codex",
    "claude",
    "raycast",
    "voiceaccess",
    "speechruntime",
    "textinputhost",
    "cortana",
    // Editors and terminals with dictation of their own.
    "code",
    "visual studio code",
    "cursor",
    "windsurf",
    "warp",
    // Recorders.
    "voice memos",
    "voicememos",
    "soundrec",
    "voicerecorder",
    "descript",
    "audacity",
    "garageband",
    "obs",
    "obs64",
    "obs32",
    "loom",
    "cap",
    "kap",
    "capcut",
    "cleanshot x",
    "screen studio",
    "screenflow",
    "camtasia",
    "snagit",
    "snagit32",
    "quicktime player",
    "gamebar",
    "gamebarftserver",
    // The system: the level meter in its settings, and its sound service.
    "systemsettings",
    "system settings",
    "svchost",
    "audiodg",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallApp {
    /// The program's name in lower case, the same each time it runs.
    pub id: String,
    /// As a person knows it.
    pub name: String,
}

/// Whether this app holding the microphone can mean a call.
pub fn is_call(app: &CallApp) -> bool {
    !NOT_CALLS.contains(&app.id.as_str())
}

/// Notices that an app has begun a call. Told every second or so who has the microphone open.
#[derive(Default)]
pub struct CallWatch {
    /// Who had it at the last look. `None` before the first: a call already on is not a new one.
    before: Option<HashSet<String>>,
    /// Since when each has held it.
    waiting: HashMap<String, Instant>,
    asked: HashMap<String, Instant>,
}

impl CallWatch {
    /// The app that has just been in a call long enough to ask about. `busy` while a meeting is
    /// being recorded already: nothing to ask then, nor afterwards about the same call.
    pub fn look(&mut self, apps: &[CallApp], busy: bool, now: Instant) -> Option<CallApp> {
        let here: HashSet<String> = apps.iter().map(|app| app.id.clone()).collect();
        self.asked.retain(|_, at| now.saturating_duration_since(*at) < COOLDOWN);
        self.waiting.retain(|id, _| here.contains(id));
        if let Some(before) = &self.before {
            for app in apps {
                if !before.contains(&app.id) && is_call(app) && !self.asked.contains_key(&app.id) {
                    self.waiting.insert(app.id.clone(), now);
                }
            }
        }
        self.before = Some(here);
        if busy {
            for id in self.waiting.drain().map(|(id, _)| id) {
                self.asked.insert(id, now);
            }
            return None;
        }
        let found =
            apps.iter().find(|app| self.waiting.get(&app.id).is_some_and(|since| now.saturating_duration_since(*since) >= HELD_FOR))?;
        self.waiting.remove(&found.id);
        self.asked.insert(found.id.clone(), now);
        Some(found.clone())
    }
}

/// The microphone must stay free this long. A headset being changed, a screen being shared or an
/// app that lets go of the microphone on mute all look like the end of a call for a moment.
const FREE_FOR: Duration = Duration::from_secs(5);
/// Held for less than this, it was no call: Siri, or a meter in the settings.
const REAL_CALL: Duration = Duration::from_secs(30);
/// Looks further apart than this mean the computer slept; what was seen before is out of date.
const SLEPT: Duration = Duration::from_secs(5);

/// Notices that the call being recorded is over. A meeting that never had a call, such as one in a
/// room, never ends by this.
#[derive(Default)]
pub struct CallEnd {
    /// Since when another app has held the microphone.
    held: Option<Instant>,
    /// A real call was on and has let go of the microphone.
    let_go: bool,
    quiet_since: Option<Instant>,
    looked: Option<Instant>,
}

impl CallEnd {
    /// `held`: another app has the microphone; `None` if that cannot be told. `others`: something is
    /// playing, so the call may be on with our side muted. True once, when it is over.
    pub fn look(&mut self, held: Option<bool>, others: bool, now: Instant) -> bool {
        let slept = self.looked.is_some_and(|at| now.saturating_duration_since(at) > SLEPT);
        self.looked = Some(now);
        if slept {
            self.quiet_since = None;
            self.let_go = false;
            self.held = self.held.map(|_| now);
        }
        match held {
            None => {
                self.held = None;
                self.let_go = false;
            }
            Some(true) => {
                self.held.get_or_insert(now);
                self.let_go = false;
            }
            Some(false) => {
                if let Some(since) = self.held.take() {
                    self.let_go = now.saturating_duration_since(since) >= REAL_CALL;
                }
            }
        }
        if !self.let_go || others {
            self.quiet_since = None;
            return false;
        }
        let since = *self.quiet_since.get_or_insert(now);
        if now.saturating_duration_since(since) < FREE_FOR {
            return false;
        }
        self.let_go = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str) -> CallApp {
        CallApp { id: id.into(), name: id.to_uppercase() }
    }

    /// Looks every second from `from` to `to`, and says when a call was noticed.
    fn watch(watch: &mut CallWatch, start: Instant, (from, to): (u64, u64), apps: &[CallApp], busy: bool) -> Vec<(u64, String)> {
        (from..=to).filter_map(|s| watch.look(apps, busy, start + Duration::from_secs(s)).map(|app| (s, app.id))).collect()
    }

    #[test]
    fn a_call_is_asked_about_once_after_fifteen_seconds() {
        let (start, mut calls) = (Instant::now(), CallWatch::default());
        assert!(watch(&mut calls, start, (0, 0), &[], false).is_empty());
        let chrome = [app("chrome")];
        assert_eq!(watch(&mut calls, start, (1, 300), &chrome, false), [(16, "chrome".to_string())]);
        // Left and joined again within ten minutes: not asked again. After that, asked.
        assert!(watch(&mut calls, start, (301, 301), &[], false).is_empty());
        assert!(watch(&mut calls, start, (302, 400), &chrome, false).is_empty());
        assert!(watch(&mut calls, start, (401, 700), &[], false).is_empty());
        assert_eq!(watch(&mut calls, start, (701, 760), &chrome, false), [(716, "chrome".to_string())]);
    }

    #[test]
    fn what_is_short_already_on_or_no_call_is_not_asked_about() {
        let (start, mut calls) = (Instant::now(), CallWatch::default());
        // Already in it when Yozma started.
        assert!(watch(&mut calls, start, (0, 60), &[app("zoom")], false).is_empty());
        assert!(watch(&mut calls, start, (61, 61), &[], false).is_empty());
        assert!(watch(&mut calls, start, (62, 75), &[app("chrome")], false).is_empty());
        assert!(watch(&mut calls, start, (76, 76), &[], false).is_empty());
        assert!(watch(&mut calls, start, (77, 200), &[app("wispr flow"), app("obs64")], false).is_empty());
    }

    #[test]
    fn nothing_is_asked_while_recording_nor_after_it_about_the_same_call() {
        let (start, mut calls) = (Instant::now(), CallWatch::default());
        assert!(watch(&mut calls, start, (0, 0), &[], false).is_empty());
        let telegram = [app("telegram")];
        assert!(watch(&mut calls, start, (1, 100), &telegram, true).is_empty());
        assert!(watch(&mut calls, start, (101, 200), &telegram, false).is_empty());
        // Another app's call is another call.
        let both = [app("telegram"), app("zoom")];
        assert_eq!(watch(&mut calls, start, (201, 230), &both, false), [(216, "zoom".to_string())]);
    }

    /// Each stretch: how many seconds, who holds the microphone, and whether anything plays.
    fn ended_at(stretches: &[(u64, Option<bool>, bool)]) -> Option<u64> {
        let (start, mut end, mut s) = (Instant::now(), CallEnd::default(), 0);
        for &(seconds, held, others) in stretches {
            for _ in 0..seconds {
                if end.look(held, others, start + Duration::from_secs(s)) {
                    return Some(s);
                }
                s += 1;
            }
        }
        None
    }

    #[test]
    fn it_is_over_five_quiet_seconds_after_the_microphone_is_let_go() {
        assert_eq!(ended_at(&[(60, Some(true), true), (20, Some(false), false)]), Some(65));
        // The others are still heard: we are only muted.
        assert_eq!(ended_at(&[(60, Some(true), true), (30, Some(false), true), (20, Some(false), false)]), Some(95));
    }

    #[test]
    fn a_changed_headset_or_a_short_hold_does_not_end_it() {
        let flap = [(60, Some(true), false), (4, Some(false), false), (60, Some(true), false), (4, Some(false), false)];
        assert_eq!(ended_at(&flap), None);
        assert_eq!(ended_at(&[(20, Some(true), false), (600, Some(false), false)]), None);
    }

    #[test]
    fn a_meeting_in_a_room_and_a_mac_that_cannot_tell_go_on() {
        assert_eq!(ended_at(&[(3_600, Some(false), false)]), None);
        assert_eq!(ended_at(&[(60, Some(true), true), (600, None, false)]), None);
    }

    #[test]
    fn waking_up_does_not_end_it_at_once() {
        let (start, mut end) = (Instant::now(), CallEnd::default());
        let at = |s| start + Duration::from_secs(s);
        for s in 0..60 {
            assert!(!end.look(Some(true), false, at(s)));
        }
        assert!(!end.look(Some(false), false, at(5_000)));
        assert!(!end.look(Some(false), false, at(5_004)));
        assert!(!end.look(Some(false), false, at(5_008)));
    }
}
