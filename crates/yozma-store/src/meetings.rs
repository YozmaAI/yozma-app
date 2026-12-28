//! Kotib's meetings: what each side said and when, and what the person noted down meanwhile.
//! Everything said or written is sealed like dictated text, each piece tied to its place.
//!
//! What is said is written as it is heard, so a crash loses a sentence and not the meeting.
//! Meetings stay until deleted: the retention setting is about dictations, which are many and
//! small. They stay on this device unless the person has them synced (`meeting_sync.rs`), and each
//! account sees its own.

use crate::seal::Sealer;
use crate::{OF_CURRENT_ACCOUNT, Store, StoreError, now_ms};
use rusqlite::{Connection, OptionalExtension, Params, params};

pub(crate) const MIGRATION: &str = r#"
    -- Kotib's meetings, see `meetings.rs`. Titles, notes and what was said are sealed; `uid` is
    -- what the sealing is tied to. `ended_at` is null while one is being recorded.
    CREATE TABLE meeting (
        id INTEGER PRIMARY KEY,
        uid TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL,
        notes TEXT NOT NULL,
        started_at INTEGER NOT NULL,
        ended_at INTEGER,
        account TEXT
    );
    CREATE INDEX meeting_started ON meeting (account, started_at DESC);

    CREATE TABLE meeting_turn (
        id INTEGER PRIMARY KEY,
        meeting_id INTEGER NOT NULL REFERENCES meeting (id) ON DELETE CASCADE,
        side TEXT NOT NULL CHECK (side IN ('you','them')),
        start_ms INTEGER NOT NULL,
        text TEXT NOT NULL
    );
    CREATE INDEX meeting_turn_meeting ON meeting_turn (meeting_id, start_ms);
"#;

pub(crate) const SUMMARY_MIGRATION: &str = r#"
    -- What a model made of a meeting, sealed: JSON the Hub reads. Made again, it takes the old one's
    -- place. `heard` is what the recogniser wrote, sealed, where the summary corrected a word.
    CREATE TABLE meeting_summary (
        meeting_id INTEGER PRIMARY KEY REFERENCES meeting (id) ON DELETE CASCADE,
        summary TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    ALTER TABLE meeting_turn ADD COLUMN heard TEXT;
"#;

pub(crate) const ANSWER_MIGRATION: &str = r#"
    -- What was asked about a meeting and answered, sealed: JSON the Hub reads.
    CREATE TABLE meeting_answer (
        id INTEGER PRIMARY KEY,
        meeting_id INTEGER NOT NULL REFERENCES meeting (id) ON DELETE CASCADE,
        said TEXT NOT NULL,
        created_at INTEGER NOT NULL
    );
    CREATE INDEX meeting_answer_meeting ON meeting_answer (meeting_id, id);
"#;

pub(crate) const PEOPLE_MIGRATION: &str = r#"
    -- Which of the others said it, when they could be told apart by voice: 1, 2 and so on, null when
    -- not. Their names are what the person typed, sealed.
    ALTER TABLE meeting_turn ADD COLUMN person INTEGER;
    CREATE TABLE meeting_person (
        meeting_id INTEGER NOT NULL REFERENCES meeting (id) ON DELETE CASCADE,
        person INTEGER NOT NULL,
        name TEXT NOT NULL,
        PRIMARY KEY (meeting_id, person)
    );
"#;

pub(crate) const TITLE_KIND: &str = "meeting_title";
pub(crate) const NOTES_KIND: &str = "meeting_notes";
pub(crate) const SUMMARY_KIND: &str = "meeting_summary";
pub(crate) const ANSWER_KIND: &str = "meeting_answer";
pub(crate) const GUESTS_KIND: &str = "meeting_guests";
const MAX_TITLE_CHARS: usize = 200;
const MAX_NAME_CHARS: usize = 60;
const MAX_NOTES_CHARS: usize = 50_000;
/// How much of a meeting its row in the list shows.
const PREVIEW_CHARS: usize = 200;

/// Who was speaking: the person at this computer, or the others, through its speakers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeetingSide {
    You,
    Them,
}

impl MeetingSide {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::You => "you",
            Self::Them => "them",
        }
    }
}

/// What sealing a turn's text is bound to: its side and moment cannot be changed under it.
pub(crate) fn turn_kind(side: &str, start_ms: i64) -> String {
    format!("meeting_turn:{side}:{start_ms}")
}

