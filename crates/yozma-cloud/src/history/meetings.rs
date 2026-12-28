//! Kotib's meetings on every computer of a Pro account, sealed with the history's key. A meeting is
//! packed small before it is sealed: the backend sees how big it is and when it changed, nothing else.

use super::api::WireItem;
use super::crypto::SyncKey;
use super::{HistoryReport, HistorySyncError, KEY_VERSION, MAX_PUSHES, PUSH_BYTES, sync_key};
use crate::client::{Cloud, ErrorKind};
use flate2::Compression;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use serde::{Deserialize, Serialize};
use std::io::Read as _;
use yozma_core::history_sync::HistoryStore;
use yozma_core::meeting_sync::{MeetingCopy, MeetingStore, SyncedMeeting};

/// The backend takes at most this many in one push.
const PUSH_MEETINGS: usize = 50;
/// The backend's limit for one, in base64. Three hours of talk are about a tenth of it.
const LARGEST: usize = 1024 * 1024 / 3 * 4;
/// More than any meeting comes to when unpacked.
const UNPACKED: u64 = 64 * 1024 * 1024;
/// What is inside. A later version of Yozma that says something else here is left alone.
const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Wire {
    v: u32,
    meeting: MeetingCopy,
}

fn seal(key: &SyncKey, account: &str, id: &str, meeting: &MeetingCopy) -> Option<String> {
    let plain = serde_json::to_vec(&Wire { v: FORMAT, meeting: meeting.clone() }).ok()?;
    let mut packed = Vec::new();
    DeflateEncoder::new(plain.as_slice(), Compression::default()).read_to_end(&mut packed).ok()?;
    Some(key.seal_meeting(account, id, KEY_VERSION, &packed))
}

fn open(key: &SyncKey, account: &str, item: &WireItem) -> Option<SyncedMeeting> {
    let meeting = match &item.blob {
        None => None,
        Some(blob) => {
            let packed = key.open_meeting(account, &item.id, item.key_version, blob).ok()?;
            let mut plain = Vec::new();
            DeflateDecoder::new(packed.as_slice()).take(UNPACKED).read_to_end(&mut plain).ok()?;
            let wire: Wire = serde_json::from_slice(&plain).ok()?;
            if wire.v != FORMAT {
                return None;
            }
            Some(wire.meeting)
        }
    };
    Some(SyncedMeeting { id: item.id.clone(), updated_at: item.updated_at, meeting })
}

/// One round, as `sync_history` does it. Does nothing where the person has not turned it on.
pub async fn sync_meetings(cloud: &Cloud, keys: &dyn HistoryStore, store: &dyn MeetingStore) -> Result<HistoryReport, HistorySyncError> {
    let account = cloud.identity().await?.account;
    let mut report = HistoryReport::default();
    if store.meetings_synced(&account) != Some(true) {
        return Ok(report);
    }
    let key = sync_key(keys, &account).ok_or(HistorySyncError::NoKey)?;
    loop {
        let page = cloud.pull_meetings(store.meeting_cursor(&account)).await?;
        if page.account != account {
            // Another account signed in meanwhile: the next round is theirs.
            return Ok(report);
        }
        let opened: Vec<SyncedMeeting> = page.items.iter().filter_map(|item| open(&key, &account, item)).collect();
        report.unreadable += page.items.len() - opened.len();
        report.pulled += store.apply_meetings(&account, &opened).map_err(HistorySyncError::Store)?;
        store.set_meeting_cursor(&account, page.cursor);
        if !page.more {
            break;
        }
    }

    for _ in 0..MAX_PUSHES {
        let pending = store.pending_meetings(&account, PUSH_MEETINGS);
        if pending.is_empty() {
            break;
        }
        let (count, wire) = batch(&key, &account, &pending, LARGEST, PUSH_BYTES);
        if !wire.is_empty() {
            match cloud.push_meetings(&wire).await {
                Ok(_) => {}
                Err(error) if error.kind == ErrorKind::QuotaExceeded => return Err(HistorySyncError::Full),
                Err(error) => return Err(error.into()),
            }
        }
        store.mark_meetings_sent(&pending[..count]);
        report.pushed += wire.len();
    }
    Ok(report)
}

