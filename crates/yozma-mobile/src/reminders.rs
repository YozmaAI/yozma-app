//! A note's reminder on the phone. The app keeps one alarm for the earliest reminder; when it
//! rings, or the app opens, it asks what is due, shows each and sets the alarm again. The rules
//! are the desktop's: each shows once here, missed ones once, several missed as one, and a
//! repeating one moves on to its next time.

use crate::library::{failure, input, now_ms};
use crate::{MobileError, Yozma};
use yozma_core::library::NoteMeta;
use yozma_store::reminders::{Reminder, due_now, reminder_line};
use yozma_text::{LocalTime, Repeat, find_spoken_time};

/// A moment on the phone's own clock; months from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct LocalClock {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

/// A time said in a note, to offer as its reminder.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SpokenReminder {
    pub at: LocalClock,
    /// "daily" or "weekly".
    pub repeat: Option<String>,
}

/// One notification to show.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReminderItem {
    /// The note a tap opens.
    pub note_id: i64,
    /// The note's first line.
    pub line: String,
    /// Missed rather than shown on time.
    pub late: bool,
    /// More than one missed, shown together: how many. 0 otherwise.
    pub missed: u32,
}

impl From<Reminder> for ReminderItem {
    fn from(reminder: Reminder) -> Self {
        match reminder {
            Reminder::One { note, late } => Self { note_id: note.id, line: reminder_line(&note.body), late, missed: 0 },
            Reminder::Missed { count, latest } => {
                Self { note_id: latest.id, line: reminder_line(&latest.body), late: true, missed: count as u32 }
            }
        }
    }
}

#[uniffi::export]
impl Yozma {
    /// A note's reminder, done tick and pin, all at once. `repeat` is "daily", "weekly" or None.
    pub fn set_note_meta(
        &self,
        id: i64,
        remind_at_ms: Option<i64>,
        repeat: Option<String>,
        done: bool,
        pinned: bool,
    ) -> Result<(), MobileError> {
        let repeat = match repeat.as_deref() {
            None => None,
            Some(value) => Some(Repeat::parse(value).ok_or(MobileError::Invalid)?),
        };
        self.store.set_note_meta(id, NoteMeta { remind_at: remind_at_ms, repeat, done, pinned }).map_err(input)
    }

    /// A time said in the note's words, read against `now` on the phone's clock.
    pub fn spoken_reminder(&self, text: String, now: LocalClock) -> Option<SpokenReminder> {
        if text.chars().count() > 20_000 {
            return None;
        }
        let found = find_spoken_time(&text, LocalTime::new(now.year, now.month, now.day, now.hour, now.minute))?;
        let at = found.at;
        Some(SpokenReminder {
            at: LocalClock { year: at.year, month: at.month, day: at.day, hour: at.hour, minute: at.minute },
            repeat: found.repeat.map(|repeat| repeat.as_str().to_string()),
        })
    }

    /// What is due now, each marked as shown. `opening` when the app has just opened, so that
    /// several missed ones come as one.
    pub fn due_reminders(&self, opening: bool) -> Result<Vec<ReminderItem>, MobileError> {
        Ok(due_now(&self.store, now_ms(), opening).map_err(failure)?.into_iter().map(ReminderItem::from).collect())
    }

    /// The earliest reminder still to show, for the alarm. None when there is none.
    pub fn next_reminder_at(&self) -> Result<Option<i64>, MobileError> {
        self.store.next_reminder_at().map_err(failure)
    }
}