pub(crate) fn name_kind(person: u32) -> String {
    format!("meeting_person:{person}")
}

pub(crate) fn heard_kind(side: &str, start_ms: i64) -> String {
    format!("meeting_heard:{side}:{start_ms}")
}

/// A misheard word: in turn number `turn` of [`Meeting::turns`], `wrong` should be `right`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingFix {
    pub turn: usize,
    pub wrong: String,
    pub right: String,
}

/// The text with the words put right, if they stand in it on their own and exactly once: else it
/// is not clear what was meant.
fn put_right(text: &str, fix: &MeetingFix) -> Option<String> {
    let part_of_word = |c: char| c.is_alphanumeric() || matches!(c, '\'' | 'ʻ' | 'ʼ' | '’' | '‘');
    let mut places = text.match_indices(fix.wrong.as_str()).map(|(at, _)| at).filter(|&at| {
        !text[..at].chars().next_back().is_some_and(part_of_word) && !text[at + fix.wrong.len()..].chars().next().is_some_and(part_of_word)
    });
    let at = places.next()?;
    if fix.wrong.trim().is_empty() || places.next().is_some() {
        return None;
    }
    Some(format!("{}{}{}", &text[..at], fix.right, &text[at + fix.wrong.len()..]))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingTurn {
    pub side: MeetingSide,
    /// From the start of the meeting.
    pub start_ms: u64,
    pub text: String,
    /// Which of the others it was, from 1, when they could be told apart by voice.
    pub person: Option<u32>,
}

/// One of the others, as the person named them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingPerson {
    pub person: u32,
    pub name: String,
}

/// A meeting in the list. Times are milliseconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeetingRow {
    pub id: i64,
    /// Empty until the person gives one.
    pub title: String,
    pub started_at_ms: u64,
    /// `None` while it is being recorded.
    pub ended_at_ms: Option<u64>,
    /// The first words said.
    pub preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meeting {
    pub id: i64,
    /// The same everywhere, unlike `id`.
    pub uid: String,
    pub title: String,
    pub notes: String,
    pub started_at_ms: u64,
    pub ended_at_ms: Option<u64>,
    /// In the order they were said.
    pub turns: Vec<MeetingTurn>,
    /// Those who have a name, by number.
    pub people: Vec<MeetingPerson>,
    /// Names of those the calendar says were invited: JSON, as given to `set_meeting_guests`.
    pub guests: Option<String>,
    /// JSON, as it was given to `save_meeting_summary`.
    pub summary: Option<String>,
    /// JSON, as given to `add_meeting_answer`, oldest first.
    pub answers: Vec<String>,
}

type Raw = (i64, String, String, String, i64, Option<i64>);

const COLUMNS: &str = "s.id, s.uid, s.title, s.notes, s.started_at, s.ended_at";

fn raw(row: &rusqlite::Row<'_>) -> rusqlite::Result<Raw> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?))
}

