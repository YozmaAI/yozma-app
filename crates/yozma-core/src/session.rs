//! The life of one dictation as a pure state machine: inputs go in, effects come out, and
//! nothing here touches a device, the network or the clock. `engine` carries out the effects.
//!
//! ```text
//! idle > arming > recording > stopping > transcribing > processing > inserting > done
//! recording, stopping, transcribing, processing > cancelled (undo for a few seconds)
//! processing > confirming > inserting, when talking to an assistant: Esc still takes it back
//! any active phase > failed(code)   [retry only while the audio is still in memory]
//! inserting > copied (could not insert, the text is ready)
//! ```

use crate::assistant::{Assistant, Turn};
use crate::errors::ErrorCode;
use crate::ports::{BarAction, BarView, Cue, Notice, ShortText, SttFailure};

/// Audio captured after the key is released, so the last syllable is not cut off. People let go
/// once they have finished speaking, and test-build logs showed this wait as pure delay at 300 ms.
pub const TAIL_MS: u64 = 150;
/// Live answered in under a second when audio was sent as spoken and within 9 s for 30 s of
/// audio sent at once, but 3 of 622 benchmark sessions never answered at all, so waiting longer
/// only delays the fallback. The engine adds time for longer recordings.
pub const STT_DEADLINE_MS: u64 = 8_000;
/// How much captured audio the silent-microphone warning judges, counted from the moment the
/// device opened. Counted from the press, a microphone that took 1.4 s to open was judged on its
/// first 100 ms, which a device often fills with zeros while it settles: a false warning, then
/// the recovery a moment later. A dead input is swapped for another after 0.7 s of zeros, which
/// this leaves time for.
pub const MIC_SILENCE_MS: u64 = 2_000;
/// A Clarion session ends at 5 minutes, so the text is finished just before it would.
pub const MAX_RECORDING_MS: u64 = 290 * 1_000;
pub const UNDO_WINDOW_MS: u64 = 5_000;
pub const CANCEL_WINDOW_MS: u64 = 10_000;
/// How long failed audio stays in memory waiting for a retry.
pub const RETRY_WINDOW_MS: u64 = 5 * 60 * 1_000;
pub const TEXT_READY_MS: u64 = 12_000;
pub const NOTICE_MS: u64 = 2_500;
/// An assistant that is done: the person is at something else and has to look up first.
pub const TURNED_MS: u64 = 7_000;
/// How long what was said to an assistant is shown before it goes.
pub const CONFIRM_MS: u64 = 1_500;
/// How long it waits for a yes when it does not go by itself.
pub const ASK_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    PushToTalk,
    HandsFree,
    /// The other key: what is said goes to a coding assistant that is open.
    Assistant,
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Trigger::PushToTalk => "push_to_talk",
            Trigger::HandsFree => "hands_free",
            Trigger::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Arming,
    Recording,
    Stopping,
    Transcribing,
    Processing,
    /// What was said to an assistant is on the bar, and can still be taken back.
    Confirming,
    Inserting,
    Done,
    Copied,
    Cancelled,
    Failed(ErrorCode),
}

