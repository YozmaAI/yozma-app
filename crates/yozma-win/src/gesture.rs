//! Turns raw presses of the dictation key into intentions.
//!
//! Caps Lock keeps its normal job: a single short tap still toggles capitals. That means
//! a tap can only be recognised once the double-tap window has passed, so its action
//! fires from `on_tick` rather than from the key release.

/// How long the key must stay down before it counts as push-to-talk.
pub const HOLD_MS: u64 = 250;
/// How long the key must stay down before the microphone is got going, ahead of push-to-talk, so
/// the first words said during the hold are kept. A plain tap of Caps Lock, or Fn pressed for a
/// shortcut, is usually over by now and never touches the microphone.
pub const PRIME_MS: u64 = 120;
/// How long after a tap a second press still counts as a double tap.
pub const DOUBLE_TAP_MS: u64 = 350;
/// Another key this soon after push-to-talk started means the key was meant for a shortcut, like
/// Right Ctrl+C: the dictation that just began is dropped. Later, a stray key is only typing.
pub const COMBO_GRACE_MS: u64 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GestureAction {
    StartPushToTalk,
    StopPushToTalk,
    StartHandsFree,
    StopHandsFree,
    /// The press was an ordinary tap: the key's normal function must be replayed.
    Tap,
    /// Another key came while this one was down: it is part of a shortcut. Its press has to be
    /// put back in front of the other key, and its release goes through as usual.
    Combo,
    /// The same, after push-to-talk had just started: the dictation is dropped without a trace.
    AbandonPushToTalk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    /// Down, too early to tell a hold from a tap. `primed` once it has been down for `PRIME_MS`.
    Pressed {
        since: u64,
        primed: bool,
    },
    Holding {
        since: u64,
    },
    /// Used together with another key; nothing more happens until it is let go.
    Combo,
    /// First tap released, waiting to see if a second one follows.
    TapReleased {
        at: u64,
    },
    /// Second press of a double tap, waiting for release.
    SecondPress,
    HandsFree,
    /// The press that stopped hands-free, waiting for release.
    StoppingPress,
}

#[derive(Debug, Clone)]
pub struct Gesture {
    state: State,
    /// Whether the microphone was last told to be primed, as `take_prime_change` reported it.
    primed_reported: bool,
    /// Only holding means anything: a tap is given back at once, with no waiting for a second one.
    only_held: bool,
}

impl Default for Gesture {
    fn default() -> Self {
        Self { state: State::Idle, primed_reported: false, only_held: false }
    }
}

impl Gesture {
    /// For a key with no hands-free of its own.
    pub fn only_held() -> Self {
        Self { only_held: true, ..Self::default() }
    }

    /// Call on key-down. Auto-repeat must be filtered out by the caller.
    pub fn on_down(&mut self, now: u64) -> Option<GestureAction> {
        match self.state {
            State::Idle => {
                self.state = State::Pressed { since: now, primed: false };
                None
            }
            State::TapReleased { at } if now.saturating_sub(at) <= DOUBLE_TAP_MS => {
                self.state = State::SecondPress;
                Some(GestureAction::StartHandsFree)
            }
            // The window had expired but no tick arrived yet: the old tap is still owed.
            State::TapReleased { .. } => {
                self.state = State::Pressed { since: now, primed: false };
                Some(GestureAction::Tap)
            }
            State::HandsFree => {
                self.state = State::StoppingPress;
                Some(GestureAction::StopHandsFree)
            }
            State::Pressed { .. } | State::Holding { .. } | State::SecondPress | State::StoppingPress | State::Combo => None,
        }
    }

    pub fn on_up(&mut self, now: u64) -> Option<GestureAction> {
        match self.state {
            State::Pressed { since, .. } if now.saturating_sub(since) < HOLD_MS && !self.only_held => {
                self.state = State::TapReleased { at: now };
                None
            }
            // A tick was missed: the press was long enough to be a hold that has already ended. Or it was short, and
            // nothing else can come of it.
            State::Pressed { .. } => {
                self.state = State::Idle;
                Some(GestureAction::Tap)
            }
            State::Holding { .. } => {
                self.state = State::Idle;
                Some(GestureAction::StopPushToTalk)
            }
            State::Combo => {
                self.state = State::Idle;
                None
            }
            State::SecondPress => {
                self.state = State::HandsFree;
                None
            }
            State::StoppingPress => {
                self.state = State::Idle;
                None
            }
            State::Idle | State::TapReleased { .. } | State::HandsFree => None,
        }
    }

