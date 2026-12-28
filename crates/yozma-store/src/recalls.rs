//! Questions asked about all of Kotib's meetings, with their answers, sealed. An answer repeats what was said in
//! the meetings it rests on, so it goes when any of those is deleted, here or on another computer.

use crate::meetings::TITLE_KIND;
use crate::{OF_CURRENT_ACCOUNT, Store, StoreError, now_ms};
use rusqlite::{OptionalExtension, params};

pub(crate) const MIGRATION: &str = r#"
    -- Questions about all the meetings, see `recalls.rs`: JSON the Hub reads, sealed, `uid` is what to.
    CREATE TABLE recall (
        id INTEGER PRIMARY KEY,
        uid TEXT NOT NULL UNIQUE,
        said TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        account TEXT
    );
    -- The meetings an answer rests on, by their uid.
    CREATE TABLE recall_source (
        recall_id INTEGER NOT NULL REFERENCES recall (id) ON DELETE CASCADE,
        meeting_uid TEXT NOT NULL,
        PRIMARY KEY (recall_id, meeting_uid)
    );
    CREATE INDEX recall_source_meeting ON recall_source (meeting_uid);
    CREATE TRIGGER recall_goes_with_its_meeting AFTER DELETE ON meeting BEGIN
        DELETE FROM recall WHERE id IN (SELECT recall_id FROM recall_source WHERE meeting_uid = OLD.uid);
    END;
"#;

const KIND: &str = "recall";
/// Older ones are forgotten: the meetings are still there to be asked again.
const KEPT: i64 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recall {
    pub id: i64,
    /// JSON, as given to `add_recall`.
    pub said: String,
    pub created_at_ms: u64,
}

/// Enough to name a meeting and open it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingMark {
    pub id: i64,
    pub title: String,
    pub started_at_ms: u64,
}

impl Store {
    /// Keeps a question and its answer. `meetings` are the uids of those the answer rests on.
    pub fn add_recall(&self, said: &str, meetings: &[&str]) -> Result<(), StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(()) };
        let uid = uuid::Uuid::new_v4().to_string();
        let mut connection = self.reader.lock().unwrap();
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO recall (uid, said, created_at, account) VALUES (?1, ?2, ?3, (SELECT value FROM setting WHERE key = 'library_account'))",
            params![uid, sealer.seal(said, &uid, KIND), now_ms() as i64],
        )?;
        let id = transaction.last_insert_rowid();
        for meeting in meetings {
            transaction.execute("INSERT OR IGNORE INTO recall_source (recall_id, meeting_uid) VALUES (?1, ?2)", params![id, meeting])?;
        }
        transaction.execute(
            &format!(
                "DELETE FROM recall AS s WHERE {OF_CURRENT_ACCOUNT} AND s.id NOT IN
                 (SELECT s.id FROM recall s WHERE {OF_CURRENT_ACCOUNT} ORDER BY s.id DESC LIMIT {KEPT})"
            ),
            [],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Of whoever is signed in, oldest first.
    pub fn recalls(&self) -> Result<Vec<Recall>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(Vec::new()) };
        let connection = self.reader.lock().unwrap();
        let rows = connection
            .prepare(&format!("SELECT s.id, s.uid, s.said, s.created_at FROM recall s WHERE {OF_CURRENT_ACCOUNT} ORDER BY s.id"))?
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, i64>(3)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let opened = rows.into_iter().filter_map(|(id, uid, said, at)| {
            Some(Recall { id, said: sealer.open(&said, &uid, KIND)?, created_at_ms: u64::try_from(at).unwrap_or(0) })
        });
        Ok(opened.collect())
    }

    pub fn delete_recalls(&self) -> Result<(), StoreError> {
        self.reader.lock().unwrap().execute(&format!("DELETE FROM recall AS s WHERE {OF_CURRENT_ACCOUNT}"), [])?;
        Ok(())
    }

    /// `None` when it is gone, or another account's.
    pub fn meeting_mark(&self, uid: &str) -> Result<Option<MeetingMark>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(None) };
        let found: Option<(i64, String, i64)> = self
            .reader
            .lock()
            .unwrap()
            .query_row(
                &format!("SELECT s.id, s.title, s.started_at FROM meeting s WHERE s.uid = ?1 AND {OF_CURRENT_ACCOUNT}"),
                params![uid],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        Ok(found.map(|(id, title, started_at)| MeetingMark {
            id,
            title: sealer.open(&title, uid, TITLE_KIND).unwrap_or_default(),
            started_at_ms: u64::try_from(started_at).unwrap_or(0),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{TextKey, day_at};
    use yozma_core::library::LibraryStore;

    fn open(name: &str) -> (Store, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!("yozma-recalls-{name}-{}.db", std::process::id()));
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
        (Store::open(&path, Some(TextKey::from_bytes([7; 32]))).unwrap(), path)
    }

    #[test]
    fn an_answer_goes_with_a_meeting_it_rests_on() {
        let (store, path) = open("goes");
        let ids = [(); 2].map(|()| store.start_meeting().unwrap().unwrap());
        store.set_meeting_title(ids[0], "Narx").unwrap();
        let uids = ids.map(|id| store.meeting(id).unwrap().unwrap().uid);
        store.add_recall("ikkalasidan", &[&uids[0], &uids[1], &uids[1]]).unwrap();
        store.add_recall("ikkinçisidan", &[&uids[1]]).unwrap();
        store.add_recall("heç qaysidan", &[]).unwrap();
        let said = || store.recalls().unwrap().into_iter().map(|one| one.said).collect::<Vec<_>>();
        assert_eq!(said(), ["ikkalasidan", "ikkinçisidan", "heç qaysidan"]);
        let mark = store.meeting_mark(&uids[0]).unwrap().unwrap();
        assert_eq!((mark.id, mark.title.as_str()), (ids[0], "Narx"));
        store.delete_meeting(ids[0]).unwrap();
        assert_eq!(said(), ["ikkinçisidan", "heç qaysidan"]);
        assert_eq!(store.meeting_mark(&uids[0]).unwrap(), None);

        // Another account sees none of them, and does not take them away.
        store.adopt_account("first");
        store.reader.lock().unwrap().execute("UPDATE setting SET value = 'second' WHERE key = 'library_account'", []).unwrap();
        store.delete_recalls().unwrap();
        assert!(said().is_empty());
        drop(store);
        let bytes = std::fs::read(&path).unwrap();
        assert!(!String::from_utf8_lossy(&bytes).contains("qaysidan"), "sealed in the file");
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn only_the_last_hundred_are_kept() {
        let (store, path) = open("kept");
        for index in 0..KEPT + 5 {
            store.add_recall(&index.to_string(), &[]).unwrap();
        }
        let kept = store.recalls().unwrap();
        assert_eq!((kept.len() as i64, kept[0].said.as_str()), (KEPT, "5"));
        drop(store);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn days_are_the_persons_own() {
        assert_eq!(day_at(0, 0), "1970-01-01");
        // 2024-02-29 20:30 UTC is already March in Tashkent.
        assert_eq!((day_at(1_709_238_600_000, 0).as_str(), day_at(1_709_238_600_000, 300).as_str()), ("2024-02-29", "2024-03-01"));
        assert_eq!(day_at(1_798_464_993_579, 300), "2026-12-28");
    }
}
