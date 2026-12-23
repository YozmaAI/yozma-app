//! Links to the person's calendars. Whoever has such a link can read the calendar, so it is sealed
//! like dictated text. What is in the calendars is not kept: it is read again.

use crate::{OF_CURRENT_ACCOUNT, Store, StoreError, now_ms};
use rusqlite::params;

pub(crate) const MIGRATION: &str = r#"
    -- Calendars Kotib reads, see `calendars.rs`: link and name are sealed, `uid` is what to.
    CREATE TABLE calendar_link (
        id INTEGER PRIMARY KEY,
        uid TEXT NOT NULL UNIQUE,
        link TEXT NOT NULL,
        name TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        account TEXT
    );
    -- Names of those the calendar says were invited, sealed: a JSON array.
    ALTER TABLE meeting ADD COLUMN guests TEXT;
"#;

const LINK_KIND: &str = "calendar_link";
const NAME_KIND: &str = "calendar_name";

/// Deliberately no `Debug`: the link must not reach a log.
#[derive(Clone, PartialEq, Eq)]
pub struct CalendarLink {
    pub id: i64,
    pub link: String,
    /// What the calendar calls itself, empty until it was read.
    pub name: String,
}

impl Store {
    /// Of whoever is signed in, oldest first.
    pub fn calendar_links(&self) -> Result<Vec<CalendarLink>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(Vec::new()) };
        let connection = self.reader.lock().unwrap();
        let mut statement = connection
            .prepare(&format!("SELECT s.id, s.uid, s.link, s.name FROM calendar_link s WHERE {OF_CURRENT_ACCOUNT} ORDER BY s.id"))?;
        let rows = statement
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        // One the key does not open cannot be read any more.
        let open = |(id, uid, link, name): (i64, String, String, String)| {
            Some(CalendarLink {
                id,
                link: sealer.open(&link, &uid, LINK_KIND)?,
                name: sealer.open(&name, &uid, NAME_KIND).unwrap_or_default(),
            })
        };
        Ok(rows.into_iter().filter_map(open).collect())
    }

    /// `None` when there is no key to seal it with: a link is never written in the open.
    pub fn add_calendar_link(&self, link: &str, name: &str) -> Result<Option<i64>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(None) };
        let uid = uuid::Uuid::new_v4().to_string();
        let connection = self.reader.lock().unwrap();
        connection.execute(
            "INSERT INTO calendar_link (uid, link, name, created_at, account)
             VALUES (?1, ?2, ?3, ?4, (SELECT value FROM setting WHERE key = 'library_account'))",
            params![uid, sealer.seal(link, &uid, LINK_KIND), sealer.seal(name, &uid, NAME_KIND), now_ms() as i64],
        )?;
        Ok(Some(connection.last_insert_rowid()))
    }

    pub fn delete_calendar_link(&self, id: i64) -> Result<(), StoreError> {
        let connection = self.reader.lock().unwrap();
        connection.execute(&format!("DELETE FROM calendar_link AS s WHERE s.id = ?1 AND {OF_CURRENT_ACCOUNT}"), params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{Store, TextKey};
    use yozma_core::library::LibraryStore;

    #[test]
    fn a_link_is_sealed_and_each_account_has_its_own() {
        let path = std::env::temp_dir().join(format!("yozma-calendars-{}.db", std::process::id()));
        let clean = || {
            for end in ["", "-wal", "-shm"] {
                let _ = std::fs::remove_file(format!("{}{end}", path.display()));
            }
        };
        clean();
        let store = Store::open(&path, Some(TextKey::from_bytes([7; 32]))).unwrap();
        let id = store.add_calendar_link("https://calendar.example/secret-word/basic.ics", "Ish").unwrap().unwrap();
        let names = || store.calendar_links().unwrap().into_iter().map(|one| one.name).collect::<Vec<_>>();

        store.adopt_account("a");
        assert_eq!(names(), ["Ish"], "added before signing in, it is the first account's");
        store.adopt_account("b");
        assert!(names().is_empty());
        store.delete_calendar_link(id).unwrap();
        store.adopt_account("a");
        assert_eq!(names(), ["Ish"], "b cannot delete a's");

        store.flush();
        let raw = [std::fs::read(&path).unwrap(), std::fs::read(format!("{}-wal", path.display())).unwrap_or_default()].concat();
        assert!(!raw.windows(11).any(|bytes| bytes == b"secret-word"));
        store.delete_calendar_link(id).unwrap();
        assert!(names().is_empty());
        drop(store);
        clean();
    }
}