impl Phase {
    /// A dictation is under way and a second one may not begin.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Phase::Arming
                | Phase::Recording
                | Phase::Stopping
                | Phase::Transcribing
                | Phase::Processing
                | Phase::Confirming
                | Phase::Inserting
        )
    }

    pub fn can_cancel(self) -> bool {
        self.is_active() && self != Phase::Inserting
    }

    /// Value of the `state` column.
    pub fn as_str(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Arming => "arming",
            Phase::Recording => "recording",
            Phase::Stopping => "stopping",
            Phase::Transcribing => "transcribing",
            Phase::Processing => "processing",
            Phase::Confirming => "confirming",
            Phase::Inserting => "inserting",
            Phase::Done => "done",
            Phase::Copied => "copied",
            Phase::Cancelled => "cancelled",
            Phase::Failed(_) => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Timer {
    Tail,
    SttDeadline,
    MicSilence,
    MaxLength,
    UndoWindow,
    CancelWindow,
    RetryWindow,
    Notice,
    Confirm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertResult {
    Ok,
    /// A safety check said no, or the attempt failed. The text is safe either way.
    NotInserted(ErrorCode),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Start(Trigger),
    Stop,
    Cancel,
    /// The dictation key turned out to be part of a shortcut: drop what just started, quietly.
    Discard,
    MicOpened,
    MicFailed(ErrorCode),
    MicSilent,
    MicRecovered,
    /// The recording turned out too short to contain anything.
    NoAudio,
    SttFinal(String),
    SttFailed(SttFailure),
    /// `changed`: the pipeline's output differs from what the model heard.
    Processed {
        changed: bool,
    },
    InsertDone(InsertResult),
    /// No assistant is open to be talked to.
    NoAssistant,
    /// What was said to an assistant is ready to go. `asks`: only once the person says so.
    ReadyToTell {
        to: Assistant,
        text: ShortText,
        asks: bool,
    },
    /// It arrived there, or why it did not.
    Told(Result<Assistant, ErrorCode>),
    UndoDone {
        ok: bool,
    },
    LastInsertDone(InsertResult),
    CopyDone(Result<(), ErrorCode>),
    NothingToInsert,
    InsertLast,
    CopyLast,
    /// Something outside dictation has a word for the bar.
    Say(Notice),
    Action(BarAction),
    TimerFired(Timer),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SttRoute {
    Primary,
    Fallback,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    NewSession(Trigger),
    OpenMic,
    CloseMic,
    WipeAudio,
    CheckSilence,
    MarkReleased,
    OpenStt(SttRoute),
    ResendAudio,
    FinishStt,
    CloseStt,
    Process(String),
    Insert,
    /// Hand what was said to the assistant.
    Tell,
    InsertLast,
    Copy,
    UndoInsert {
        restore_original: bool,
    },
    Show(BarView),
    SetTimer(Timer, u64),
    CancelTimer(Timer),
    ResetGesture,
    LatchGesture,
    OpenSettings(ErrorCode),
    Cue(Cue),
    /// Write the session down in this state.
    Persist(Phase),
}

const ALL_TIMERS: [Timer; 9] = [
    Timer::Tail,
    Timer::SttDeadline,
    Timer::MicSilence,
    Timer::MaxLength,
    Timer::UndoWindow,
    Timer::CancelWindow,
    Timer::RetryWindow,
    Timer::Notice,
    Timer::Confirm,
];

#[derive(Debug)]
pub struct Machine {
    phase: Phase,
    /// What the bar shows when no short notice is covering it.
    view: BarView,
    hands_free: bool,
    /// It is said to an assistant, not typed.
    telling: bool,
    /// The live connection died while recording. Audio is still arriving and is not lost.
    stt_failure: Option<SttFailure>,
    fallback_tried: bool,
    has_fallback: bool,
}

impl Machine {
    pub fn new(has_fallback: bool) -> Self {
        Self {
            phase: Phase::Idle,
            view: BarView::Idle,
            hands_free: false,
            telling: false,
            stt_failure: None,
            fallback_tried: false,
            has_fallback,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn step(&mut self, input: Input) -> Vec<Effect> {
        let mut out = Vec::new();
        match input {
            Input::Start(trigger) => self.on_start(trigger, &mut out),
            Input::Stop => self.on_stop(&mut out),
            Input::Cancel => self.on_cancel(&mut out),
            Input::Discard => self.on_discard(&mut out),
            Input::MicOpened => {
                if self.phase == Phase::Arming {
                    self.phase = Phase::Recording;
                    // Silence can only be judged from audio, so the wait starts with the device.
                    out.push(Effect::SetTimer(Timer::MicSilence, MIC_SILENCE_MS));
                }
            }
            Input::MicFailed(code) => match self.phase {
                Phase::Arming => {
                    out.extend([Effect::CloseMic, Effect::CloseStt]);
                    self.fail(code, false, &mut out);
                }
                // The device went away mid-sentence: what we already have is still worth sending.
                Phase::Recording => self.on_stop(&mut out),
                _ => {}
            },
            Input::MicSilent => {
                if matches!(self.phase, Phase::Arming | Phase::Recording) {
                    self.show(BarView::Listening { hands_free: self.hands_free, warning: Some(ErrorCode::MicSilent) }, &mut out);
                }
            }
            Input::MicRecovered => {
                if matches!(self.phase, Phase::Arming | Phase::Recording) {
                    self.show(BarView::Listening { hands_free: self.hands_free, warning: None }, &mut out);
                }
            }
            Input::NoAudio => {
                if self.phase == Phase::Transcribing {
                    out.extend([Effect::CloseStt, Effect::CancelTimer(Timer::SttDeadline), Effect::WipeAudio]);
                    out.push(Effect::Persist(Phase::Cancelled));
                    self.phase = Phase::Idle;
                    self.view = BarView::Idle;
                    self.notice(Notice::TooShort, &mut out);
                }
            }
            Input::SttFinal(text) => {
                if self.phase == Phase::Transcribing {
                    out.extend([Effect::CancelTimer(Timer::SttDeadline), Effect::CloseStt]);
                    if text.trim().is_empty() {
                        self.fail(ErrorCode::SttEmpty, false, &mut out);
                    } else {
                        self.phase = Phase::Processing;
                        out.push(Effect::Process(text));
                    }
                }
            }
            Input::SttFailed(failure) => match self.phase {
                Phase::Arming | Phase::Recording | Phase::Stopping => self.stt_failure = Some(failure),
                Phase::Transcribing => self.on_stt_failure(failure, &mut out),
                _ => {}
            },
            Input::Processed { changed } => {
                if self.phase == Phase::Processing {
                    self.phase = Phase::Inserting;
                    self.view = BarView::Inserted { can_restore_original: changed };
                    // The text is safe from here on, so the recording has no further purpose.
                    out.extend([Effect::WipeAudio, Effect::Persist(self.phase), Effect::Insert]);
                }
            }
            Input::InsertDone(result) => {
                if self.phase == Phase::Inserting {
                    match result {
                        InsertResult::Ok => {
                            self.phase = Phase::Done;
                            let view = self.view;
                            self.show(view, &mut out);
                            out.extend([Effect::Persist(self.phase), Effect::SetTimer(Timer::UndoWindow, UNDO_WINDOW_MS)]);
                        }
                        InsertResult::NotInserted(code) => self.text_ready(code, &mut out),
                    }
                }
            }
            Input::NoAssistant => match self.phase {
                Phase::Arming | Phase::Recording if self.telling => {
                    self.on_discard(&mut out);
                    out.push(Effect::ResetGesture);
                    self.notice(Notice::NoAssistant, &mut out);
                }
                // The one named is not there, or none was by the time the words were in.
                Phase::Processing if self.telling => {
                    out.push(Effect::WipeAudio);
                    self.text_ready(ErrorCode::AssistantGone, &mut out);
                }
                _ => {}
            },
            Input::ReadyToTell { to, text, asks } => {
                if self.phase == Phase::Processing {
                    self.phase = Phase::Confirming;
                    self.show(BarView::Telling { to, text, asks }, &mut out);
                    out.push(Effect::SetTimer(Timer::Confirm, if asks { ASK_MS } else { CONFIRM_MS }));
                }
            }
            Input::Told(result) => {
                if self.phase == Phase::Inserting {
                    match result {
                        Ok(to) => {
                            self.phase = Phase::Idle;
                            self.view = BarView::Idle;
                            self.notice(Notice::Told(to), &mut out);
                        }
                        Err(code) => self.text_ready(code, &mut out),
                    }
                }
            }
            Input::UndoDone { ok } => {
                if self.phase == Phase::Done {
                    out.push(Effect::CancelTimer(Timer::UndoWindow));
                    self.phase = Phase::Idle;
                    self.view = BarView::Idle;
                    if ok {
                        out.push(Effect::Show(BarView::Idle));
                    } else {
                        self.notice(Notice::UndoRefused, &mut out);
                    }
                }
            }
            Input::InsertLast => {
                if self.phase.is_active() {
                    self.notice(Notice::Busy, &mut out);
                } else {
                    out.push(Effect::InsertLast);
                }
            }
            Input::LastInsertDone(result) => match result {
                InsertResult::Ok => self.notice(Notice::LastInserted, &mut out),
                InsertResult::NotInserted(code) => {
                    if !self.phase.is_active() {
                        self.text_ready(code, &mut out);
                    }
                }
            },
            Input::CopyLast => {
                if self.phase.is_active() {
                    self.notice(Notice::Busy, &mut out);
                } else {
                    out.push(Effect::Copy);
                }
            }
            Input::CopyDone(result) => match result {
                Ok(()) => {
                    if self.phase == Phase::Copied {
                        self.phase = Phase::Idle;
                        self.view = BarView::Idle;
                    }
                    self.notice(Notice::Copied, &mut out);
                }
                Err(code) => {
                    if !self.phase.is_active() {
                        self.text_ready(code, &mut out);
                    }
                }
            },
            Input::NothingToInsert => self.notice(Notice::NothingToInsert, &mut out),
            Input::Say(notice) => self.notice(notice, &mut out),
            Input::Action(action) => self.on_action(action, &mut out),
            Input::TimerFired(timer) => self.on_timer(timer, &mut out),
        }
        out
    }

    fn on_start(&mut self, trigger: Trigger, out: &mut Vec<Effect>) {
        if self.phase.is_active() {
            // The key is now held or latched for a dictation that will never start.
            out.push(Effect::ResetGesture);
            self.notice(Notice::Busy, out);
            return;
        }
        // Whatever a previous dictation left on offer (undo, retry) ends here.
        out.extend(ALL_TIMERS.map(Effect::CancelTimer));
        out.push(Effect::WipeAudio);

        self.phase = Phase::Arming;
        self.hands_free = trigger == Trigger::HandsFree;
        self.telling = trigger == Trigger::Assistant;
        self.stt_failure = None;
        self.fallback_tried = false;
        out.extend([
            Effect::NewSession(trigger),
            Effect::Cue(Cue::Start),
            Effect::OpenMic,
            Effect::OpenStt(SttRoute::Primary),
            Effect::SetTimer(Timer::MaxLength, MAX_RECORDING_MS),
        ]);
        self.show(BarView::Listening { hands_free: self.hands_free, warning: None }, out);
    }

    fn on_stop(&mut self, out: &mut Vec<Effect>) {
        if matches!(self.phase, Phase::Arming | Phase::Recording) {
            self.phase = Phase::Stopping;
            out.extend([
                Effect::MarkReleased,
                Effect::CancelTimer(Timer::MicSilence),
                Effect::CancelTimer(Timer::MaxLength),
                Effect::SetTimer(Timer::Tail, TAIL_MS),
                // Hands-free can reach here from the time limit with the gesture still latched.
                Effect::ResetGesture,
            ]);
            self.show(BarView::Processing, out);
        }
    }

    fn on_cancel(&mut self, out: &mut Vec<Effect>) {
        if !self.phase.can_cancel() {
            return;
        }
        out.extend(ALL_TIMERS.map(Effect::CancelTimer));
        out.extend([Effect::CloseMic, Effect::CloseStt, Effect::ResetGesture]);
        self.phase = Phase::Cancelled;
        self.show(BarView::Cancelled, out);
        out.extend([Effect::Persist(self.phase), Effect::SetTimer(Timer::CancelWindow, CANCEL_WINDOW_MS)]);
    }

    fn on_discard(&mut self, out: &mut Vec<Effect>) {
        if !matches!(self.phase, Phase::Arming | Phase::Recording) {
            return;
        }
        // Only a second or so of sound, never meant as speech: no history entry, no undo.
        out.extend(ALL_TIMERS.map(Effect::CancelTimer));
        out.extend([Effect::CloseMic, Effect::CloseStt, Effect::WipeAudio]);
        self.phase = Phase::Idle;
        self.show(BarView::Idle, out);
    }

    fn on_stt_failure(&mut self, failure: SttFailure, out: &mut Vec<Effect>) {
        out.extend([Effect::CancelTimer(Timer::SttDeadline), Effect::CloseStt]);
        // What is said to an assistant is heard on this computer or not at all.
        if failure.try_fallback && self.has_fallback && !self.fallback_tried && !self.telling {
            self.fallback_tried = true;
            self.phase = Phase::Transcribing;
            self.send_retained_audio(SttRoute::Fallback, out);
        } else {
            let can_retry = failure.code.recovery() == crate::errors::Recovery::Retry;
            self.fail(failure.code, can_retry, out);
        }
    }

    fn send_retained_audio(&self, route: SttRoute, out: &mut Vec<Effect>) {
        out.extend([Effect::OpenStt(route), Effect::ResendAudio, Effect::FinishStt, Effect::SetTimer(Timer::SttDeadline, STT_DEADLINE_MS)]);
    }

    fn on_action(&mut self, action: BarAction, out: &mut Vec<Effect>) {
        match (action, self.phase) {
            (BarAction::UndoInsert, Phase::Done) => out.push(Effect::UndoInsert { restore_original: false }),
            (BarAction::RestoreOriginal, Phase::Done) => out.push(Effect::UndoInsert { restore_original: true }),
            (BarAction::UndoCancel, Phase::Cancelled) | (BarAction::Retry, Phase::Failed(_)) => {
                out.extend([Effect::CancelTimer(Timer::CancelWindow), Effect::CancelTimer(Timer::RetryWindow)]);
                self.phase = Phase::Transcribing;
                self.fallback_tried = false;
                self.stt_failure = None;
                self.send_retained_audio(SttRoute::Primary, out);
                self.show(BarView::Processing, out);
            }
            (BarAction::StartHandsFree, phase) => {
                let starting = !phase.is_active();
                self.on_start(Trigger::HandsFree, out);
                if starting {
                    out.push(Effect::LatchGesture);
                }
            }
            (BarAction::Tell, Phase::Confirming) => self.tell(out),
            (BarAction::FinishDictation, _) => self.on_stop(out),
            (BarAction::CancelDictation, _) => self.on_cancel(out),
            (BarAction::Copy, _) if !self.phase.is_active() => out.push(Effect::Copy),
            (BarAction::OpenSettings, Phase::Failed(code)) => out.push(Effect::OpenSettings(code)),
            (BarAction::Dismiss, phase) if !phase.is_active() => {
                out.extend(ALL_TIMERS.map(Effect::CancelTimer));
                out.push(Effect::WipeAudio);
                self.phase = Phase::Idle;
                self.show(BarView::Idle, out);
            }
            _ => {}
        }
    }

    fn on_timer(&mut self, timer: Timer, out: &mut Vec<Effect>) {
        match (timer, self.phase) {
            (Timer::Tail, Phase::Stopping) => {
                // Not on release: the tail is still being recorded, and it must not hear this.
                out.extend([Effect::CloseMic, Effect::Cue(Cue::Stop)]);
                if let Some(failure) = self.stt_failure.take() {
                    self.phase = Phase::Transcribing;
                    self.on_stt_failure(failure, out);
                } else {
                    self.phase = Phase::Transcribing;
                    out.extend([Effect::FinishStt, Effect::SetTimer(Timer::SttDeadline, STT_DEADLINE_MS)]);
                }
            }
            (Timer::SttDeadline, Phase::Transcribing) => {
                let failure = SttFailure {
                    code: ErrorCode::SttTimeout,
                    try_fallback: true,
                    detail: "no final transcript before the deadline".into(),
                };
                self.on_stt_failure(failure, out);
            }
            (Timer::MicSilence, Phase::Recording) => out.push(Effect::CheckSilence),
            // The timer starts when the device opens, so this cannot happen; should it, the
            // silence is judged once there is something to judge.
            (Timer::MicSilence, Phase::Arming) => out.push(Effect::SetTimer(Timer::MicSilence, MIC_SILENCE_MS)),
            (Timer::Confirm, Phase::Confirming) => {
                if matches!(self.view, BarView::Telling { asks: true, .. }) {
                    // Nobody said yes.
                    self.on_cancel(out);
                } else {
                    self.tell(out);
                }
            }
            (Timer::MaxLength, _) => self.on_stop(out),
            (Timer::UndoWindow, Phase::Done) => self.return_to_idle(out),
            (Timer::CancelWindow, Phase::Cancelled) | (Timer::RetryWindow, Phase::Failed(_)) => {
                out.push(Effect::WipeAudio);
                self.return_to_idle(out);
            }
            (Timer::Notice, Phase::Copied) | (Timer::Notice, Phase::Failed(_)) => {
                // A failure waiting for a retry stays up until its own window closes.
                if !matches!(self.view, BarView::Failed { can_retry: true, .. }) {
                    self.return_to_idle(out);
                }
            }
            (Timer::Notice, _) => out.push(Effect::Show(self.view)),
            _ => {}
        }
    }

    fn tell(&mut self, out: &mut Vec<Effect>) {
        self.phase = Phase::Inserting;
        out.extend([Effect::CancelTimer(Timer::Confirm), Effect::WipeAudio]);
        self.show(BarView::Processing, out);
        out.push(Effect::Tell);
    }

    fn return_to_idle(&mut self, out: &mut Vec<Effect>) {
        self.phase = Phase::Idle;
        self.show(BarView::Idle, out);
    }

    fn text_ready(&mut self, code: ErrorCode, out: &mut Vec<Effect>) {
        self.phase = Phase::Copied;
        self.show(BarView::TextReady { code }, out);
        out.extend([Effect::Persist(self.phase), Effect::SetTimer(Timer::Notice, TEXT_READY_MS)]);
    }

    fn fail(&mut self, code: ErrorCode, can_retry: bool, out: &mut Vec<Effect>) {
        out.extend(ALL_TIMERS.map(Effect::CancelTimer));
        self.phase = Phase::Failed(code);
        self.show(BarView::Failed { code, can_retry }, out);
        out.push(Effect::Persist(self.phase));
        if can_retry {
            out.push(Effect::SetTimer(Timer::RetryWindow, RETRY_WINDOW_MS));
        } else {
            out.extend([Effect::WipeAudio, Effect::SetTimer(Timer::Notice, TEXT_READY_MS)]);
        }
    }

    fn show(&mut self, view: BarView, out: &mut Vec<Effect>) {
        self.view = view;
        out.push(Effect::Show(view));
    }

    /// A brief message that hands the bar back to the current view afterwards.
    fn notice(&mut self, notice: Notice, out: &mut Vec<Effect>) {
        let shown_for = match notice {
            Notice::Turned(_, Turn::Finished) => TURNED_MS,
            Notice::Turned(_, Turn::Asks | Turn::Failed) => TEXT_READY_MS,
            _ => NOTICE_MS,
        };
        out.extend([Effect::Show(BarView::Notice(notice)), Effect::SetTimer(Timer::Notice, shown_for)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failure(code: ErrorCode, try_fallback: bool) -> SttFailure {
        SttFailure { code, try_fallback, detail: String::new() }
    }

    fn recording() -> Machine {
        let mut machine = Machine::new(true);
        machine.step(Input::Start(Trigger::PushToTalk));
        machine.step(Input::MicOpened);
        assert_eq!(machine.phase(), Phase::Recording);
        machine
    }

    fn transcribing() -> Machine {
        let mut machine = recording();
        machine.step(Input::Stop);
        machine.step(Input::TimerFired(Timer::Tail));
        assert_eq!(machine.phase(), Phase::Transcribing);
        machine
    }

    fn done() -> Machine {
        let mut machine = transcribing();
        machine.step(Input::SttFinal("salom".into()));
        machine.step(Input::Processed { changed: true });
        machine.step(Input::InsertDone(InsertResult::Ok));
        assert_eq!(machine.phase(), Phase::Done);
        machine
    }

    #[test]
    fn a_shortcut_on_the_dictation_key_drops_the_dictation_without_a_trace() {
        let mut machine = recording();
        let effects = machine.step(Input::Discard);
        assert_eq!(machine.phase(), Phase::Idle);
        assert!(effects.contains(&Effect::CloseMic));
        assert!(effects.contains(&Effect::CloseStt));
        assert!(effects.contains(&Effect::WipeAudio));
        assert!(effects.contains(&Effect::Show(BarView::Idle)));
        assert!(!effects.iter().any(|effect| matches!(effect, Effect::Persist(_))), "nothing goes in the history");
        assert!(!effects.iter().any(|effect| matches!(effect, Effect::SetTimer(..))), "no undo on offer");
    }

    #[test]
    fn discard_leaves_a_finished_dictation_alone() {
        let mut machine = transcribing();
        assert!(machine.step(Input::Discard).is_empty());
        assert_eq!(machine.phase(), Phase::Transcribing);
        let mut machine = Machine::new(true);
        assert!(machine.step(Input::Discard).is_empty());
    }

    #[test]
    fn a_whole_dictation_walks_every_phase_in_order() {
        let mut machine = Machine::new(true);
        let effects = machine.step(Input::Start(Trigger::PushToTalk));
        assert_eq!(machine.phase(), Phase::Arming);
        assert!(effects.contains(&Effect::OpenMic));
        assert!(effects.contains(&Effect::OpenStt(SttRoute::Primary)));

        machine.step(Input::MicOpened);
        assert_eq!(machine.phase(), Phase::Recording);

        let effects = machine.step(Input::Stop);
        assert_eq!(machine.phase(), Phase::Stopping);
        assert!(effects.contains(&Effect::SetTimer(Timer::Tail, TAIL_MS)));
        assert!(!effects.contains(&Effect::CloseMic), "the tail still needs the mic");

        let effects = machine.step(Input::TimerFired(Timer::Tail));
        assert_eq!(machine.phase(), Phase::Transcribing);
        let close = effects.iter().position(|e| *e == Effect::CloseMic).unwrap();
        let finish = effects.iter().position(|e| *e == Effect::FinishStt).unwrap();
        assert!(close < finish, "the mic closes the moment recording ends");

        let effects = machine.step(Input::SttFinal("salom".into()));
        assert_eq!(machine.phase(), Phase::Processing);
        assert!(effects.contains(&Effect::Process("salom".into())));

        let effects = machine.step(Input::Processed { changed: false });
        assert_eq!(machine.phase(), Phase::Inserting);
        let wipe = effects.iter().position(|e| *e == Effect::WipeAudio).unwrap();
        let persist = effects.iter().position(|e| *e == Effect::Persist(Phase::Inserting)).unwrap();
        let insert = effects.iter().position(|e| *e == Effect::Insert).unwrap();
        assert!(persist < insert, "the text is written down before anything can go wrong");
        assert!(wipe < insert);

        let effects = machine.step(Input::InsertDone(InsertResult::Ok));
        assert_eq!(machine.phase(), Phase::Done);
        assert!(effects.contains(&Effect::Show(BarView::Inserted { can_restore_original: false })));

        machine.step(Input::TimerFired(Timer::UndoWindow));
        assert_eq!(machine.phase(), Phase::Idle);
    }

    fn telling() -> Machine {
        let mut machine = Machine::new(true);
        machine.step(Input::Start(Trigger::Assistant));
        machine.step(Input::MicOpened);
        machine.step(Input::Stop);
        machine.step(Input::TimerFired(Timer::Tail));
        machine.step(Input::SttFinal("testlarni yurit".into()));
        assert_eq!(machine.phase(), Phase::Processing);
        machine
    }

    fn ready(asks: bool) -> Input {
        Input::ReadyToTell { to: Assistant::Claude, text: ShortText::new("testlarni yurit"), asks }
    }

    #[test]
    fn what_is_said_to_an_assistant_is_shown_first_and_then_goes() {
        let mut machine = telling();
        let effects = machine.step(ready(false));
        assert_eq!(machine.phase(), Phase::Confirming);
        assert!(effects.contains(&Effect::SetTimer(Timer::Confirm, CONFIRM_MS)));
        assert!(!effects.contains(&Effect::Tell), "not before the person has seen it");
        assert!(machine.phase().can_cancel(), "Esc is ours while it is shown");

        let effects = machine.step(Input::TimerFired(Timer::Confirm));
        assert_eq!(machine.phase(), Phase::Inserting);
        assert!(effects.contains(&Effect::Tell));
        assert!(!effects.contains(&Effect::Insert), "nothing is typed where the cursor is");

        let effects = machine.step(Input::Told(Ok(Assistant::Claude)));
        assert_eq!(machine.phase(), Phase::Idle);
        assert!(effects.contains(&Effect::Show(BarView::Notice(Notice::Told(Assistant::Claude)))));
    }

    #[test]
    fn esc_keeps_it_from_the_assistant_and_it_can_be_brought_back() {
        let mut machine = telling();
        machine.step(ready(false));
        let effects = machine.step(Input::Cancel);
        assert_eq!(machine.phase(), Phase::Cancelled);
        assert!(effects.contains(&Effect::CancelTimer(Timer::Confirm)));
        assert!(machine.step(Input::TimerFired(Timer::Confirm)).is_empty(), "a late timer sends nothing");

        machine.step(Input::Action(BarAction::UndoCancel));
        machine.step(Input::SttFinal("testlarni yurit".into()));
        machine.step(ready(false));
        assert_eq!(machine.phase(), Phase::Confirming, "shown again, not sent at once");
    }

    #[test]
    fn a_word_or_so_waits_for_a_yes_and_goes_nowhere_without_one() {
        let mut machine = telling();
        machine.step(ready(true));
        let effects = machine.step(Input::TimerFired(Timer::Confirm));
        assert_eq!(machine.phase(), Phase::Cancelled);
        assert!(!effects.contains(&Effect::Tell));

        let mut machine = telling();
        machine.step(ready(true));
        assert!(machine.step(Input::Action(BarAction::Tell)).contains(&Effect::Tell));
    }

    #[test]
    fn with_no_assistant_open_the_recording_ends_and_the_bar_says_so() {
        let mut machine = Machine::new(true);
        machine.step(Input::Start(Trigger::Assistant));
        machine.step(Input::MicOpened);
        let effects = machine.step(Input::NoAssistant);
        assert_eq!(machine.phase(), Phase::Idle);
        assert!(effects.contains(&Effect::CloseMic));
        assert!(effects.contains(&Effect::WipeAudio));
        assert!(effects.contains(&Effect::Show(BarView::Notice(Notice::NoAssistant))));
        assert!(machine.step(Input::Stop).is_empty(), "letting the key go changes nothing");

        let mut dictating = recording();
        assert!(dictating.step(Input::NoAssistant).is_empty(), "a dictation needs none");
    }

    #[test]
    fn an_assistant_that_cannot_take_it_leaves_the_words_to_be_copied() {
        let mut machine = telling();
        machine.step(ready(false));
        machine.step(Input::TimerFired(Timer::Confirm));
        let effects = machine.step(Input::Told(Err(ErrorCode::AssistantAsks)));
        assert_eq!(machine.phase(), Phase::Copied);
        assert!(effects.contains(&Effect::Show(BarView::TextReady { code: ErrorCode::AssistantAsks })));
        assert_eq!(machine.step(Input::Action(BarAction::Copy)), [Effect::Copy]);
    }

    #[test]
    fn what_is_said_to_an_assistant_never_goes_to_the_cloud() {
        let mut machine = Machine::new(true);
        machine.step(Input::Start(Trigger::Assistant));
        machine.step(Input::MicOpened);
        machine.step(Input::Stop);
        machine.step(Input::TimerFired(Timer::Tail));
        let effects = machine.step(Input::SttFailed(failure(ErrorCode::SttFailed, true)));
        assert!(!effects.contains(&Effect::OpenStt(SttRoute::Fallback)));
        assert_eq!(machine.phase(), Phase::Failed(ErrorCode::SttFailed));
    }

    #[test]
    fn only_one_session_at_a_time() {
        let mut machine = transcribing();
        let effects = machine.step(Input::Start(Trigger::PushToTalk));
        assert_eq!(machine.phase(), Phase::Transcribing);
        assert!(effects.contains(&Effect::Show(BarView::Notice(Notice::Busy))));
        assert!(!effects.contains(&Effect::OpenMic));
        assert!(effects.contains(&Effect::ResetGesture));
    }

    #[test]
    fn the_notice_hands_the_bar_back() {
        let mut machine = transcribing();
        machine.step(Input::Start(Trigger::PushToTalk));
        let effects = machine.step(Input::TimerFired(Timer::Notice));
        assert_eq!(effects, [Effect::Show(BarView::Processing)]);
    }

    #[test]
    fn releasing_the_refused_press_does_not_disturb_the_running_session() {
        let mut machine = transcribing();
        machine.step(Input::Start(Trigger::PushToTalk));
        assert!(machine.step(Input::Stop).is_empty());
        assert_eq!(machine.phase(), Phase::Transcribing);
    }

    #[test]
    fn a_new_press_ends_what_the_previous_dictation_left_on_offer() {
        let mut machine = done();
        let effects = machine.step(Input::Start(Trigger::PushToTalk));
        assert_eq!(machine.phase(), Phase::Arming);
        assert!(effects.contains(&Effect::CancelTimer(Timer::UndoWindow)));
        assert!(effects.contains(&Effect::WipeAudio));
    }

    #[test]
    fn audio_arriving_before_the_mic_reports_open_is_not_treated_as_failure() {
        let mut machine = Machine::new(true);
        machine.step(Input::Start(Trigger::PushToTalk));
        machine.step(Input::Stop);
        assert_eq!(machine.phase(), Phase::Stopping);
        machine.step(Input::MicOpened);
        assert_eq!(machine.phase(), Phase::Stopping);
    }

    #[test]
    fn a_mic_that_cannot_open_fails_with_its_own_reason() {
        let mut machine = Machine::new(true);
        machine.step(Input::Start(Trigger::PushToTalk));
        let effects = machine.step(Input::MicFailed(ErrorCode::MicDeniedDesktop));
        assert_eq!(machine.phase(), Phase::Failed(ErrorCode::MicDeniedDesktop));
        assert!(effects.contains(&Effect::CloseStt));
        assert!(effects.contains(&Effect::Show(BarView::Failed { code: ErrorCode::MicDeniedDesktop, can_retry: false })));
        let effects = machine.step(Input::Action(BarAction::OpenSettings));
        assert_eq!(effects, [Effect::OpenSettings(ErrorCode::MicDeniedDesktop)]);
    }

    #[test]
    fn a_mic_unplugged_mid_sentence_keeps_what_was_said() {
        let mut machine = recording();
        machine.step(Input::MicFailed(ErrorCode::MicNotFound));
        assert_eq!(machine.phase(), Phase::Stopping);
    }

    #[test]
    fn a_dropped_connection_during_recording_waits_and_then_uses_the_fallback() {
        let mut machine = recording();
        machine.step(Input::SttFailed(failure(ErrorCode::SttFailed, true)));
        assert_eq!(machine.phase(), Phase::Recording, "keeps listening");
        machine.step(Input::Stop);
        let effects = machine.step(Input::TimerFired(Timer::Tail));
        assert_eq!(machine.phase(), Phase::Transcribing);
        assert!(effects.contains(&Effect::OpenStt(SttRoute::Fallback)));
        assert!(effects.contains(&Effect::ResendAudio));
        assert!(effects.contains(&Effect::FinishStt));
    }

    #[test]
    fn the_fallback_is_tried_only_once() {
        let mut machine = transcribing();
        let effects = machine.step(Input::SttFailed(failure(ErrorCode::SttFailed, true)));
        assert!(effects.contains(&Effect::OpenStt(SttRoute::Fallback)));
        machine.step(Input::SttFailed(failure(ErrorCode::SttFailed, true)));
        assert_eq!(machine.phase(), Phase::Failed(ErrorCode::SttFailed));
    }

    #[test]
    fn no_fallback_when_it_could_not_help() {
        let mut machine = transcribing();
        let effects = machine.step(Input::SttFailed(failure(ErrorCode::NetOffline, false)));
        assert_eq!(machine.phase(), Phase::Failed(ErrorCode::NetOffline));
        assert!(effects.contains(&Effect::SetTimer(Timer::RetryWindow, RETRY_WINDOW_MS)));
        assert!(!effects.contains(&Effect::WipeAudio), "the audio waits for a retry");
    }

    #[test]
    fn without_a_fallback_configured_it_fails_directly() {
        let mut machine = Machine::new(false);
        machine.step(Input::Start(Trigger::PushToTalk));
        machine.step(Input::MicOpened);
        machine.step(Input::Stop);
        machine.step(Input::TimerFired(Timer::Tail));
        machine.step(Input::SttFailed(failure(ErrorCode::SttFailed, true)));
        assert_eq!(machine.phase(), Phase::Failed(ErrorCode::SttFailed));
    }

    #[test]
    fn the_deadline_counts_as_a_failure_that_may_try_the_fallback() {
        let mut machine = transcribing();
        let effects = machine.step(Input::TimerFired(Timer::SttDeadline));
        assert!(effects.contains(&Effect::OpenStt(SttRoute::Fallback)));
        machine.step(Input::TimerFired(Timer::SttDeadline));
        assert_eq!(machine.phase(), Phase::Failed(ErrorCode::SttTimeout));
    }

    #[test]
    fn retry_resends_the_audio_in_memory() {
        let mut machine = transcribing();
        machine.step(Input::SttFailed(failure(ErrorCode::NetOffline, false)));
        let effects = machine.step(Input::Action(BarAction::Retry));
        assert_eq!(machine.phase(), Phase::Transcribing);
        assert!(effects.contains(&Effect::OpenStt(SttRoute::Primary)));
        assert!(effects.contains(&Effect::ResendAudio));
        assert!(effects.contains(&Effect::CancelTimer(Timer::RetryWindow)));
    }

    #[test]
    fn failed_audio_is_wiped_when_the_retry_window_closes() {
        let mut machine = transcribing();
        machine.step(Input::SttFailed(failure(ErrorCode::NetOffline, false)));
        let effects = machine.step(Input::TimerFired(Timer::RetryWindow));
        assert!(effects.contains(&Effect::WipeAudio));
        assert_eq!(machine.phase(), Phase::Idle);
    }

    #[test]
    fn a_failure_waiting_for_retry_is_not_cleared_by_a_notice_timer() {
        let mut machine = transcribing();
        machine.step(Input::SttFailed(failure(ErrorCode::NetOffline, false)));
        machine.step(Input::TimerFired(Timer::Notice));
        assert_eq!(machine.phase(), Phase::Failed(ErrorCode::NetOffline));
    }

    #[test]
    fn empty_transcript_is_a_soft_failure_with_no_retry() {
        let mut machine = transcribing();
        let effects = machine.step(Input::SttFinal("   ".into()));
        assert_eq!(machine.phase(), Phase::Failed(ErrorCode::SttEmpty));
        assert!(effects.contains(&Effect::WipeAudio));
        machine.step(Input::TimerFired(Timer::Notice));
        assert_eq!(machine.phase(), Phase::Idle);
    }

    #[test]
    fn too_short_recordings_end_quietly() {
        let mut machine = transcribing();
        let effects = machine.step(Input::NoAudio);
        assert_eq!(machine.phase(), Phase::Idle);
        assert!(effects.contains(&Effect::WipeAudio));
        assert!(effects.contains(&Effect::Show(BarView::Notice(Notice::TooShort))));
    }

    #[test]
    fn cancel_closes_everything_and_keeps_audio_for_the_undo_window() {
        for mut machine in [recording(), transcribing()] {
            let effects = machine.step(Input::Cancel);
            assert_eq!(machine.phase(), Phase::Cancelled);
            assert!(effects.contains(&Effect::CloseMic));
            assert!(effects.contains(&Effect::CloseStt));
            assert!(!effects.contains(&Effect::WipeAudio));
            assert!(effects.contains(&Effect::SetTimer(Timer::CancelWindow, CANCEL_WINDOW_MS)));
            let effects = machine.step(Input::TimerFired(Timer::CancelWindow));
            assert!(effects.contains(&Effect::WipeAudio));
            assert_eq!(machine.phase(), Phase::Idle);
        }
    }

    #[test]
    fn undoing_a_cancel_transcribes_the_kept_audio() {
        let mut machine = recording();
        machine.step(Input::Cancel);
        let effects = machine.step(Input::Action(BarAction::UndoCancel));
        assert_eq!(machine.phase(), Phase::Transcribing);
        assert!(effects.contains(&Effect::ResendAudio));
        assert!(effects.contains(&Effect::CancelTimer(Timer::CancelWindow)));
    }

    #[test]
    fn cancel_is_not_possible_once_inserting_or_when_idle() {
        let mut machine = Machine::new(true);
        assert!(machine.step(Input::Cancel).is_empty());
        let mut machine = transcribing();
        machine.step(Input::SttFinal("salom".into()));
        machine.step(Input::Processed { changed: false });
        assert_eq!(machine.phase(), Phase::Inserting);
        assert!(machine.step(Input::Cancel).is_empty());
    }

    #[test]
    fn a_refused_insert_keeps_the_text_and_offers_a_copy() {
        let mut machine = transcribing();
        machine.step(Input::SttFinal("salom".into()));
        machine.step(Input::Processed { changed: false });
        let effects = machine.step(Input::InsertDone(InsertResult::NotInserted(ErrorCode::TargetPassword)));
        assert_eq!(machine.phase(), Phase::Copied);
        assert!(effects.contains(&Effect::Show(BarView::TextReady { code: ErrorCode::TargetPassword })));
        assert!(effects.contains(&Effect::Persist(Phase::Copied)));

        assert_eq!(machine.step(Input::Action(BarAction::Copy)), [Effect::Copy]);
        machine.step(Input::CopyDone(Ok(())));
        assert_eq!(machine.phase(), Phase::Idle);
    }

    #[test]
    fn a_click_on_the_bar_starts_hands_free_and_the_key_can_stop_it() {
        let mut machine = Machine::new(true);
        let effects = machine.step(Input::Action(BarAction::StartHandsFree));
        assert_eq!(machine.phase(), Phase::Arming);
        assert!(effects.contains(&Effect::OpenMic));
        assert!(effects.contains(&Effect::LatchGesture), "or the next press would be a tap, not the end");
        assert!(effects.contains(&Effect::Show(BarView::Listening { hands_free: true, warning: None })));
    }

    #[test]
    fn a_click_on_the_bar_during_a_dictation_starts_nothing() {
        let mut machine = recording();
        let effects = machine.step(Input::Action(BarAction::StartHandsFree));
        assert_eq!(machine.phase(), Phase::Recording);
        assert!(!effects.contains(&Effect::LatchGesture));
    }

    #[test]
    fn the_check_mark_finishes_and_the_cross_cancels() {
        let mut machine = recording();
        let effects = machine.step(Input::Action(BarAction::FinishDictation));
        assert_eq!(machine.phase(), Phase::Stopping);
        assert!(effects.contains(&Effect::ResetGesture));

        let mut machine = recording();
        let effects = machine.step(Input::Action(BarAction::CancelDictation));
        assert_eq!(machine.phase(), Phase::Cancelled);
        assert!(effects.contains(&Effect::CloseMic));
    }

    #[test]
    fn undo_is_on_offer_after_inserting() {
        let mut machine = done();
        assert_eq!(machine.step(Input::Action(BarAction::UndoInsert)), [Effect::UndoInsert { restore_original: false }]);
        let effects = machine.step(Input::UndoDone { ok: true });
        assert_eq!(machine.phase(), Phase::Idle);
        assert!(effects.contains(&Effect::Show(BarView::Idle)));
    }

    #[test]
    fn a_refused_undo_says_so() {
        let mut machine = done();
        machine.step(Input::Action(BarAction::UndoInsert));
        let effects = machine.step(Input::UndoDone { ok: false });
        assert!(effects.contains(&Effect::Show(BarView::Notice(Notice::UndoRefused))));
    }

    #[test]
    fn the_silence_wait_starts_when_the_mic_opens_not_at_the_press() {
        let mut machine = Machine::new(true);
        let effects = machine.step(Input::Start(Trigger::PushToTalk));
        assert!(
            !effects.contains(&Effect::SetTimer(Timer::MicSilence, MIC_SILENCE_MS)),
            "a slow device must not be judged on its first moments"
        );
        let effects = machine.step(Input::MicOpened);
        assert_eq!(effects, [Effect::SetTimer(Timer::MicSilence, MIC_SILENCE_MS)]);
        assert!(machine.step(Input::MicOpened).is_empty(), "opened once");
    }

    #[test]
    fn a_mic_that_opens_after_the_release_is_not_judged() {
        let mut machine = Machine::new(true);
        machine.step(Input::Start(Trigger::PushToTalk));
        machine.step(Input::Stop);
        assert!(machine.step(Input::MicOpened).is_empty());
        assert!(machine.step(Input::TimerFired(Timer::MicSilence)).is_empty());
    }

    #[test]
    fn the_silent_mic_warning_comes_and_goes_while_recording() {
        let mut machine = recording();
        assert_eq!(machine.step(Input::TimerFired(Timer::MicSilence)), [Effect::CheckSilence]);
        let effects = machine.step(Input::MicSilent);
        assert_eq!(effects, [Effect::Show(BarView::Listening { hands_free: false, warning: Some(ErrorCode::MicSilent) })]);
        let effects = machine.step(Input::MicRecovered);
        assert_eq!(effects, [Effect::Show(BarView::Listening { hands_free: false, warning: None })]);
    }

    #[test]
    fn the_time_limit_stops_a_forgotten_hands_free_session() {
        let mut machine = Machine::new(true);
        let effects = machine.step(Input::Start(Trigger::HandsFree));
        assert!(effects.contains(&Effect::Show(BarView::Listening { hands_free: true, warning: None })));
        machine.step(Input::MicOpened);
        let effects = machine.step(Input::TimerFired(Timer::MaxLength));
        assert_eq!(machine.phase(), Phase::Stopping);
        assert!(effects.contains(&Effect::ResetGesture));
    }

    #[test]
    fn stale_events_change_nothing() {
        let mut machine = Machine::new(true);
        for input in [
            Input::Stop,
            Input::MicOpened,
            Input::SttFinal("salom".into()),
            Input::Processed { changed: true },
            Input::InsertDone(InsertResult::Ok),
            Input::TimerFired(Timer::Tail),
            Input::TimerFired(Timer::SttDeadline),
            Input::Action(BarAction::Retry),
            Input::Action(BarAction::UndoInsert),
        ] {
            machine.step(input);
            assert_eq!(machine.phase(), Phase::Idle);
        }
    }

    #[test]
    fn asking_for_the_last_text_mid_dictation_is_refused_softly() {
        let mut machine = recording();
        let effects = machine.step(Input::InsertLast);
        assert!(effects.contains(&Effect::Show(BarView::Notice(Notice::Busy))));
        assert_eq!(machine.phase(), Phase::Recording);
        let mut machine = Machine::new(true);
        assert_eq!(machine.step(Input::InsertLast), [Effect::InsertLast]);
        assert_eq!(machine.step(Input::CopyLast), [Effect::Copy]);
    }
}