    /// Call regularly while `needs_tick` is true.
    pub fn on_tick(&mut self, now: u64) -> Option<GestureAction> {
        match self.state {
            State::Pressed { since, .. } if now.saturating_sub(since) >= HOLD_MS => {
                self.state = State::Holding { since: now };
                Some(GestureAction::StartPushToTalk)
            }
            State::Pressed { since, primed: false } if now.saturating_sub(since) >= PRIME_MS => {
                self.state = State::Pressed { since, primed: true };
                None
            }
            State::TapReleased { at } if now.saturating_sub(at) > DOUBLE_TAP_MS => {
                self.state = State::Idle;
                Some(GestureAction::Tap)
            }
            _ => None,
        }
    }

    /// Call when any other key is pressed while this one is down.
    pub fn on_other_key(&mut self, now: u64) -> Option<GestureAction> {
        match self.state {
            State::Pressed { .. } => {
                self.state = State::Combo;
                Some(GestureAction::Combo)
            }
            State::Holding { since } if now.saturating_sub(since) < COMBO_GRACE_MS => {
                self.state = State::Combo;
                Some(GestureAction::AbandonPushToTalk)
            }
            _ => None,
        }
    }

    /// Whether the microphone should be primed: the key has been down a while and it is still
    /// not known whether this is push-to-talk.
    pub fn is_primed(&self) -> bool {
        matches!(self.state, State::Pressed { primed: true, .. })
    }

    /// `Some(true)` when the microphone should now be primed, `Some(false)` when that has ended,
    /// whichever way: push-to-talk began (and took the microphone over), the key was let go, or it
    /// turned out to be a shortcut. Call after every other call, once its action was delivered.
    pub fn take_prime_change(&mut self) -> Option<bool> {
        let primed = self.is_primed();
        (primed != self.primed_reported).then(|| {
            self.primed_reported = primed;
            primed
        })
    }

    /// Whether the key is being used with another one, so its events belong to the system.
    pub fn is_combo(&self) -> bool {
        self.state == State::Combo
    }

    /// Whether something is being said with it, or it is down and that may still begin.
    pub fn is_in_use(&self) -> bool {
        !matches!(self.state, State::Idle | State::TapReleased { .. })
    }

    pub fn needs_tick(&self) -> bool {
        matches!(self.state, State::Pressed { .. } | State::TapReleased { .. })
    }

    /// A hands-free session began some other way: the next press is the one that ends it.
    pub fn latch_hands_free(&mut self) {
        self.state = State::HandsFree;
    }