fn ms(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

/// Left open by a crash or a lost battery: it ended with the last thing heard.
pub(crate) fn close_unfinished(connection: &Connection) -> rusqlite::Result<usize> {
    connection.execute(
        "UPDATE meeting SET ended_at = started_at + COALESCE((SELECT MAX(start_ms) FROM meeting_turn WHERE meeting_id = meeting.id), 0)
          WHERE ended_at IS NULL",
        [],
    )
}

/// Each with its row.
fn turns(connection: &Connection, sealer: &Sealer, id: i64, uid: &str, limit: u32) -> rusqlite::Result<Vec<(i64, MeetingTurn)>> {
    let mut statement = connection
        .prepare("SELECT id, side, start_ms, text, person FROM meeting_turn WHERE meeting_id = ?1 ORDER BY start_ms, id LIMIT ?2")?;
    let rows = statement
        .query_map(params![id, limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<u32>>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    // One the key does not open is left out rather than shown empty.
    let open = |(row, side, start_ms, text, person): (i64, String, i64, String, Option<u32>)| {
        let text = sealer.open(&text, uid, &turn_kind(&side, start_ms))?;
        let side = if side == MeetingSide::You.as_str() { MeetingSide::You } else { MeetingSide::Them };
        Some((row, MeetingTurn { side, start_ms: ms(start_ms), text, person }))
    };
    Ok(rows.into_iter().filter_map(open).collect())
}

impl Store {
    /// `None` when there is no key to seal it with: a meeting is never written in the open.
    pub fn start_meeting(&self) -> Result<Option<i64>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(None) };
        let uid = uuid::Uuid::new_v4().to_string();
        let connection = self.reader.lock().unwrap();
        connection.execute(
            "INSERT INTO meeting (uid, title, notes, started_at, account)
             VALUES (?1, ?2, ?3, ?4, (SELECT value FROM setting WHERE key = 'library_account'))",
            params![uid, sealer.seal("", &uid, TITLE_KIND), sealer.seal("", &uid, NOTES_KIND), now_ms() as i64],
        )?;
        Ok(Some(connection.last_insert_rowid()))
    }

    /// Something said. Nothing happens when the meeting was deleted meanwhile.
    pub fn add_meeting_turn(&self, id: i64, turn: &MeetingTurn) -> Result<(), StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(()) };
        let connection = self.reader.lock().unwrap();
        let Some(uid) = uid_of(&connection, id)? else { return Ok(()) };
        let (side, start_ms) = (turn.side.as_str(), i64::try_from(turn.start_ms).unwrap_or(i64::MAX));
        let text = sealer.seal(&turn.text, &uid, &turn_kind(side, start_ms));
        connection.execute(
            "INSERT INTO meeting_turn (meeting_id, side, start_ms, text, person) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, side, start_ms, text, turn.person],
        )?;
        Ok(())
    }

    pub fn end_meeting(&self, id: i64) -> Result<(), StoreError> {
        let connection = self.reader.lock().unwrap();
        let ended =
            connection.execute("UPDATE meeting SET ended_at = ?2 WHERE id = ?1 AND ended_at IS NULL", params![id, now_ms() as i64])?;
        if ended > 0 {
            changed(&connection, id, &[TURNS_AT])?;
        }
        drop(connection);
        self.meeting_changed();
        Ok(())
    }

    /// The meetings of whoever is signed in, newest first.
    pub fn meetings(&self, limit: u32) -> Result<Vec<MeetingRow>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(Vec::new()) };
        let connection = self.reader.lock().unwrap();
        let mut statement = connection.prepare(&format!(
            "SELECT {COLUMNS} FROM meeting s WHERE {OF_CURRENT_ACCOUNT} ORDER BY s.started_at DESC, s.id DESC LIMIT ?1"
        ))?;
        let rows = statement.query_map(params![limit], raw)?.collect::<Result<Vec<_>, _>>()?;
        let mut meetings = Vec::with_capacity(rows.len());
        for (id, uid, title, _, started_at, ended_at) in rows {
            let said = turns(&connection, sealer, id, &uid, 3)?.into_iter().map(|(_, turn)| turn.text).collect::<Vec<_>>().join(" ");
            meetings.push(MeetingRow {
                id,
                title: sealer.open(&title, &uid, TITLE_KIND).unwrap_or_default(),
                started_at_ms: ms(started_at),
                ended_at_ms: ended_at.map(ms),
                preview: said.chars().take(PREVIEW_CHARS).collect(),
            });
        }
        Ok(meetings)
    }

    /// The same meetings without opening them, newest first.
    pub fn meeting_ids(&self, limit: u32) -> Result<Vec<i64>, StoreError> {
        let connection = self.reader.lock().unwrap();
        let mut statement = connection
            .prepare(&format!("SELECT s.id FROM meeting s WHERE {OF_CURRENT_ACCOUNT} ORDER BY s.started_at DESC, s.id DESC LIMIT ?1"))?;
        Ok(statement.query_map(params![limit], |row| row.get(0))?.collect::<Result<_, _>>()?)
    }

    /// `None` when it is gone, or another account's.
    pub fn meeting(&self, id: i64) -> Result<Option<Meeting>, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(None) };
        let connection = self.reader.lock().unwrap();
        let found = connection
            .query_row(&format!("SELECT {COLUMNS} FROM meeting s WHERE s.id = ?1 AND {OF_CURRENT_ACCOUNT}"), params![id], raw)
            .optional()?;
        let Some((id, uid, title, notes, started_at, ended_at)) = found else { return Ok(None) };
        let summary: Option<String> =
            connection.query_row("SELECT summary FROM meeting_summary WHERE meeting_id = ?1", params![id], |row| row.get(0)).optional()?;
        let answers = connection
            .prepare("SELECT said FROM meeting_answer WHERE meeting_id = ?1 ORDER BY created_at, id")?
            .query_map(params![id], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let guests: Option<String> = connection.query_row("SELECT guests FROM meeting WHERE id = ?1", params![id], |row| row.get(0))?;
        let people = connection
            .prepare("SELECT person, name FROM meeting_person WHERE meeting_id = ?1 ORDER BY person")?
            .query_map(params![id], |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let named = |(person, name): (u32, String)| Some(MeetingPerson { person, name: sealer.open(&name, &uid, &name_kind(person))? });
        Ok(Some(Meeting {
            people: people.into_iter().filter_map(named).collect(),
            guests: guests.and_then(|guests| sealer.open(&guests, &uid, GUESTS_KIND)),
            id,
            title: sealer.open(&title, &uid, TITLE_KIND).unwrap_or_default(),
            notes: sealer.open(&notes, &uid, NOTES_KIND).unwrap_or_default(),
            started_at_ms: ms(started_at),
            ended_at_ms: ended_at.map(ms),
            turns: turns(&connection, sealer, id, &uid, u32::MAX)?.into_iter().map(|(_, turn)| turn).collect(),
            answers: answers.iter().filter_map(|said| sealer.open(said, &uid, ANSWER_KIND)).collect(),
            summary: summary.and_then(|summary| sealer.open(&summary, &uid, SUMMARY_KIND)),
            uid,
        }))
    }

    /// Says who of the others said what: turns of theirs by when they began, with a number from 1.
    pub fn set_meeting_people(&self, id: i64, whose: &[(u64, u32)]) -> Result<(), StoreError> {
        let mut connection = self.reader.lock().unwrap();
        if uid_of(&connection, id)?.is_none() {
            return Ok(());
        }
        let transaction = connection.transaction()?;
        for (start_ms, person) in whose {
            transaction.execute(
                "UPDATE meeting_turn SET person = ?3 WHERE meeting_id = ?1 AND side = 'them' AND start_ms = ?2",
                params![id, i64::try_from(*start_ms).unwrap_or(i64::MAX), person],
            )?;
        }
        changed(&transaction, id, &[TURNS_AT])?;
        transaction.commit()?;
        drop(connection);
        self.meeting_changed();
        Ok(())
    }

    /// An empty name takes the name away.
    pub fn name_meeting_person(&self, id: i64, person: u32, name: &str) -> Result<(), StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(()) };
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NAME_CHARS).collect();
        let connection = self.reader.lock().unwrap();
        let Some(uid) = uid_of(&connection, id)? else { return Ok(()) };
        if name.is_empty() {
            connection.execute("DELETE FROM meeting_person WHERE meeting_id = ?1 AND person = ?2", params![id, person])?;
        } else {
            connection.execute(
                "INSERT INTO meeting_person (meeting_id, person, name) VALUES (?1, ?2, ?3)
                 ON CONFLICT (meeting_id, person) DO UPDATE SET name = excluded.name",
                params![id, person, sealer.seal(&name, &uid, &name_kind(person))],
            )?;
        }
        changed(&connection, id, &[PEOPLE_AT])?;
        drop(connection);
        self.meeting_changed();
        Ok(())
    }

    /// Two numbers were one person: everything of `from` becomes `into`'s, who keeps their name.
    pub fn merge_meeting_people(&self, id: i64, from: u32, into: u32) -> Result<(), StoreError> {
        if from == into {
            return Ok(());
        }
        let mut connection = self.reader.lock().unwrap();
        if uid_of(&connection, id)?.is_none() {
            return Ok(());
        }
        let transaction = connection.transaction()?;
        transaction.execute("UPDATE meeting_turn SET person = ?3 WHERE meeting_id = ?1 AND person = ?2", params![id, from, into])?;
        transaction.execute("DELETE FROM meeting_person WHERE meeting_id = ?1 AND person = ?2", params![id, from])?;
        changed(&transaction, id, &[TURNS_AT, PEOPLE_AT])?;
        transaction.commit()?;
        drop(connection);
        self.meeting_changed();
        Ok(())
    }

    /// Keeps a question and its answer with the meeting.
    pub fn add_meeting_answer(&self, id: i64, said: &str) -> Result<(), StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(()) };
        let connection = self.reader.lock().unwrap();
        // Deleted while the answer was on its way.
        let Some(uid) = uid_of(&connection, id)? else { return Ok(()) };
        connection.execute(
            "INSERT INTO meeting_answer (meeting_id, said, created_at, uid) VALUES (?1, ?2, ?3, ?4)",
            params![id, sealer.seal(said, &uid, ANSWER_KIND), now_ms() as i64, uuid::Uuid::new_v4().to_string()],
        )?;
        changed(&connection, id, &[])?;
        drop(connection);
        self.meeting_changed();
        Ok(())
    }

    /// Keeps a summary and puts right the words it says were misheard. What the recogniser wrote
    /// stays beside the correction. Returns how many were put right.
    pub fn save_meeting_summary(&self, id: i64, summary: &str, fixes: &[MeetingFix]) -> Result<usize, StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(0) };
        let mut connection = self.reader.lock().unwrap();
        let Some(uid) = uid_of(&connection, id)? else { return Ok(0) };
        let mut turns = turns(&connection, sealer, id, &uid, u32::MAX)?;
        let transaction = connection.transaction()?;
        transaction.execute(
            "INSERT INTO meeting_summary (meeting_id, summary, created_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (meeting_id) DO UPDATE SET summary = excluded.summary, created_at = MAX(excluded.created_at, created_at + 1)",
            params![id, sealer.seal(summary, &uid, SUMMARY_KIND), now_ms() as i64],
        )?;
        let mut done = 0;
        for fix in fixes {
            let Some((row, turn)) = turns.get_mut(fix.turn) else { continue };
            let Some(text) = put_right(&turn.text, fix) else { continue };
            let (side, start_ms) = (turn.side.as_str(), i64::try_from(turn.start_ms).unwrap_or(i64::MAX));
            transaction.execute(
                "UPDATE meeting_turn SET text = ?2, heard = COALESCE(heard, ?3) WHERE id = ?1",
                params![
                    *row,
                    sealer.seal(&text, &uid, &turn_kind(side, start_ms)),
                    sealer.seal(&turn.text, &uid, &heard_kind(side, start_ms))
                ],
            )?;
            turn.text = text;
            done += 1;
        }
        changed(&transaction, id, if done > 0 { &[TURNS_AT] } else { &[] })?;
        transaction.commit()?;
        drop(connection);
        self.meeting_changed();
        Ok(done)
    }

    pub fn set_meeting_title(&self, id: i64, title: &str) -> Result<(), StoreError> {
        // One line, however it was pasted.
        let title: String = title.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TITLE_CHARS).collect();
        self.set_sealed(id, "title", &title, TITLE_KIND)
    }

    pub fn set_meeting_guests(&self, id: i64, guests: &str) -> Result<(), StoreError> {
        self.set_sealed(id, "guests", guests, GUESTS_KIND)
    }

    /// The person's own notes, kept exactly as they were written.
    pub fn set_meeting_notes(&self, id: i64, notes: &str) -> Result<(), StoreError> {
        let notes: String = notes.chars().take(MAX_NOTES_CHARS).collect();
        self.set_sealed(id, "notes", &notes, NOTES_KIND)
    }

    /// `part` is a column of the meeting: title, notes or guests.
    fn set_sealed(&self, id: i64, part: &str, text: &str, kind: &str) -> Result<(), StoreError> {
        let Some(sealer) = self.sealer.as_deref() else { return Ok(()) };
        let connection = self.reader.lock().unwrap();
        if let Some(uid) = uid_of(&connection, id)? {
            connection.execute(&format!("UPDATE meeting SET {part} = ?2 WHERE id = ?1"), params![id, sealer.seal(text, &uid, kind)])?;
            changed(&connection, id, &[&format!("{part}_at")])?;
        }
        drop(connection);
        self.meeting_changed();
        Ok(())
    }

    pub fn delete_meeting(&self, id: i64) -> Result<(), StoreError> {
        self.delete_where(&format!("s.id = ?1 AND {OF_CURRENT_ACCOUNT}"), params![id])
    }

    /// All of them, with what was made of them.
    pub fn delete_meetings(&self) -> Result<(), StoreError> {
        self.delete_where(OF_CURRENT_ACCOUNT, [])
    }

    fn delete_where<P: Params + Copy>(&self, filter: &str, values: P) -> Result<(), StoreError> {
        let mut connection = self.reader.lock().unwrap();
        let transaction = connection.transaction()?;
        crate::meeting_sync::bury(&transaction, filter, values)?;
        transaction.execute(&format!("DELETE FROM meeting AS s WHERE {filter}"), values)?;
        transaction.commit()?;
        drop(connection);
        self.meeting_changed();
        Ok(())
    }

    /// Called after anything about a meeting changed here, for the sync to go round soon.
    pub fn on_meeting_change(&self, listener: impl Fn() + Send + Sync + 'static) {
        *self.meeting_listener.lock().unwrap() = Some(Box::new(listener));
    }

    fn meeting_changed(&self) {
        if let Some(listener) = self.meeting_listener.lock().unwrap().as_ref() {
            listener();
        }
    }
}

