//! The local side of the meetings' sync (yozma-cloud's `history::meetings`): which meetings wait to go,
//! and joining those from the account's other computers with what is here, part by part (see
//! yozma-core's `meeting_sync`). Off until the person turns it on; the marks below are kept anyway.

use crate::meetings::{
    ANSWER_KIND, GUESTS_KIND, NOTES_KIND, PEOPLE_AT, SUMMARY_KIND, TITLE_KIND, TURNS_AT, heard_kind, name_kind, turn_kind,
};
use crate::seal::Sealer;
use crate::{MeetingSide, Store, get_setting, now_ms};
use rusqlite::{Connection, OptionalExtension, Params, params};
use std::collections::HashSet;
use yozma_core::meeting_sync::{CopiedAnswer, CopiedTurn, MeetingCopy, MeetingStore, Part, SyncedMeeting};

pub(crate) const MIGRATION: &str = r#"
    -- For Kotib's meetings on the person's other computers, see `meeting_sync.rs`. `*_at` is when that
    -- part last changed (the summary's own `created_at` says it for the summary), `sync_updated` when any
    -- did. `synced`: the backend was given it, or brought it, so a deletion has to go there too.
    ALTER TABLE meeting ADD COLUMN title_at INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE meeting ADD COLUMN notes_at INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE meeting ADD COLUMN guests_at INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE meeting ADD COLUMN turns_at INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE meeting ADD COLUMN people_at INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE meeting ADD COLUMN sync_updated INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE meeting ADD COLUMN sync_sent INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE meeting ADD COLUMN synced INTEGER NOT NULL DEFAULT 0;
    -- The same on every computer. Older answers get one when they first go.
    ALTER TABLE meeting_answer ADD COLUMN uid TEXT;
    -- Deleted meetings, so that they are deleted everywhere and never come back.
    CREATE TABLE meeting_tombstone (
        uid TEXT PRIMARY KEY,
        account TEXT NOT NULL,
        updated_at INTEGER NOT NULL,
        sent INTEGER NOT NULL DEFAULT 0
    );
"#;

fn wanted_key(account: &str) -> String {
    format!("meeting_sync:{account}")
}

fn cursor_key(account: &str) -> String {
    format!("meeting_sync_cursor:{account}")
}

fn at(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

fn int(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Before the meetings that `filter` picks are deleted: those the backend may have are remembered as
/// deleted. `filter` reads the table as `s`.
pub(crate) fn bury<P: Params>(connection: &Connection, filter: &str, values: P) -> rusqlite::Result<()> {
    connection.execute(
        &format!(
            "INSERT INTO meeting_tombstone (uid, account, updated_at, sent)
             SELECT s.uid, COALESCE(s.account, ''), MAX({now}, s.sync_updated + 1), 0 FROM meeting s WHERE s.synced = 1 AND {filter}
             ON CONFLICT (uid) DO UPDATE SET updated_at = excluded.updated_at, sent = 0",
            now = now_ms()
        ),
        values,
    )?;
    Ok(())
}

/// The meeting as it would travel. `None` when the key here does not open it, or while it is recorded.
fn copy_of(connection: &Connection, sealer: &Sealer, id: i64) -> rusqlite::Result<Option<MeetingCopy>> {
    struct Row {
        uid: String,
        started_at: i64,
        ended_at: Option<i64>,
        title: String,
        notes: String,
        guests: Option<String>,
        changed: [i64; 5],
    }
    let row = connection.query_row(
        "SELECT uid, started_at, ended_at, title, notes, guests, title_at, notes_at, guests_at, turns_at, people_at FROM meeting WHERE id = ?1",
        params![id],
        |row| {
            Ok(Row {
                uid: row.get(0)?,
                started_at: row.get(1)?,
                ended_at: row.get(2)?,
                title: row.get(3)?,
                notes: row.get(4)?,
                guests: row.get(5)?,
                changed: [row.get(6)?, row.get(7)?, row.get(8)?, row.get(9)?, row.get(10)?],
            })
        },
    )?;
    let uid = row.uid;
    let (Some(ended_at), Some(title), Some(notes)) =
        (row.ended_at, sealer.open(&row.title, &uid, TITLE_KIND), sealer.open(&row.notes, &uid, NOTES_KIND))
    else {
        return Ok(None);
    };
    let [title_at, notes_at, guests_at, turns_at, people_at] = row.changed.map(at);

    let turns = connection
        .prepare("SELECT side, start_ms, text, person, heard FROM meeting_turn WHERE meeting_id = ?1 ORDER BY start_ms, id")?
        .query_map(params![id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?, row.get(3)?, row.get::<_, Option<String>>(4)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let turn = |(side, start_ms, text, person, heard): (String, i64, String, Option<u32>, Option<String>)| {
        Some(CopiedTurn {
            you: side == MeetingSide::You.as_str(),
            start_ms: at(start_ms),
            text: sealer.open(&text, &uid, &turn_kind(&side, start_ms))?,
            person,
            heard: heard.and_then(|heard| sealer.open(&heard, &uid, &heard_kind(&side, start_ms))),
        })
    };
    let people = connection
        .prepare("SELECT person, name FROM meeting_person WHERE meeting_id = ?1 ORDER BY person")?
        .query_map(params![id], |row| Ok((row.get::<_, u32>(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let summary: Option<(String, i64)> = connection
        .query_row("SELECT summary, created_at FROM meeting_summary WHERE meeting_id = ?1", params![id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let answers = connection
        .prepare("SELECT uid, created_at, said FROM meeting_answer WHERE meeting_id = ?1 AND uid IS NOT NULL ORDER BY created_at, uid")?
        .query_map(params![id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(MeetingCopy {
        started_at: at(row.started_at),
        ended_at: at(ended_at),
        title: Part { at: title_at, value: title },
        notes: Part { at: notes_at, value: notes },
        guests: Part { at: guests_at, value: row.guests.and_then(|guests| sealer.open(&guests, &uid, GUESTS_KIND)) },
        turns: Part { at: turns_at, value: turns.into_iter().filter_map(turn).collect() },
        people: Part {
            at: people_at,
            value: people.into_iter().filter_map(|(person, name)| Some((person, sealer.open(&name, &uid, &name_kind(person))?))).collect(),
        },
        summary: summary.map_or_else(Part::default, |(summary, created_at)| Part {
            at: at(created_at),
            value: sealer.open(&summary, &uid, SUMMARY_KIND),
        }),
        answers: answers
            .into_iter()
            .filter_map(|(id, created_at, said)| {
                Some(CopiedAnswer { id, at: at(created_at), said: sealer.open(&said, &uid, ANSWER_KIND)? })
            })
            .collect(),
    }))
}

/// Answers kept before there was a sync get the id they go by.
fn name_answers(connection: &Connection, id: i64) -> rusqlite::Result<()> {
    let rows: Vec<i64> = connection
        .prepare("SELECT id FROM meeting_answer WHERE meeting_id = ?1 AND uid IS NULL")?
        .query_map(params![id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for row in rows {
        connection.execute("UPDATE meeting_answer SET uid = ?2 WHERE id = ?1", params![row, uuid::Uuid::new_v4().to_string()])?;
    }
    Ok(())
}

/// What joining another computer's copy did: whether it brought something, and whether it lacks something.
#[derive(Default)]
struct Joined {
    /// There was nothing here yet: all of it is taken, also what never changed since it was first kept.
    first: bool,
    took: bool,
    know_more: bool,
}

impl Joined {
    /// Whether `theirs` is to be taken. Changed in the same millisecond, the greater one stays: which one
    /// does not matter, only that every computer settles on the same.
    fn later<T: Ord>(&mut self, ours: &Part<T>, theirs: &Part<T>) -> bool {
        let order = (theirs.at, &theirs.value).cmp(&(ours.at, &ours.value));
        let later = self.first || order.is_gt();
        self.took |= later;
        self.know_more |= order.is_lt();
        later
    }
}

/// `ours` is `None` for a meeting that is only now begun here.
fn join(
    connection: &Connection,
    sealer: &Sealer,
    id: i64,
    uid: &str,
    ours: Option<&MeetingCopy>,
    theirs: &MeetingCopy,
) -> rusqlite::Result<Joined> {
    let mut joined = Joined { first: ours.is_none(), ..Joined::default() };
    let nothing = MeetingCopy::default();
    let ours = ours.unwrap_or(&nothing);
    let one = |column: &str, sealed: Option<String>, changed_at: u64| {
        connection
            .execute(&format!("UPDATE meeting SET {column} = ?2, {column}_at = ?3 WHERE id = ?1"), params![id, sealed, int(changed_at)])
    };
    if joined.later(&ours.title, &theirs.title) {
        one("title", Some(sealer.seal(&theirs.title.value, uid, TITLE_KIND)), theirs.title.at)?;
    }
    if joined.later(&ours.notes, &theirs.notes) {
        one("notes", Some(sealer.seal(&theirs.notes.value, uid, NOTES_KIND)), theirs.notes.at)?;
    }
    if joined.later(&ours.guests, &theirs.guests) {
        one("guests", theirs.guests.value.as_ref().map(|guests| sealer.seal(guests, uid, GUESTS_KIND)), theirs.guests.at)?;
    }
    if joined.later(&ours.turns, &theirs.turns) {
        connection.execute("DELETE FROM meeting_turn WHERE meeting_id = ?1", params![id])?;
        let mut keep = connection
            .prepare("INSERT INTO meeting_turn (meeting_id, side, start_ms, text, person, heard) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
        for turn in &theirs.turns.value {
            let (side, start_ms) = (if turn.you { MeetingSide::You } else { MeetingSide::Them }.as_str(), int(turn.start_ms));
            let text = sealer.seal(&turn.text, uid, &turn_kind(side, start_ms));
            let heard = turn.heard.as_ref().map(|heard| sealer.seal(heard, uid, &heard_kind(side, start_ms)));
            keep.execute(params![id, side, start_ms, text, turn.person, heard])?;
        }
        connection.execute(&format!("UPDATE meeting SET {TURNS_AT} = ?2 WHERE id = ?1"), params![id, int(theirs.turns.at)])?;
    }
    if joined.later(&ours.people, &theirs.people) {
        connection.execute("DELETE FROM meeting_person WHERE meeting_id = ?1", params![id])?;
        for (person, name) in &theirs.people.value {
            connection.execute(
                "INSERT OR REPLACE INTO meeting_person (meeting_id, person, name) VALUES (?1, ?2, ?3)",
                params![id, person, sealer.seal(name, uid, &name_kind(*person))],
            )?;
        }
        connection.execute(&format!("UPDATE meeting SET {PEOPLE_AT} = ?2 WHERE id = ?1"), params![id, int(theirs.people.at)])?;
    }
    if joined.later(&ours.summary, &theirs.summary)
        && let Some(summary) = &theirs.summary.value
    {
        connection.execute(
            "INSERT OR REPLACE INTO meeting_summary (meeting_id, summary, created_at) VALUES (?1, ?2, ?3)",
            params![id, sealer.seal(summary, uid, SUMMARY_KIND), int(theirs.summary.at)],
        )?;
    }
    let here: HashSet<&str> = ours.answers.iter().map(|answer| answer.id.as_str()).collect();
    let there: HashSet<&str> = theirs.answers.iter().map(|answer| answer.id.as_str()).collect();
    joined.know_more |= !here.is_subset(&there);
    for answer in theirs.answers.iter().filter(|answer| !here.contains(answer.id.as_str())) {
        connection.execute(
            "INSERT INTO meeting_answer (meeting_id, said, created_at, uid) VALUES (?1, ?2, ?3, ?4)",
            params![id, sealer.seal(&answer.said, uid, ANSWER_KIND), int(answer.at), answer.id],
        )?;
        joined.took = true;
    }
    Ok(joined)
}

/// One meeting from another computer. Whether it changed anything here.
fn apply(connection: &Connection, sealer: &Sealer, account: &str, item: &SyncedMeeting) -> rusqlite::Result<bool> {
    let updated_at = int(item.updated_at);
    let here: Option<(i64, bool, Option<String>)> = connection
        .query_row("SELECT id, ended_at IS NOT NULL, account FROM meeting WHERE uid = ?1", params![item.id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()?;
    let Some(theirs) = &item.meeting else {
        connection.execute(
            "INSERT INTO meeting_tombstone (uid, account, updated_at, sent) VALUES (?1, ?2, ?3, 1)
             ON CONFLICT (uid) DO UPDATE SET updated_at = MAX(updated_at, excluded.updated_at), sent = 1",
            params![item.id, account, updated_at],
        )?;
        return Ok(connection.execute("DELETE FROM meeting WHERE uid = ?1 AND account = ?2", params![item.id, account])? > 0);
    };
    // Deleted here, and changed on a computer that did not know: it is told again.
    let again = connection.execute(
        "UPDATE meeting_tombstone SET updated_at = MAX(?2, ?3 + 1), sent = 0 WHERE uid = ?1",
        params![item.id, int(now_ms()), updated_at],
    )?;
    if again > 0 {
        return Ok(false);
    }
    let Some((id, ended, whose)) = here else {
        connection.execute(
            "INSERT INTO meeting (uid, title, notes, started_at, ended_at, account, sync_updated, sync_sent, synced)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, 1)",
            params![
                item.id,
                sealer.seal("", &item.id, TITLE_KIND),
                sealer.seal("", &item.id, NOTES_KIND),
                int(theirs.started_at),
                int(theirs.ended_at),
                account,
                updated_at
            ],
        )?;
        join(connection, sealer, connection.last_insert_rowid(), &item.id, None, theirs)?;
        return Ok(true);
    };
    if !ended || whose.as_deref() != Some(account) {
        return Ok(false);
    }
    name_answers(connection, id)?;
    let Some(ours) = copy_of(connection, sealer, id)? else { return Ok(false) };
    let joined = join(connection, sealer, id, &item.id, Some(&ours), theirs)?;
    if joined.know_more {
        connection.execute(
            "UPDATE meeting SET sync_updated = MAX(?2, ?3 + 1, sync_updated), sync_sent = 0, synced = 1 WHERE id = ?1",
            params![id, int(now_ms()), updated_at],
        )?;
    } else {
        connection.execute(
            "UPDATE meeting SET sync_updated = MAX(?2, sync_updated), sync_sent = 1, synced = 1 WHERE id = ?1",
            params![id, updated_at],
        )?;
    }
    Ok(joined.took)
}

impl Store {
    fn note_setting(&self, key: &str, value: &str) {
        let kept = self
            .reader
            .lock()
            .unwrap()
            .execute("INSERT INTO setting (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", params![key, value]);
        if let Err(error) = kept {
            log::error!("could not keep where the meetings' sync stands: {error}");
        }
    }
}

impl MeetingStore for Store {
    fn meetings_synced(&self, account: &str) -> Option<bool> {
        get_setting(&self.reader.lock().unwrap(), &wanted_key(account)).ok().flatten().map(|value| value == "on")
    }

    fn set_meetings_synced(&self, account: &str, on: bool) {
        self.note_setting(&wanted_key(account), if on { "on" } else { "off" });
    }

    fn meeting_cursor(&self, account: &str) -> u64 {
        get_setting(&self.reader.lock().unwrap(), &cursor_key(account)).ok().flatten().and_then(|value| value.parse().ok()).unwrap_or(0)
    }

    fn set_meeting_cursor(&self, account: &str, cursor: u64) {
        self.note_setting(&cursor_key(account), &cursor.to_string());
    }

    fn pending_meetings(&self, account: &str, limit: usize) -> Vec<SyncedMeeting> {
        let Some(sealer) = self.sealer.as_deref() else { return Vec::new() };
        let connection = self.reader.lock().unwrap();
        let pending = || -> rusqlite::Result<Vec<SyncedMeeting>> {
            let limit = i64::try_from(limit).unwrap_or(i64::MAX);
            let mut items: Vec<SyncedMeeting> = connection
                .prepare("SELECT uid, updated_at FROM meeting_tombstone WHERE account = ?1 AND sent = 0 ORDER BY updated_at LIMIT ?2")?
                .query_map(params![account, limit], |row| {
                    Ok(SyncedMeeting { id: row.get(0)?, updated_at: at(row.get(1)?), meeting: None })
                })?
                .collect::<rusqlite::Result<_>>()?;
            let waiting: Vec<i64> = connection
                .prepare("SELECT id FROM meeting WHERE account = ?1 AND ended_at IS NOT NULL AND sync_sent = 0 ORDER BY started_at DESC LIMIT ?2")?
                .query_map(params![account, limit - i64::try_from(items.len()).unwrap_or(limit)], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in waiting {
                name_answers(&connection, id)?;
                let Some(meeting) = copy_of(&connection, sealer, id)? else {
                    // The key here does not open it, and never will: it has nothing to send.
                    connection.execute("UPDATE meeting SET sync_sent = 1 WHERE id = ?1", params![id])?;
                    continue;
                };
                // Given out from here on, so a deletion has to follow it, whatever becomes of this round.
                let (uid, updated_at) = connection.query_row(
                    "UPDATE meeting SET synced = 1, sync_updated = CASE sync_updated WHEN 0 THEN ?2 ELSE sync_updated END WHERE id = ?1
                     RETURNING uid, sync_updated",
                    params![id, int(now_ms())],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                items.push(SyncedMeeting { id: uid, updated_at: at(updated_at), meeting: Some(meeting) });
            }
            Ok(items)
        };
        pending().unwrap_or_else(|error| {
            log::error!("could not read the meetings waiting to sync: {error}");
            Vec::new()
        })
    }

    fn mark_meetings_sent(&self, items: &[SyncedMeeting]) {
        let connection = self.reader.lock().unwrap();
        for item in items {
            let sent = if item.meeting.is_some() {
                "UPDATE meeting SET sync_sent = 1 WHERE uid = ?1 AND sync_updated = ?2"
            } else {
                "UPDATE meeting_tombstone SET sent = 1 WHERE uid = ?1 AND updated_at = ?2"
            };
            if let Err(error) = connection.execute(sent, params![item.id, int(item.updated_at)]) {
                log::error!("could not note a synced meeting: {error}");
            }
        }
    }

    fn apply_meetings(&self, account: &str, items: &[SyncedMeeting]) -> Result<usize, String> {
        let sealer = self.sealer.as_deref().ok_or("there is no key to keep the text with")?;
        let mut connection = self.reader.lock().unwrap();
        let transaction = connection.transaction().map_err(|error| error.to_string())?;
        let mut changed = 0;
        for item in items {
            changed += usize::from(apply(&transaction, sealer, account, item).map_err(|error| error.to_string())?);
        }
        transaction.commit().map_err(|error| error.to_string())?;
        Ok(changed)
    }

    fn send_meetings_again(&self, account: &str) {
        self.set_meeting_cursor(account, 0);
        let connection = self.reader.lock().unwrap();
        for again in ["UPDATE meeting SET sync_sent = 0 WHERE account = ?1", "UPDATE meeting_tombstone SET sent = 0 WHERE account = ?1"] {
            if let Err(error) = connection.execute(again, params![account]) {
                log::error!("could not have the meetings sent again: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MeetingFix, MeetingTurn, TextKey};
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use yozma_core::library::LibraryStore;

    /// One computer of the account: its own file, and its own key to seal with.
    struct Computer {
        store: Store,
        path: PathBuf,
    }

    impl Computer {
        fn new(test: &str, name: &str, key: u8) -> Self {
            let path = std::env::temp_dir().join(format!("yozma-meeting-sync-{test}-{name}-{}.db", std::process::id()));
            clean(&path);
            let store = Store::open(&path, Some(TextKey::from_bytes([key; 32]))).unwrap();
            store.adopt_account("acct");
            Self { store, path }
        }

        fn record(&self, said: &[&str]) -> i64 {
            let id = self.store.start_meeting().unwrap().unwrap();
            for (index, text) in said.iter().enumerate() {
                let side = if index % 2 == 0 { MeetingSide::You } else { MeetingSide::Them };
                self.store
                    .add_meeting_turn(id, &MeetingTurn { side, start_ms: index as u64 * 1_000, text: (*text).into(), person: None })
                    .unwrap();
            }
            self.store.end_meeting(id).unwrap();
            id
        }

        /// By uid, as it would travel.
        fn all(&self) -> BTreeMap<String, MeetingCopy> {
            let connection = self.store.reader.lock().unwrap();
            let rows: Vec<(i64, String)> = connection
                .prepare("SELECT id, uid FROM meeting")
                .unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            rows.into_iter()
                .map(|(id, uid)| (uid, copy_of(&connection, self.store.sealer.as_deref().unwrap(), id).unwrap().unwrap()))
                .collect()
        }

        fn only(&self) -> i64 {
            let ids = self.store.meeting_ids(10).unwrap();
            assert_eq!(ids.len(), 1);
            ids[0]
        }
    }

    fn clean(path: &std::path::Path) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    impl Drop for Computer {
        fn drop(&mut self) {
            clean(&self.path);
        }
    }

    /// The backend: the latest of each, by the order it came in.
    #[derive(Default)]
    struct Backend {
        items: BTreeMap<String, (u64, SyncedMeeting)>,
        rev: u64,
    }

    impl Backend {
        /// As yozma-cloud does it: takes in first, then sends. Whether anything moved.
        fn round(&mut self, computer: &Computer) -> bool {
            let store = &computer.store;
            let since = store.meeting_cursor("acct");
            let mut page: Vec<_> = self.items.values().filter(|(rev, _)| *rev > since).cloned().collect();
            page.sort_by_key(|(rev, _)| *rev);
            let news: Vec<SyncedMeeting> = page.iter().map(|(_, item)| item.clone()).collect();
            let took = store.apply_meetings("acct", &news).unwrap();
            if let Some((rev, _)) = page.last() {
                store.set_meeting_cursor("acct", *rev);
            }
            let pending = store.pending_meetings("acct", 50);
            for item in &pending {
                if self.items.get(&item.id).is_none_or(|(_, kept)| item.updated_at > kept.updated_at) {
                    self.rev += 1;
                    self.items.insert(item.id.clone(), (self.rev, item.clone()));
                }
            }
            store.mark_meetings_sent(&pending);
            took + pending.len() > 0
        }

        fn settle(&mut self, computers: &[&Computer]) {
            for _ in 0..20 {
                let moved = computers.iter().map(|computer| self.round(computer)).collect::<Vec<_>>();
                if !moved.contains(&true) {
                    return;
                }
            }
            panic!("they never come to rest");
        }
    }

    #[test]
    fn a_whole_meeting_reaches_another_computer_as_it_is() {
        let (a, b) = (Computer::new("whole", "a", 1), Computer::new("whole", "b", 2));
        let id = a.record(&["Dilşot keldimi?", "Ha, keldi.", "Yaxşi."]);
        a.store.set_meeting_title(id, "Juma yiğilişi").unwrap();
        a.store.set_meeting_notes(id, "Pulni söraş\n- şanba").unwrap();
        a.store.set_meeting_guests(id, r#"["Aziz"]"#).unwrap();
        a.store.set_meeting_people(id, &[(1_000, 2)]).unwrap();
        a.store.name_meeting_person(id, 2, "Şahnoza").unwrap();
        let fix = MeetingFix { turn: 0, wrong: "Dilşot".into(), right: "Dilşod".into() };
        a.store.save_meeting_summary(id, r#"{"tldr":"Keldi"}"#, &[fix]).unwrap();
        a.store.add_meeting_answer(id, r#"{"answer":"Ha"}"#).unwrap();

        let mut backend = Backend::default();
        backend.settle(&[&a, &b]);
        assert_eq!(a.all(), b.all());
        let (ours, theirs) = (a.store.meeting(id).unwrap().unwrap(), b.store.meeting(b.only()).unwrap().unwrap());
        assert_eq!(crate::Meeting { id: 0, ..ours }, crate::Meeting { id: 0, ..theirs.clone() });
        assert_eq!(theirs.turns[0].text, "Dilşod keldimi?");
        assert_eq!(b.all().values().next().unwrap().turns.value[0].heard.as_deref(), Some("Dilşot keldimi?"));
        // It is not sent back, and nothing goes twice.
        assert!(b.store.pending_meetings("acct", 10).is_empty());
        assert!(a.store.pending_meetings("acct", 10).is_empty());
    }

    #[test]
    fn what_was_changed_on_two_computers_at_once_is_kept_from_both() {
        let (a, b) = (Computer::new("both", "a", 1), Computer::new("both", "b", 2));
        let id = a.record(&["Salom", "Salom"]);
        let mut backend = Backend::default();
        backend.settle(&[&a, &b]);
        a.store.set_meeting_notes(id, "A yozdi").unwrap();
        a.store.add_meeting_answer(id, "a").unwrap();
        b.store.set_meeting_title(b.only(), "B nomladi").unwrap();
        b.store.add_meeting_answer(b.only(), "b").unwrap();
        backend.settle(&[&a, &b]);
        assert_eq!(a.all(), b.all());
        let meeting = a.store.meeting(id).unwrap().unwrap();
        assert_eq!((meeting.title.as_str(), meeting.notes.as_str()), ("B nomladi", "A yozdi"));
        assert_eq!(meeting.answers.len(), 2);
        // Of the same part, the later one stays, also when this computer's clock is behind.
        b.store.set_meeting_notes(b.only(), "B keyin yozdi").unwrap();
        backend.settle(&[&a, &b]);
        assert_eq!(a.store.meeting(id).unwrap().unwrap().notes, "B keyin yozdi");
        a.store.reader.lock().unwrap().execute("UPDATE meeting SET notes_at = notes_at + 9000000", []).unwrap();
        a.store.set_meeting_notes(id, "A eng oxirida").unwrap();
        backend.settle(&[&a, &b]);
        b.store.set_meeting_notes(b.only(), "B undan ham keyin").unwrap();
        backend.settle(&[&a, &b]);
        assert_eq!(a.store.meeting(id).unwrap().unwrap().notes, "B undan ham keyin");
    }

    #[test]
    fn a_deleted_meeting_goes_everywhere_and_never_comes_back() {
        let (a, b) = (Computer::new("deleted", "a", 1), Computer::new("deleted", "b", 2));
        let id = a.record(&["Sir gap"]);
        let mut backend = Backend::default();
        backend.settle(&[&a, &b]);
        // Changed there, not knowing it is deleted here.
        a.store.delete_meeting(id).unwrap();
        b.store.set_meeting_notes(b.only(), "Muhim").unwrap();
        backend.round(&b);
        backend.settle(&[&a, &b]);
        assert!(a.all().is_empty() && b.all().is_empty());
        assert!(backend.items.values().all(|(_, item)| item.meeting.is_none()));

        // Deleted while it was on its way for the first time.
        let id = a.record(&["Yana bir gap"]);
        let on_its_way = a.store.pending_meetings("acct", 10);
        a.store.delete_meeting(id).unwrap();
        a.store.mark_meetings_sent(&on_its_way);
        assert_eq!(a.store.pending_meetings("acct", 10).iter().map(|item| item.meeting.is_none()).collect::<Vec<_>>(), [true]);
        // One that never went leaves nothing behind.
        let id = a.record(&["Hech qayerga bormagan"]);
        a.store.delete_meeting(id).unwrap();
        assert_eq!(a.store.pending_meetings("acct", 10).len(), 1);
    }

    #[test]
    fn a_meeting_goes_when_it_is_over_and_again_when_it_changed_on_the_way() {
        let a = Computer::new("over", "a", 1);
        let id = a.store.start_meeting().unwrap().unwrap();
        a.store.set_meeting_notes(id, "Yozilyapti").unwrap();
        assert!(a.store.pending_meetings("acct", 10).is_empty(), "still being recorded");
        a.store.end_meeting(id).unwrap();
        let sent = a.store.pending_meetings("acct", 10);
        assert_eq!(sent.len(), 1);
        a.store.set_meeting_notes(id, "Yana").unwrap();
        a.store.mark_meetings_sent(&sent);
        let again = a.store.pending_meetings("acct", 10);
        assert_eq!(again[0].meeting.as_ref().unwrap().notes.value, "Yana");
        a.store.mark_meetings_sent(&again);
        assert!(a.store.pending_meetings("acct", 10).is_empty());
        // The backend lost everything: from the beginning.
        a.store.set_meeting_cursor("acct", 7);
        a.store.send_meetings_again("acct");
        assert_eq!((a.store.meeting_cursor("acct"), a.store.pending_meetings("acct", 10).len()), (0, 1));
    }

    #[test]
    fn meetings_from_before_the_sync_go_too_and_another_accounts_do_not() {
        let (a, b) = (Computer::new("before", "a", 1), Computer::new("before", "b", 2));
        let id = a.record(&["Eski gap"]);
        a.store.add_meeting_answer(id, "eski").unwrap();
        a.store
            .reader
            .lock()
            .unwrap()
            .execute_batch("UPDATE meeting SET turns_at = 0, sync_updated = 0; UPDATE meeting_answer SET uid = NULL;")
            .unwrap();
        assert!(a.store.pending_meetings("someone-else", 10).is_empty());
        let mut backend = Backend::default();
        backend.settle(&[&a, &b]);
        assert_eq!(a.all(), b.all());
        assert_eq!(b.store.meeting(b.only()).unwrap().unwrap().answers, ["eski"]);
        assert_eq!(
            b.store.apply_meetings(
                "someone-else",
                &[SyncedMeeting { id: b.all().keys().next().unwrap().clone(), updated_at: u64::MAX / 4, meeting: None }]
            ),
            Ok(0)
        );
        assert_eq!(b.all().len(), 1, "another account cannot delete it");
        assert_eq!((a.store.meetings_synced("acct"), a.store.meetings_synced("other")), (None, None));
        a.store.set_meetings_synced("acct", true);
        assert_eq!((a.store.meetings_synced("acct"), a.store.meetings_synced("other")), (Some(true), None));
    }

    #[test]
    fn three_computers_end_up_the_same_whatever_happened_where() {
        for seed in 1..=12_u64 {
            let computers = [1, 2, 3].map(|key| Computer::new("any", &format!("{seed}-{key}"), key));
            let mut backend = Backend::default();
            let mut state = seed * 7_919;
            let mut roll = |sides: u64| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (state >> 33) % sides
            };
            for step in 0..60 {
                let computer = &computers[roll(3) as usize];
                let ids = computer.store.meeting_ids(50).unwrap();
                if ids.is_empty() || roll(8) == 0 {
                    computer.record(&["bir", "ikki", "uç"][..1 + roll(3) as usize]);
                    continue;
                }
                let id = ids[roll(ids.len() as u64) as usize];
                let word = format!("{step}");
                match roll(10) {
                    0 => computer.store.set_meeting_title(id, &word).unwrap(),
                    1 => computer.store.set_meeting_notes(id, &word).unwrap(),
                    2 => computer.store.add_meeting_answer(id, &word).unwrap(),
                    3 => computer.store.set_meeting_people(id, &[(1_000, 1 + roll(3) as u32)]).unwrap(),
                    4 => computer.store.name_meeting_person(id, 1 + roll(3) as u32, &word).unwrap(),
                    5 => computer.store.merge_meeting_people(id, 1 + roll(3) as u32, 1).unwrap(),
                    6 => drop(computer.store.save_meeting_summary(id, &word, &[]).unwrap()),
                    7 if roll(3) == 0 => computer.store.delete_meeting(id).unwrap(),
                    _ => drop(backend.round(computer)),
                }
            }
            backend.settle(&[&computers[0], &computers[1], &computers[2]]);
            let [a, b, c] = [&computers[0], &computers[1], &computers[2]].map(Computer::all);
            assert_eq!(a, b, "seed {seed}");
            assert_eq!(b, c, "seed {seed}");
            let kept =
                backend.items.values().filter_map(|(_, item)| Some((item.id.clone(), item.meeting.clone()?))).collect::<BTreeMap<_, _>>();
            assert_eq!(kept, a, "seed {seed}");
        }
    }
}