    /// The session ended on its own, for example Esc was pressed or it hit the time limit.
    pub fn reset(&mut self) {
        self.state = State::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use GestureAction::*;

    #[test]
    fn hold_starts_and_release_stops_push_to_talk() {
        let mut g = Gesture::default();
        assert_eq!(g.on_down(0), None);
        assert_eq!(g.on_tick(100), None);
        assert_eq!(g.on_tick(250), Some(StartPushToTalk));
        assert_eq!(g.on_tick(300), None);
        assert_eq!(g.on_up(2000), Some(StopPushToTalk));
        assert!(!g.needs_tick());
    }

    #[test]
    fn single_tap_replays_caps_lock_after_the_window() {
        let mut g = Gesture::default();
        g.on_down(0);
        assert_eq!(g.on_up(80), None);
        assert_eq!(g.on_tick(300), None);
        assert_eq!(g.on_tick(431), Some(Tap));
        assert!(!g.needs_tick());
    }

    #[test]
    fn double_tap_toggles_hands_free() {
        let mut g = Gesture::default();
        g.on_down(0);
        g.on_up(80);
        assert_eq!(g.on_down(200), Some(StartHandsFree));
        assert_eq!(g.on_up(280), None);
        assert!(!g.needs_tick());
        // Nothing else may stop it except the next press.
        assert_eq!(g.on_tick(9000), None);
        assert_eq!(g.on_down(10000), Some(StopHandsFree));
        assert_eq!(g.on_up(10080), None);
        assert_eq!(g.on_down(20000), None);
    }

    #[test]
    fn slow_second_press_is_a_new_gesture_and_the_tap_is_not_lost() {
        let mut g = Gesture::default();
        g.on_down(0);
        g.on_up(80);
        assert_eq!(g.on_down(800), Some(Tap));
        assert_eq!(g.on_tick(1050), Some(StartPushToTalk));
        assert_eq!(g.on_up(1500), Some(StopPushToTalk));
    }

    #[test]
    fn a_key_that_is_only_held_gives_a_tap_back_at_once() {
        let mut g = Gesture::only_held();
        g.on_down(0);
        assert_eq!(g.on_up(80), Some(Tap));
        assert_eq!(g.on_down(150), None, "no hands-free from a second tap");
        assert_eq!(g.on_up(200), Some(Tap));
        g.on_down(1_000);
        assert_eq!(g.on_tick(1_250), Some(StartPushToTalk));
        assert_eq!(g.on_up(3_000), Some(StopPushToTalk));
    }

    #[test]
    fn holding_the_second_press_does_not_start_push_to_talk() {
        let mut g = Gesture::default();
        g.on_down(0);
        g.on_up(80);
        g.on_down(200);
        assert_eq!(g.on_tick(1000), None);
        assert_eq!(g.on_up(1500), None);
    }

    #[test]
    fn a_stalled_timer_never_loses_the_release() {
        let mut g = Gesture::default();
        g.on_down(0);
        assert_eq!(g.on_up(600), Some(Tap));
        assert!(!g.needs_tick());
    }

    #[test]
    fn reset_returns_to_idle_from_any_session() {
        let mut g = Gesture::default();
        g.on_down(0);
        g.on_tick(300);
        g.reset();
        assert_eq!(g.on_up(400), None);
        assert_eq!(g.on_down(500), None);
        assert_eq!(g.on_tick(760), Some(StartPushToTalk));
    }

    #[test]
    fn a_session_started_elsewhere_ends_with_the_next_press() {
        let mut g = Gesture::default();
        g.latch_hands_free();
        assert_eq!(g.on_down(100), Some(StopHandsFree));
        assert_eq!(g.on_up(160), None);
        assert_eq!(g.on_down(1000), None, "and then the key works as before");
    }

    #[test]
    fn another_key_while_pressed_is_a_shortcut_and_starts_nothing() {
        let mut g = Gesture::default();
        g.on_down(0);
        assert_eq!(g.on_other_key(60), Some(Combo));
        assert!(g.is_combo());
        assert!(!g.needs_tick(), "no push-to-talk comes later");
        assert_eq!(g.on_tick(400), None);
        assert_eq!(g.on_down(450), None, "a repeat changes nothing");
        assert_eq!(g.on_up(500), None, "and no tap is replayed: the key already did its job");
        assert!(!g.is_combo());
        assert_eq!(g.on_down(2000), None);
        assert_eq!(g.on_tick(2250), Some(StartPushToTalk), "the next press dictates as usual");
    }

    #[test]
    fn a_shortcut_right_after_push_to_talk_started_drops_that_dictation() {
        let mut g = Gesture::default();
        g.on_down(0);
        assert_eq!(g.on_tick(250), Some(StartPushToTalk));
        assert_eq!(g.on_other_key(400), Some(AbandonPushToTalk));
        assert_eq!(g.on_up(600), None, "nothing to stop any more");
    }

    #[test]
    fn a_stray_key_during_a_long_dictation_is_only_typing() {
        let mut g = Gesture::default();
        g.on_down(0);
        g.on_tick(250);
        assert_eq!(g.on_other_key(250 + COMBO_GRACE_MS), None);
        assert_eq!(g.on_up(5000), Some(StopPushToTalk));
    }

    #[test]
    fn other_keys_mean_nothing_when_the_key_is_not_held() {
        let mut g = Gesture::default();
        assert_eq!(g.on_other_key(0), None);
        g.on_down(10);
        g.on_up(80);
        assert_eq!(g.on_other_key(100), None, "typing right after a tap");
        g.on_down(200);
        g.on_up(260);
        assert_eq!(g.on_other_key(5000), None, "or during hands-free");
    }

    /// Runs a call and then reads the priming change, as the hooks do.
    fn primed_after(g: &mut Gesture, call: impl FnOnce(&mut Gesture) -> Option<GestureAction>) -> (Option<GestureAction>, Option<bool>) {
        let action = call(g);
        (action, g.take_prime_change())
    }

    #[test]
    fn a_hold_primes_the_mic_before_push_to_talk_starts_and_hands_it_over() {
        let mut g = Gesture::default();
        assert_eq!(primed_after(&mut g, |g| g.on_down(0)), (None, None));
        assert_eq!(primed_after(&mut g, |g| g.on_tick(PRIME_MS - 1)), (None, None));
        assert_eq!(primed_after(&mut g, |g| g.on_tick(PRIME_MS)), (None, Some(true)));
        assert_eq!(primed_after(&mut g, |g| g.on_tick(PRIME_MS + 15)), (None, None), "said once");
        assert_eq!(primed_after(&mut g, |g| g.on_tick(HOLD_MS)), (Some(StartPushToTalk), Some(false)), "the start comes first");
        assert_eq!(primed_after(&mut g, |g| g.on_up(2000)), (Some(StopPushToTalk), None));
    }

    #[test]
    fn a_quick_tap_never_touches_the_mic() {
        let mut g = Gesture::default();
        g.on_down(0);
        assert_eq!(primed_after(&mut g, |g| g.on_tick(PRIME_MS - 20)), (None, None));
        assert_eq!(primed_after(&mut g, |g| g.on_up(PRIME_MS - 10)), (None, None));
        assert_eq!(primed_after(&mut g, |g| g.on_tick(PRIME_MS + DOUBLE_TAP_MS)), (Some(Tap), None));
    }

    #[test]
    fn a_slow_tap_lets_the_primed_mic_go_at_the_release() {
        let mut g = Gesture::default();
        g.on_down(0);
        assert_eq!(primed_after(&mut g, |g| g.on_tick(PRIME_MS)), (None, Some(true)));
        assert_eq!(primed_after(&mut g, |g| g.on_up(HOLD_MS - 30)), (None, Some(false)), "at once, not after the double-tap wait");
    }

    #[test]
    fn a_shortcut_lets_the_primed_mic_go() {
        let mut g = Gesture::default();
        g.on_down(0);
        g.on_tick(PRIME_MS);
        assert_eq!(g.take_prime_change(), Some(true));
        assert_eq!(primed_after(&mut g, |g| g.on_other_key(PRIME_MS + 20)), (Some(Combo), Some(false)));
    }

    #[test]
    fn a_reset_lets_the_primed_mic_go() {
        let mut g = Gesture::default();
        g.on_down(0);
        g.on_tick(PRIME_MS);
        assert_eq!(g.take_prime_change(), Some(true));
        g.reset();
        assert_eq!(g.take_prime_change(), Some(false));
    }

    #[test]
    fn the_second_press_of_a_double_tap_primes_nothing() {
        let mut g = Gesture::default();
        g.on_down(0);
        g.on_up(60);
        assert_eq!(primed_after(&mut g, |g| g.on_down(200)), (Some(StartHandsFree), None));
        assert_eq!(primed_after(&mut g, |g| g.on_tick(200 + PRIME_MS)), (None, None));
    }

    #[test]
    fn repeated_down_events_are_ignored() {
        let mut g = Gesture::default();
        g.on_down(0);
        assert_eq!(g.on_down(30), None);
        g.on_tick(260);
        assert_eq!(g.on_down(300), None);
        assert_eq!(g.on_up(400), Some(StopPushToTalk));
    }
}
