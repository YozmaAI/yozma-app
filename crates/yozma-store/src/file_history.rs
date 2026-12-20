//! Files and voice messages turned into text on the Files page, kept so they can be found again.
//! The file's name and its text are sealed like dictated text, each tied to its row, and the
//! history keeps them only as long as the retention setting keeps dictations: with "never",
//! nothing is written at all. Each account sees its own, as with the dictation history.
//!
//! These stay on this device: the history sync carries dictations only.

use crate::seal::Sealer;
use crate::{OF_CURRENT_ACCOUNT, Store, StoreError, now_ms, read_settings};
use rusqlite::{Connection, params};
use yozma_core::settings::Retention;

pub(crate) const MIGRATION: &str = r#"
    -- Files and voice messages turned into text. The name and the text are sealed, see
    -- `file_history.rs`; `uid` is what the sealing is tied to.
    CREATE TABLE file_transcript (
        id INTEGER PRIMARY KEY,
        uid TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        seconds INTEGER NOT NULL DEFAULT 0,
        text TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        account TEXT
    );
    CREATE INDEX file_transcript_created ON file_transcript (account, created_at DESC);
"#;

const NAME_KIND: &str = "file_name";
const TEXT_KIND: &str = "file_text";
/// A name longer than this is cut: it is only there to tell one file from another.
const MAX_NAME_CHARS: usize = 200;

/// One file in the Files page's history. Times are milliseconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTranscriptRow {
    pub id: i64,
    /// The file's own name, without the folder. Empty when there was none, such as a recording
    /// shared from another app that gave no name.
    pub name: String,
    pub seconds: u64,
    pub created_at_ms: u64,
    pub text: String,
}

/// The last part of a path, as either system writes it, trimmed and cut to a sensible length.
fn plain_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    last.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect()
}

/// Whatever is past the retention period goes, for every account: the period is this device's.
pub(crate) fn purge(connection: &Connection, retention: Retention) -> rusqlite::Result<usize> {
    let Some(keep_ms) = retention.keep_ms() else { return Ok(0) };
    let cutoff = now_ms().saturating_sub(keep_ms) as i64;
    connection.execute("DELETE FROM file_transcript WHERE created_at < ?1", params![cutoff])
}

