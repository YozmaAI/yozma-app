//! Parts of Yozma the backend can switch off for an account without a new version: one that turned out
//! broken, or one that goes to a few people first. What is not named is on, so an older backend, or none
//! at all, takes nothing away. What was said last is kept for a start without a network.

use std::collections::BTreeMap;
use std::sync::RwLock;
use yozma_store::Store;

/// New versions are installed.
pub const UPDATE: &str = "update";
/// The dictionary learns from what the person puts right.
pub const LEARNING: &str = "learning";
/// Kotib notices by itself that a call began.
pub const KOTIB_CALLS: &str = "kotib_calls";
/// The page to write to us on.
pub const SUPPORT: &str = "support";

const KEPT: &str = "flags";

#[derive(Default)]
pub struct Flags(RwLock<BTreeMap<String, bool>>);

impl Flags {
    pub(crate) fn kept(store: &Store) -> Self {
        let kept = store.hub_setting(KEPT).ok().flatten().and_then(|text| serde_json::from_str(&text).ok());
        Self(RwLock::new(kept.unwrap_or_default()))
    }

    pub fn allows(&self, name: &str) -> bool {
        self.0.read().unwrap().get(name) != Some(&false)
    }

    pub(crate) fn set(&self, store: &Store, flags: &BTreeMap<String, bool>) {
        if *self.0.read().unwrap() == *flags {
            return;
        }
        if let Err(error) = store.set_setting(KEPT, &serde_json::json!(flags).to_string()) {
            log::warn!("could not keep what is switched off: {error}");
        }
        *self.0.write().unwrap() = flags.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_no_switches_something_off() {
        let flags = Flags(RwLock::new(BTreeMap::from([(LEARNING.to_string(), false), (UPDATE.to_string(), true)])));
        assert!(!flags.allows(LEARNING));
        assert!(flags.allows(UPDATE));
        assert!(flags.allows("something_newer"));
        assert!(Flags::default().allows(LEARNING));
    }
}