pub(crate) const TURNS_AT: &str = "turns_at";
pub(crate) const PEOPLE_AT: &str = "people_at";

/// Something of a meeting changed: when, for the parts it changed in, and it waits to be synced. Always
/// later than before, whatever the clock says, so that a change made after another one wins over it.
fn changed(connection: &Connection, id: i64, parts: &[&str]) -> rusqlite::Result<()> {
    let parts: String = parts.iter().map(|part| format!("{part} = MAX(?2, {part} + 1), ")).collect();
    connection.execute(
        &format!("UPDATE meeting SET {parts}sync_updated = MAX(?2, sync_updated + 1), sync_sent = 0 WHERE id = ?1"),
        params![id, now_ms() as i64],
    )?;
    Ok(())
}

/// Only of the account signed in, so nothing is written into another's meeting.
fn uid_of(connection: &Connection, id: i64) -> rusqlite::Result<Option<String>> {
    connection
        .query_row(&format!("SELECT s.uid FROM meeting s WHERE s.id = ?1 AND {OF_CURRENT_ACCOUNT}"), params![id], |row| row.get(0))
        .optional()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextKey;
    use std::path::{Path, PathBuf};
    use yozma_core::library::LibraryStore;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let temp = Self(std::env::temp_dir().join(format!("yozma-meetings-{name}-{}.db", std::process::id())));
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

    fn open(path: &Path) -> Store {
        let key = TextKey::from_encoded("AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8").unwrap();
        Store::open(path, Some(key)).unwrap()
    }

    fn said(side: MeetingSide, start_ms: u64, text: &str) -> MeetingTurn {
        MeetingTurn { side, start_ms, text: text.into(), person: None }
    }

    fn sign_in(path: &Path, account: &str) {
        let connection = Connection::open(path).unwrap();
        connection.execute("INSERT OR REPLACE INTO setting (key, value) VALUES ('library_account', ?1)", params![account]).unwrap();
    }

    #[test]
    fn a_meeting_comes_back_in_the_order_it_was_said() {
        let temp = Temp::new("order");
        let store = open(&temp.0);
        let id = store.start_meeting().unwrap().unwrap();
        // A long sentence is heard after a short one that began later.
        store.add_meeting_turn(id, &said(MeetingSide::Them, 4_000, "Ha, albatta.")).unwrap();
        store.add_meeting_turn(id, &said(MeetingSide::You, 1_000, "Ertaga uchrashamizmi?")).unwrap();
        store.set_meeting_title(id, "  Dushanba\nyig'ilishi ").unwrap();
        store.set_meeting_notes(id, "narx!\n- 2 kun").unwrap();
        assert_eq!(store.meetings(10).unwrap()[0].ended_at_ms, None);
        store.end_meeting(id).unwrap();

        let meeting = store.meeting(id).unwrap().unwrap();
        assert_eq!(meeting.turns.iter().map(|turn| turn.text.as_str()).collect::<Vec<_>>(), ["Ertaga uchrashamizmi?", "Ha, albatta."]);
        assert_eq!((meeting.title.as_str(), meeting.notes.as_str()), ("Dushanba yig'ilishi", "narx!\n- 2 kun"));
        assert!(meeting.ended_at_ms.is_some());
        assert_eq!(store.meetings(10).unwrap()[0].preview, "Ertaga uchrashamizmi? Ha, albatta.");
    }

    #[test]
    fn nothing_said_or_written_is_readable_in_the_file() {
        let temp = Temp::new("sealed");
        let store = open(&temp.0);
        let id = store.start_meeting().unwrap().unwrap();
        store.add_meeting_turn(id, &said(MeetingSide::You, 0, "maxfiy gap")).unwrap();
        store.set_meeting_title(id, "maxfiy nom").unwrap();
        store.set_meeting_notes(id, "maxfiy qayd").unwrap();
        drop(store);
        for suffix in ["", "-wal"] {
            let bytes = std::fs::read(format!("{}{suffix}", temp.0.display())).unwrap_or_default();
            assert!(!bytes.windows(6).any(|window| window == b"maxfiy"));
        }
    }

    #[test]
    fn a_summary_puts_misheard_words_right_and_keeps_what_was_heard() {
        let temp = Temp::new("summary");
        let store = open(&temp.0);
        let id = store.start_meeting().unwrap().unwrap();
        store.add_meeting_turn(id, &said(MeetingSide::You, 0, "Bolalarni guruhi, bolalarnikidan keyin.")).unwrap();
        store.add_meeting_turn(id, &said(MeetingSide::Them, 1_000, "ha, ha, oʻzi shunday")).unwrap();
        let fix = |turn, wrong: &str, right: &str| MeetingFix { turn, wrong: wrong.into(), right: right.into() };
        let fixes = [
            fix(0, "Bolalarni", "Bolalarning"),
            fix(0, "guruhi", "guruhidan"),
            fix(1, "ha", "xa"),
            fix(1, "o", "u"),
            fix(1, "yoʻq soʻz", "bor"),
            fix(9, "ha", "xa"),
        ];
        assert_eq!(store.save_meeting_summary(id, r#"{"title":"maxfiy"}"#, &fixes).unwrap(), 2);
        let meeting = store.meeting(id).unwrap().unwrap();
        assert_eq!(meeting.turns[0].text, "Bolalarning guruhidan, bolalarnikidan keyin.");
        assert_eq!(meeting.turns[1].text, "ha, ha, oʻzi shunday");
        assert_eq!(meeting.summary.as_deref(), Some(r#"{"title":"maxfiy"}"#));

        // Made again: the new one stands, and what was first heard is still what was heard.
        store.save_meeting_summary(id, "{}", &[fix(0, "keyin", "oldin")]).unwrap();
        assert_eq!(store.meeting(id).unwrap().unwrap().summary.as_deref(), Some("{}"));
        let connection = Connection::open(&temp.0).unwrap();
        let (sealed, heard): (String, String) = connection
            .query_row(
                "SELECT s.summary, t.heard FROM meeting_summary s JOIN meeting_turn t ON t.meeting_id = s.meeting_id WHERE t.side = 'you'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(!sealed.contains("{}"));
        let heard = store.sealer.as_deref().unwrap().open(&heard, &meeting.uid, &heard_kind("you", 0));
        assert_eq!(heard.as_deref(), Some("Bolalarni guruhi, bolalarnikidan keyin."));

        store.delete_meeting(id).unwrap();
        let left: i64 = connection.query_row("SELECT count(*) FROM meeting_summary", [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn answers_stay_with_the_meeting_and_go_with_it() {
        let temp = Temp::new("answers");
        let store = open(&temp.0);
        let id = store.start_meeting().unwrap().unwrap();
        for said in ["birinchi", "ikkinchi"] {
            store.add_meeting_answer(id, said).unwrap();
        }
        assert_eq!(store.meeting(id).unwrap().unwrap().answers, ["birinchi", "ikkinchi"]);
        let connection = Connection::open(&temp.0).unwrap();
        let sealed: String = connection.query_row("SELECT said FROM meeting_answer LIMIT 1", [], |row| row.get(0)).unwrap();
        assert!(!sealed.contains("birinchi"));
        store.delete_meeting(id).unwrap();
        store.add_meeting_answer(id, "kech qolgan").unwrap();
        let left: i64 = connection.query_row("SELECT count(*) FROM meeting_answer", [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_meeting_cut_off_by_a_crash_is_closed_at_its_last_words() {
        let temp = Temp::new("crash");
        let store = open(&temp.0);
        let id = store.start_meeting().unwrap().unwrap();
        store.add_meeting_turn(id, &said(MeetingSide::Them, 65_000, "Eshitilyaptimi?")).unwrap();
        drop(store);
        let row = open(&temp.0).meetings(10).unwrap().remove(0);
        assert_eq!(row.ended_at_ms, Some(row.started_at_ms + 65_000));
    }

    #[test]
    fn deleting_takes_everything_and_what_comes_late_is_dropped() {
        let temp = Temp::new("delete");
        let store = open(&temp.0);
        let id = store.start_meeting().unwrap().unwrap();
        store.add_meeting_turn(id, &said(MeetingSide::You, 0, "bir")).unwrap();
        store.delete_meeting(id).unwrap();
        store.add_meeting_turn(id, &said(MeetingSide::You, 1, "ikki")).unwrap();
        assert_eq!(store.meeting(id).unwrap(), None);
        let left: i64 = Connection::open(&temp.0).unwrap().query_row("SELECT count(*) FROM meeting_turn", [], |row| row.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn the_others_are_told_apart_named_and_put_together() {
        let temp = Temp::new("people");
        let store = open(&temp.0);
        let id = store.start_meeting().unwrap().unwrap();
        for (side, start_ms) in [(MeetingSide::Them, 0), (MeetingSide::You, 5_000), (MeetingSide::Them, 5_000), (MeetingSide::Them, 9_000)]
        {
            store.add_meeting_turn(id, &said(side, start_ms, "gap")).unwrap();
        }
        store.set_meeting_people(id, &[(0, 1), (5_000, 2), (9_000, 3)]).unwrap();
        store.name_meeting_person(id, 1, " Zarina  Karimova ").unwrap();
        store.name_meeting_person(id, 3, "Aziz").unwrap();
        assert_eq!(store.meeting(id).unwrap().unwrap().guests, None);
        store.set_meeting_guests(id, r#"["Aziz"]"#).unwrap();
        assert_eq!(store.meeting(id).unwrap().unwrap().guests.as_deref(), Some(r#"["Aziz"]"#));
        let whose = || store.meeting(id).unwrap().unwrap().turns.iter().map(|turn| turn.person).collect::<Vec<_>>();
        let named = || store.meeting(id).unwrap().unwrap().people.iter().map(|one| (one.person, one.name.clone())).collect::<Vec<_>>();
        assert_eq!(whose(), [Some(1), None, Some(2), Some(3)], "the person's own words are nobody else's");
        assert_eq!(named(), [(1, "Zarina Karimova".to_string()), (3, "Aziz".to_string())]);

        store.merge_meeting_people(id, 3, 1).unwrap();
        assert_eq!(whose(), [Some(1), None, Some(2), Some(1)]);
        store.name_meeting_person(id, 1, " ").unwrap();
        assert!(named().is_empty());
        let raw = std::fs::read(&temp.0).unwrap();
        assert!(!raw.windows(6).any(|bytes| bytes == b"Zarina"), "a name is sealed");
    }

    #[test]
    fn a_meeting_from_before_signing_in_goes_to_the_first_account_only() {
        let temp = Temp::new("first-account");
        let store = open(&temp.0);
        let id = store.start_meeting().unwrap().unwrap();
        store.add_meeting_turn(id, &said(MeetingSide::You, 0, "Salom")).unwrap();
        store.adopt_account("first");
        assert_eq!(store.meeting(id).unwrap().map(|meeting| meeting.turns.len()), Some(1));
        store.adopt_account("second");
        assert!(store.meeting(id).unwrap().is_none());
    }

    #[test]
    fn each_account_sees_and_deletes_only_its_own() {
        let temp = Temp::new("accounts");
        let store = open(&temp.0);
        sign_in(&temp.0, "a");
        let of_a = store.start_meeting().unwrap().unwrap();
        sign_in(&temp.0, "b");
        assert!(store.meetings(10).unwrap().is_empty());
        assert_eq!(store.meeting(of_a).unwrap(), None);
        store.delete_meeting(of_a).unwrap();
        store.delete_meetings().unwrap();
        sign_in(&temp.0, "a");
        assert_eq!(store.meetings(10).unwrap().len(), 1);
    }

    #[test]
    fn all_meetings_go_with_everything_in_them() {
        let temp = Temp::new("all");
        let store = open(&temp.0);
        for _ in 0..2 {
            let id = store.start_meeting().unwrap().unwrap();
            store
                .add_meeting_turn(id, &MeetingTurn { side: MeetingSide::Them, start_ms: 0, text: "maxfiy".into(), person: Some(1) })
                .unwrap();
            store.name_meeting_person(id, 1, "Zarina").unwrap();
            store.save_meeting_summary(id, "{}", &[]).unwrap();
            store.add_meeting_answer(id, "{}").unwrap();
        }
        store.delete_meetings().unwrap();
        let connection = store.reader.lock().unwrap();
        for table in ["meeting", "meeting_turn", "meeting_person", "meeting_summary", "meeting_answer"] {
            let left: i64 = connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0)).unwrap();
            assert_eq!(left, 0, "{table}");
        }
    }
}