impl Store {
    /// Keeps a file's text after it came back. `None` when nothing is kept: the retention setting
    /// says never, there is no key to seal it with, or there is no text.
    pub fn add_file_transcript(&self, name: &str, seconds: u64, text: &str) -> Result<Option<i64>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(None) };
        if text.trim().is_empty() {
            return Ok(None);
        }
        let reader = self.reader.lock().unwrap();
        let retention = read_settings(&reader)?.retention;
        if retention == Retention::Never {
            return Ok(None);
        }
        let uid = uuid::Uuid::new_v4().to_string();
        reader.execute(
            "INSERT INTO file_transcript (uid, name, seconds, text, created_at, account)
             VALUES (?1, ?2, ?3, ?4, ?5, (SELECT value FROM setting WHERE key = 'library_account'))",
            params![
                uid,
                sealer.seal(&plain_name(name), &uid, NAME_KIND),
                i64::try_from(seconds).unwrap_or(i64::MAX),
                sealer.seal(text, &uid, TEXT_KIND),
                now_ms() as i64
            ],
        )?;
        let id = reader.last_insert_rowid();
        purge(&reader, retention)?;
        Ok(Some(id))
    }

    /// The files of whoever is signed in, newest first. One whose text the key does not open is
    /// left out rather than shown empty.
    pub fn file_history(&self, limit: u32) -> Result<Vec<FileTranscriptRow>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(Vec::new()) };
        let reader = self.reader.lock().unwrap();
        purge(&reader, read_settings(&reader)?.retention)?;
        let mut statement = reader.prepare(&format!(
            "SELECT s.id, s.uid, s.name, s.seconds, s.text, s.created_at FROM file_transcript s
             WHERE {OF_CURRENT_ACCOUNT} ORDER BY s.created_at DESC, s.id DESC LIMIT ?1"
        ))?;
        let rows = statement.query_map(params![limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })?;
        let mut files = Vec::new();
        for row in rows {
            let (id, uid, name, seconds, text, created_at) = row?;
            if let Some(file) = open_row(sealer, id, &uid, &name, seconds, &text, created_at) {
                files.push(file);
            }
        }
        Ok(files)
    }

    pub fn delete_file_transcript(&self, id: i64) -> Result<(), StoreError> {
        self.reader.lock().unwrap().execute("DELETE FROM file_transcript WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Only the files shown: another account's are not this person's to clear.
    pub fn clear_file_history(&self) -> Result<(), StoreError> {
        self.reader.lock().unwrap().execute(&format!("DELETE FROM file_transcript AS s WHERE {OF_CURRENT_ACCOUNT}"), [])?;
        Ok(())
    }
}

fn open_row(sealer: &Sealer, id: i64, uid: &str, name: &str, seconds: i64, text: &str, created_at: i64) -> Option<FileTranscriptRow> {
    Some(FileTranscriptRow {
        id,
        name: sealer.open(name, uid, NAME_KIND).unwrap_or_default(),
        seconds: u64::try_from(seconds).unwrap_or(0),
        created_at_ms: u64::try_from(created_at).unwrap_or(0),
        text: sealer.open(text, uid, TEXT_KIND)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextKey;
    use std::path::{Path, PathBuf};

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let temp = Self(std::env::temp_dir().join(format!("yozma-files-{name}-{}.db", std::process::id())));
            temp.clean();
            temp
        }

        fn clean(&self) {
            for suffix in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
            }
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            self.clean();
        }
    }

    fn key() -> TextKey {
        TextKey::from_encoded("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8").unwrap()
    }

    fn open(path: &Path) -> Store {
        Store::open(path, Some(key())).unwrap()
    }

    fn raw_rows(path: &Path) -> Vec<(String, String)> {
        let connection = Connection::open(path).unwrap();
        let mut statement = connection.prepare("SELECT name, text FROM file_transcript").unwrap();
        statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap()
    }

    #[test]
    fn a_file_is_kept_sealed_and_comes_back_newest_first() {
        let temp = Temp::new("kept");
        let store = open(&temp.0);
        let first = store.add_file_transcript("C:\\Users\\me\\Downloads\\ovozli xabar.ogg", 75, "Assalomu alaykum").unwrap();
        let second = store.add_file_transcript("/home/me/uchrashuv.m4a", 3600, "Bugungi uçraşuv").unwrap();
        assert!(first.is_some() && second.is_some());

        let files = store.file_history(10).unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "uchrashuv.m4a");
        assert_eq!(files[0].seconds, 3600);
        assert_eq!(files[0].text, "Bugungi uçraşuv");
        assert_eq!(files[1].name, "ovozli xabar.ogg");
        assert_eq!(files[1].text, "Assalomu alaykum");

        // Neither the name nor the text is on disk as it was said.
        for (name, text) in raw_rows(&temp.0) {
            assert!(name.starts_with("enc1:") && text.starts_with("enc1:"));
            assert!(!name.contains("uchrashuv") && !text.contains("alaykum"));
        }
    }

    #[test]
    fn nothing_is_kept_with_never_or_without_a_key_or_text() {
        let temp = Temp::new("never");
        let store = open(&temp.0);
        assert_eq!(store.add_file_transcript("a.ogg", 3, "   ").unwrap(), None);
        store.set_setting("retention", "never").unwrap();
        assert_eq!(store.add_file_transcript("a.ogg", 3, "salom").unwrap(), None);
        assert!(raw_rows(&temp.0).is_empty());
        drop(store);

        let temp = Temp::new("nokey");
        let store = Store::open(&temp.0, None).unwrap();
        assert_eq!(store.add_file_transcript("a.ogg", 3, "salom").unwrap(), None);
        assert!(store.file_history(10).unwrap().is_empty());
    }

    #[test]
    fn the_retention_period_takes_old_files_away() {
        let temp = Temp::new("retention");
        let store = open(&temp.0);
        store.add_file_transcript("yangi.ogg", 3, "yangi").unwrap();
        store.add_file_transcript("eski.ogg", 3, "eski").unwrap();
        let two_days_ago = now_ms() as i64 - 2 * 86_400_000;
        Connection::open(&temp.0)
            .unwrap()
            .execute("UPDATE file_transcript SET created_at = ?1 WHERE id = 2", params![two_days_ago])
            .unwrap();

        assert_eq!(store.file_history(10).unwrap().len(), 2, "a month keeps both");
        store.set_setting("retention", "day").unwrap();
        store.purge_expired().unwrap();
        let files = store.file_history(10).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].text, "yangi");

        store.set_setting("retention", "never").unwrap();
        store.purge_expired().unwrap();
        assert!(raw_rows(&temp.0).is_empty(), "never keeps nothing, not even what was kept before");
    }

    #[test]
    fn one_file_or_all_of_them_can_go() {
        let temp = Temp::new("delete");
        let store = open(&temp.0);
        let first = store.add_file_transcript("a.ogg", 1, "bir").unwrap().unwrap();
        store.add_file_transcript("b.ogg", 1, "ikki").unwrap();
        store.add_file_transcript("c.ogg", 1, "uch").unwrap();
        store.delete_file_transcript(first).unwrap();
        assert_eq!(store.file_history(10).unwrap().iter().map(|file| file.text.as_str()).collect::<Vec<_>>(), ["uch", "ikki"]);
        store.clear_file_history().unwrap();
        assert!(store.file_history(10).unwrap().is_empty());
    }

    #[test]
    fn each_account_sees_its_own_files() {
        let temp = Temp::new("accounts");
        let store = open(&temp.0);
        store.set_setting("library_account", "a").unwrap();
        store.add_file_transcript("a.ogg", 1, "a ning fayli").unwrap();
        store.set_setting("library_account", "b").unwrap();
        store.add_file_transcript("b.ogg", 1, "b ning fayli").unwrap();
        assert_eq!(store.file_history(10).unwrap()[0].text, "b ning fayli");
        assert_eq!(store.file_history(10).unwrap().len(), 1);

        store.clear_file_history().unwrap();
        store.set_setting("library_account", "a").unwrap();
        assert_eq!(store.file_history(10).unwrap()[0].text, "a ning fayli", "clearing b's left a's alone");
    }

    #[test]
    fn a_name_is_only_its_last_part() {
        assert_eq!(plain_name("C:\\a\\b\\xabar.ogg"), "xabar.ogg");
        assert_eq!(plain_name("/tmp/x/ovoz.opus"), "ovoz.opus");
        assert_eq!(plain_name("  ovoz.mp3 "), "ovoz.mp3");
        assert_eq!(plain_name(""), "");
        assert_eq!(plain_name(&"a".repeat(500)).chars().count(), MAX_NAME_CHARS);
    }
}
