//! What a Mac lets Yozma do in other apps, as plain logic.

/// Whether the keys Yozma sends reach other apps. On Windows they always do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typing {
    All,
    /// macOS 27.3 can allow control of a few chosen apps only. It then says yes to "is Yozma
    /// allowed", and drops every key sent to any other app without a word.
    Chosen,
    No,
}

impl Typing {
    pub fn as_str(self) -> &'static str {
        match self {
            Typing::All => "all",
            Typing::Chosen => "chosen",
            Typing::No => "no",
        }
    }
}

/// `every_app` is asked only where the permission can be given app by app.
pub fn typing_state(trusted: bool, app_by_app: bool, every_app: impl FnOnce() -> bool) -> Typing {
    match (trusted, app_by_app) {
        (false, _) => Typing::No,
        (true, false) => Typing::All,
        (true, true) if every_app() => Typing::All,
        (true, true) => Typing::Chosen,
    }
}

/// From macOS 27.3 on. A version that cannot be read counts as a new one: the worst that brings is
/// text copied instead of typed, while the other way round the text would be lost.
pub fn gives_app_by_app(version: Option<&str>) -> bool {
    let Some(version) = version else { return true };
    let mut parts = version.trim().split('.').map(|part| part.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().unwrap_or(Some(0))) {
        (Some(major), Some(minor)) => (major, minor) >= (27, 3),
        _ => true,
    }
}

/// The dictation key as two witnesses tell of it: the state macOS gives when asked, and the events
/// it reports to the app. The first is the better one, since nothing can be missed; the second is
/// for a macOS that would stop answering the first.
#[derive(Debug, Default)]
pub struct KeySight {
    asked_down_at: Option<u64>,
    seen_presses: u32,
    by_report: bool,
}

/// A report that comes this soon after the asked state was down tells of that same press, late.
const LATE_REPORT_MS: u64 = 1000;

impl KeySight {
    /// `presses` counts the reported presses since the app started.
    pub fn is_down(&mut self, now: u64, asked: bool, reported: bool, presses: u32) -> bool {
        let is_new = presses != self.seen_presses;
        self.seen_presses = presses;
        if asked {
            self.asked_down_at = Some(now);
            self.by_report = false;
            return true;
        }
        if is_new && reported {
            self.by_report = self.asked_down_at.is_none_or(|at| now.saturating_sub(at) > LATE_REPORT_MS);
        }
        self.by_report &= reported;
        self.by_report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_yes_for_a_few_chosen_apps_is_not_a_yes() {
        assert_eq!(typing_state(true, true, || false), Typing::Chosen);
        assert_eq!(typing_state(true, true, || true), Typing::All);
        assert_eq!(typing_state(false, true, || true), Typing::No);
    }

    #[test]
    fn an_older_macos_has_one_answer_for_every_app() {
        assert_eq!(typing_state(true, false, || panic!("nothing to ask")), Typing::All);
        assert_eq!(typing_state(false, false, || panic!("nothing to ask")), Typing::No);
    }

    #[test]
    fn the_permission_is_given_app_by_app_from_27_3_on() {
        for older in ["15.8", "26.2.1", "27", "27.0", "27.2.9\n"] {
            assert!(!gives_app_by_app(Some(older)), "{older}");
        }
        for newer in ["27.3", "27.3.1\n", "27.10", "28.0"] {
            assert!(gives_app_by_app(Some(newer)), "{newer}");
        }
        assert!(gives_app_by_app(None), "text copied is better than text lost");
        assert!(gives_app_by_app(Some("new")));
    }

    #[test]
    fn the_key_is_down_for_as_long_as_macos_says_so_when_asked() {
        let mut key = KeySight::default();
        assert!(!key.is_down(0, false, false, 0));
        assert!(key.is_down(15, true, false, 0));
        assert!(key.is_down(30, true, true, 1));
        assert!(!key.is_down(45, false, true, 1), "let go, though the report is not in yet");
        assert!(!key.is_down(60, false, false, 1));
    }

    #[test]
    fn a_report_that_comes_late_is_not_a_second_press() {
        let mut key = KeySight::default();
        assert!(key.is_down(15, true, false, 0));
        assert!(!key.is_down(30, false, false, 0));
        assert!(!key.is_down(400, false, true, 1));
        assert!(!key.is_down(1500, false, true, 1), "still the same report");
    }

    #[test]
    fn reports_alone_are_enough_where_asking_tells_nothing() {
        let mut key = KeySight::default();
        assert!(key.is_down(0, false, true, 1));
        assert!(key.is_down(5000, false, true, 1));
        assert!(!key.is_down(5015, false, false, 1));
        assert!(key.is_down(5100, false, true, 2), "a double press");
    }
}