/// As many of `pending` as fit in one push, sealed, and how many of them that settles: one that is
/// bigger than `largest`, the backend's limit, is passed over and stays only here.
fn batch(key: &SyncKey, account: &str, pending: &[SyncedMeeting], largest: usize, push: usize) -> (usize, Vec<WireItem>) {
    let mut wire = Vec::new();
    let mut bytes = 0;
    for (index, item) in pending.iter().enumerate() {
        let blob = match &item.meeting {
            None => None,
            Some(meeting) => match seal(key, account, &item.id, meeting) {
                Some(blob) if blob.len() <= largest => Some(blob),
                _ => {
                    log::warn!("a meeting is too big to sync");
                    continue;
                }
            },
        };
        let size = blob.as_ref().map_or(0, String::len) + 120;
        if !wire.is_empty() && bytes + size > push {
            return (index, wire);
        }
        bytes += size;
        wire.push(WireItem { id: item.id.clone(), updated_at: item.updated_at, key_version: KEY_VERSION, blob });
    }
    (pending.len(), wire)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yozma_core::meeting_sync::{CopiedTurn, Part};

    fn long_meeting(turns: u64) -> MeetingCopy {
        let words = ["uçraşuv", "şartnoma", "ertaga", "yuboramiz", "narx", "kelişamiz", "savol", "hisobot", "jadval", "muddat"];
        let said = |index: u64| (0..14).map(|n| words[((index * 7 + n * n * 3 + index / 5) % 10) as usize]).collect::<Vec<_>>().join(" ");
        let turn = |index| CopiedTurn {
            you: index % 2 == 0,
            start_ms: index * 5_000,
            text: format!("{} {index}", said(index)),
            person: Some(1),
            heard: None,
        };
        MeetingCopy { started_at: 1, ended_at: 2, turns: Part { at: 3, value: (0..turns).map(turn).collect() }, ..MeetingCopy::default() }
    }

    #[test]
    fn a_meeting_opens_as_itself_and_is_nothing_else() {
        let key = SyncKey::generate();
        let id = "00000000-0000-4000-8000-000000000001";
        let meeting = long_meeting(40);
        let item = WireItem { id: id.into(), updated_at: 5, key_version: KEY_VERSION, blob: seal(&key, "acct", id, &meeting) };
        assert_eq!(open(&key, "acct", &item).unwrap().meeting.as_ref(), Some(&meeting));
        assert!(open(&key, "another", &item).is_none());
        assert!(open(&SyncKey::generate(), "acct", &item).is_none());
        assert!(open(&key, "acct", &WireItem { id: "00000000-0000-4000-8000-000000000002".into(), ..item.clone() }).is_none());
        assert!(key.open_item("acct", id, KEY_VERSION, item.blob.as_ref().unwrap()).is_err(), "a meeting is no dictation");
        // Said by a later version in a way this one does not know.
        let later = key.seal_meeting("acct", id, KEY_VERSION, b"not packed json");
        assert!(open(&key, "acct", &WireItem { blob: Some(later), ..item }).is_none());
    }

    #[test]
    fn three_hours_of_talk_stay_well_under_the_limit() {
        let sealed = seal(&SyncKey::generate(), "acct", "id", &long_meeting(2_200)).unwrap();
        assert!(sealed.len() < LARGEST / 4, "{}", sealed.len());
    }

    #[test]
    fn a_push_is_cut_where_it_gets_too_big_and_deletions_go_along() {
        let key = SyncKey::generate();
        let item = |id: &str, meeting| SyncedMeeting { id: id.into(), updated_at: 1, meeting };
        let one = seal(&key, "acct", "a", &long_meeting(40)).unwrap().len();
        let ids = |wire: &[WireItem]| wire.iter().map(|item| item.id.clone()).collect::<Vec<_>>();

        let pending = [item("a", None), item("b", Some(long_meeting(40))), item("c", Some(long_meeting(40)))];
        let (count, wire) = batch(&key, "acct", &pending, one * 2, one * 3 / 2);
        assert_eq!((count, ids(&wire)), (2, vec!["a".into(), "b".into()]));
        // Alone it goes even when it fills a push.
        assert_eq!(batch(&key, "acct", &pending[1..], one * 2, one / 2).0, 1);
        // Too big for the backend: passed over, so that the others still go.
        let (count, wire) = batch(&key, "acct", &[item("d", Some(long_meeting(400))), item("e", None)], one * 2, one * 3);
        assert_eq!((count, ids(&wire)), (2, vec!["e".into()]));
    }
}
