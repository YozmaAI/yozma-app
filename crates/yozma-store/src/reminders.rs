//! Shows a note's reminder when it is due, on the device. Each one shows once here; a repeating one
//! then moves on to its next time. Reminders missed while the app was closed show once at the next
//! start, several of them as one.

use crate::{NoteRow, Store, StoreError, now_ms};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Later than this and a reminder was missed rather than shown on time.
const LATE_MS: i64 = 2 * 60_000;
/// From this many missed at once they come as one.
const MISSED_TOGETHER: usize = 3;
/// The longest wait between two looks, so a sleeping computer catches up soon after it wakes.
const LONGEST_WAIT_MS: i64 = 60_000;

/// What to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reminder {
    /// A note's own reminder. `late` when it was missed, as while the app was closed.
    One { note: NoteRow, late: bool },
    /// Several missed at once: how many, and the latest of them.
    Missed { count: usize, latest: NoteRow },
}

impl Reminder {
    /// The note a click on it should open.
    pub fn note_id(&self) -> i64 {
        match self {
            Reminder::One { note, .. } => note.id,
            Reminder::Missed { latest, .. } => latest.id,
        }
    }
}

/// The note's first line, short enough for a notification.
pub fn reminder_line(body: &str) -> String {
    let line = body.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    let mut short: String = line.chars().take(120).collect();
    if line.chars().count() > 120 {
        short.push('…');
    }
    short
}

/// What is due by `now`, marked as shown. `starting` is the first look after the app started.
pub fn due_now(store: &Store, now: i64, starting: bool) -> Result<Vec<Reminder>, StoreError> {
    let mut due = store.due_reminders(now)?;
    due.sort_by_key(|note| note.meta.remind_at);
    for note in &due {
        if let Some(at) = note.meta.remind_at {
            store.mark_reminded(note.id, at, now)?;
        }
    }
    let late = |note: &NoteRow| note.meta.remind_at.is_some_and(|at| now - at > LATE_MS);
    let missed = due.iter().filter(|note| late(note)).count();
    if starting && missed >= MISSED_TOGETHER {
        let (late_ones, on_time): (Vec<NoteRow>, Vec<NoteRow>) = due.into_iter().partition(late);
        let mut shown: Vec<Reminder> = on_time.into_iter().map(|note| Reminder::One { note, late: false }).collect();
        if let Some(latest) = late_ones.last().cloned() {
            shown.insert(0, Reminder::Missed { count: late_ones.len(), latest });
        }
        return Ok(shown);
    }
    Ok(due
        .into_iter()
        .map(|note| {
            let late = late(&note);
            Reminder::One { note, late }
        })
        .collect())
}

#[derive(Default)]
struct Wake {
    nudged: Mutex<bool>,
    signal: Condvar,
}

/// Looks for due reminders on its own thread for as long as the app runs.
#[derive(Clone)]
pub struct Reminders {
    wake: Arc<Wake>,
}

impl Reminders {
    /// `show` is called on the reminders' thread with each one to show.
    pub fn start(store: Store, show: impl Fn(Reminder) + Send + 'static) -> Self {
        let wake = Arc::new(Wake::default());
        let looking = wake.clone();
        let spawned = std::thread::Builder::new().name("reminders".into()).spawn(move || {
            let mut starting = true;
            loop {
                let now = now_ms() as i64;
                match due_now(&store, now, starting) {
                    Ok(due) => due.into_iter().for_each(&show),
                    Err(error) => log::warn!("could not read the reminders: {error}"),
                }
                starting = false;
                let next = store.next_reminder_at().ok().flatten();
                let wait = next.map_or(LONGEST_WAIT_MS, |at| (at - now_ms() as i64).clamp(0, LONGEST_WAIT_MS));
                let nudged = looking.nudged.lock().unwrap();
                let (mut nudged, _) =
                    looking.signal.wait_timeout_while(nudged, Duration::from_millis(wait as u64), |nudged| !*nudged).unwrap();
                *nudged = false;
            }
        });
        if let Err(error) = spawned {
            log::error!("reminders will not show: {error}");
        }
        Self { wake }
    }

    /// A reminder was set or changed: look again now rather than at the next minute.
    pub fn nudge(&self) {
        *self.wake.nudged.lock().unwrap() = true;
        self.wake.signal.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextKey;
    use yozma_core::library::NoteMeta;

    fn store(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("yozma-reminders-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Store::open(&dir.join("yozma.db"), Some(TextKey::from_bytes(*b"reminder-tests-only-not-a-secret"))).unwrap()
    }

    fn note(store: &Store, body: &str, at: i64) -> i64 {
        let id = store.save_note(None, body).unwrap();
        store.set_note_meta(id, NoteMeta { remind_at: Some(at), ..NoteMeta::default() }).unwrap();
        id
    }

    #[test]
    fn a_line_short_enough_to_show() {
        assert_eq!(reminder_line("\n  Dorixona  \nikkinchi"), "Dorixona");
        assert_eq!(reminder_line(&"a".repeat(130)).chars().count(), 121);
        assert_eq!(reminder_line(""), "");
    }

    #[test]
    fn each_shows_once_and_many_missed_come_as_one_at_start() {
        let store = store("together");
        let now = 100 * 60_000;
        for minute in [10, 20, 30] {
            note(&store, &format!("eski {minute}"), minute * 60_000);
        }
        let on_time = note(&store, "hozir", now - 30_000);
        let later = note(&store, "keyin", now + 60_000);
        let shown = due_now(&store, now, true).unwrap();
        assert_eq!(shown.len(), 2);
        assert!(matches!(&shown[0], Reminder::Missed { count: 3, latest } if latest.body == "eski 30"));
        assert!(matches!(&shown[1], Reminder::One { note, late: false } if note.id == on_time));
        assert!(due_now(&store, now, false).unwrap().is_empty(), "shown once");

        let shown = due_now(&store, now + 10 * 60_000, false).unwrap();
        assert!(matches!(&shown[..], [Reminder::One { note, late: true }] if note.id == later));
    }

    #[test]
    fn a_few_missed_show_each() {
        let store = store("few");
        note(&store, "bir", 60_000);
        note(&store, "ikki", 120_000);
        let shown = due_now(&store, 60 * 60_000, true).unwrap();
        assert_eq!(shown.len(), 2);
        assert!(shown.iter().all(|reminder| matches!(reminder, Reminder::One { late: true, .. })));
    }

    #[test]
    fn the_thread_shows_what_is_due() {
        let store = store("thread");
        let id = note(&store, "hozir", 1_000);
        let (sender, receiver) = std::sync::mpsc::channel();
        let reminders = Reminders::start(store.clone(), move |reminder| {
            let _ = sender.send(reminder.note_id());
        });
        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)).unwrap(), id);
        let next = note(&store, "yana", 1_000);
        reminders.nudge();
        assert_eq!(receiver.recv_timeout(Duration::from_secs(5)).unwrap(), next);
    }
}
