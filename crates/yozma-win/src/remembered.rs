//! What the system's keychain answered, kept for this run.
//!
//! A keychain may ask the person before it hands a secret out, and Yozma asks for its sign-in before
//! every dictation. So each secret is asked for once. A refusal is remembered as one: it must never
//! look like a secret that is not there, or a new one would be written over it.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Secret(String),
    Absent,
    /// It is there, and the person or the system would not hand it out.
    Refused,
}

impl Found {
    pub fn secret(self) -> Option<String> {
        match self {
            Self::Secret(secret) => Some(secret),
            Self::Absent | Self::Refused => None,
        }
    }
}

#[derive(Default)]
pub struct Remembered(Mutex<BTreeMap<String, Found>>);

impl Remembered {
    pub const fn new() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }

    pub fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Found>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Held while the person is asked: every other thread waits for the same answer instead of
    /// bringing up a question of its own.
    pub fn look(&self, name: &str, ask: impl FnOnce() -> Found) -> Found {
        self.lock().entry(name.to_string()).or_insert_with(ask).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn the_person_is_asked_once_however_many_want_to_know() {
        let remembered = Remembered::new();
        let asked = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let found = remembered.look("a", || {
                        asked.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(30));
                        Found::Secret("kalit".into())
                    });
                    assert_eq!(found.secret().as_deref(), Some("kalit"));
                });
            }
        });
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_refusal_is_not_taken_for_nothing_there_and_is_not_asked_again() {
        let remembered = Remembered::new();
        assert_eq!(remembered.look("a", || Found::Refused), Found::Refused);
        assert_eq!(remembered.look("a", || Found::Absent), Found::Refused);
        assert_eq!(remembered.look("b", || Found::Absent), Found::Absent, "each has an answer of its own");
    }
}
