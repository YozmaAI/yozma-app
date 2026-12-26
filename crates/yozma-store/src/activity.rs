//! How the app is used, as numbers and nothing else: how many times each thing on a short list
//! happened on a day. Never what was said, nor the name of a program, a file or a meeting. Each day's
//! running total goes to the account now and then; turned off in the settings, nothing is counted.

use crate::{Store, StoreError, get_setting, now_ms};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::BTreeMap;

/// "off" stops the counting, and what was not sent yet is forgotten.
pub const USAGE_COUNTS_SETTING: &str = "usage_counts";

pub(crate) const MIGRATION: &str = r#"
    -- How many times something happened on a day, and how much of that the account knows
    -- (`activity.rs`). Counted for whoever the lists here belong to; before anyone signed in, for nobody.
    CREATE TABLE activity (
        account TEXT NOT NULL,
        day TEXT NOT NULL,
        name TEXT NOT NULL,
        count INTEGER NOT NULL,
        sent INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (account, day, name)
    );
"#;

const DAY_MS: i64 = 24 * 60 * 60 * 1_000;
/// The service's days are Tashkent's, wherever the computer is.
const TASHKENT_MS: i64 = 5 * 60 * 60 * 1_000;
const KEEP_DAYS: i64 = 30;
/// The most the backend takes in one request.
const DAYS_AT_ONCE: usize = 14;
const NAMES_A_DAY: usize = 60;
const NAME_CHARS: std::ops::RangeInclusive<usize> = 2..=40;

/// Each name's total for the day, of those the account does not know yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityDay {
    pub day: String,
    pub counts: BTreeMap<String, u64>,
}

/// YYYY-MM-DD in Tashkent. The civil-from-days algorithm of Howard Hinnant.
fn day_of(at_ms: i64) -> String {
    let days = (at_ms + TASHKENT_MS).div_euclid(DAY_MS) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn is_name(name: &str) -> bool {
    NAME_CHARS.contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_.".contains(&byte))
}

fn is_on(connection: &Connection) -> rusqlite::Result<bool> {
    Ok(get_setting(connection, USAGE_COUNTS_SETTING)?.as_deref() != Some("off"))
}

/// One more of `name`, on the day `at_ms` falls on.
pub(crate) fn count(connection: &Connection, name: &str, at_ms: i64) -> rusqlite::Result<()> {
    if !is_name(name) || !is_on(connection)? {
        return Ok(());
    }
    let day = day_of(at_ms);
    let first_of_the_day =
        connection.query_row("SELECT 1 FROM activity WHERE day = ?1 LIMIT 1", params![day], |_| Ok(())).optional()?.is_none();
    if first_of_the_day {
        connection.execute("DELETE FROM activity WHERE day < ?1", params![day_of(at_ms - KEEP_DAYS * DAY_MS)])?;
    }
    connection.execute(
        "INSERT INTO activity (account, day, name, count) VALUES (COALESCE((SELECT value FROM setting WHERE key = 'library_account'), ''), ?1, ?2, 1)
         ON CONFLICT (account, day, name) DO UPDATE SET count = count + 1",
        params![day, name],
    )?;
    Ok(())
}

/// What the account knows stays as it is, so that turning it on again the same day goes on from there.
pub(crate) fn forget_unsent(connection: &Connection) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM activity WHERE sent = 0", [])?;
    connection.execute("UPDATE activity SET count = sent WHERE count > sent", [])?;
    Ok(())
}

/// What was counted before anyone had signed in here belongs to the first who does.
fn adopt(connection: &mut Connection, account: &str) -> rusqlite::Result<()> {
    let transaction = connection.transaction()?;
    transaction.execute(
        "INSERT INTO activity (account, day, name, count) SELECT ?1, day, name, count FROM activity WHERE account = ''
         ON CONFLICT (account, day, name) DO UPDATE SET count = count + excluded.count",
        params![account],
    )?;
    transaction.execute("DELETE FROM activity WHERE account = ''", [])?;
    transaction.commit()
}

fn pending(connection: &mut Connection, account: &str) -> rusqlite::Result<Vec<ActivityDay>> {
    if !is_on(connection)? {
        return Ok(Vec::new());
    }
    adopt(connection, account)?;
    let mut statement =
        connection.prepare("SELECT day, name, count FROM activity WHERE account = ?1 AND count > sent ORDER BY day, name")?;
    let rows = statement.query_map(params![account], |row| Ok((row.get::<_, String>(0)?, row.get(1)?, row.get::<_, i64>(2)?)))?;
    let mut days: Vec<ActivityDay> = Vec::new();
    for row in rows {
        let (day, name, count) = row?;
        if days.last().is_none_or(|last| last.day != day) {
            if days.len() == DAYS_AT_ONCE {
                break;
            }
            days.push(ActivityDay { day, counts: BTreeMap::new() });
        }
        if let Some(last) = days.last_mut().filter(|last| last.counts.len() < NAMES_A_DAY) {
            last.counts.insert(name, count.max(0) as u64);
        }
    }
    Ok(days)
}

fn mark_sent(connection: &mut Connection, account: &str, days: &[ActivityDay]) -> rusqlite::Result<()> {
    let transaction = connection.transaction()?;
    for ActivityDay { day, counts } in days {
        for (name, count) in counts {
            // As many as were sent: what was counted meanwhile still waits.
            transaction.execute(
                "UPDATE activity SET sent = ?4, count = MAX(count, ?4) WHERE account = ?1 AND day = ?2 AND name = ?3",
                params![account, day, name, *count as i64],
            )?;
        }
    }
    transaction.commit()
}

impl Store {
    /// Costs the caller nothing: the counting happens on the database's own thread.
    pub fn count_use(&self, name: impl Into<String>) {
        let _ = self.writes.send(crate::Command::Count(name.into(), now_ms() as i64));
    }

    pub fn activity_waits(&self) -> Result<bool, StoreError> {
        self.flush();
        let reader = self.reader.lock().unwrap();
        Ok(is_on(&reader)? && reader.query_row("SELECT EXISTS (SELECT 1 FROM activity WHERE count > sent)", [], |row| row.get(0))?)
    }

    /// What `account` has not been told yet, as much as one request may carry.
    pub fn pending_activity(&self, account: &str) -> Result<Vec<ActivityDay>, StoreError> {
        self.flush();
        Ok(pending(&mut self.reader.lock().unwrap(), account)?)
    }

    pub fn mark_activity_sent(&self, account: &str, days: &[ActivityDay]) -> Result<(), StoreError> {
        Ok(mark_sent(&mut self.reader.lock().unwrap(), account, days)?)
    }

    /// The account is gone, and its numbers with it.
    pub fn forget_activity(&self) -> Result<(), StoreError> {
        self.flush();
        self.reader.lock().unwrap().execute("DELETE FROM activity", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOON: i64 = 1_798_268_400_000; // 2026-12-26 12:00 in Tashkent

    fn database() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch("CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL)").unwrap();
        connection.execute_batch(MIGRATION).unwrap();
        connection
    }

    fn set(connection: &Connection, key: &str, value: &str) {
        connection.execute("INSERT OR REPLACE INTO setting (key, value) VALUES (?1, ?2)", params![key, value]).unwrap();
    }

    fn day(day: &str, counts: &[(&str, u64)]) -> ActivityDay {
        ActivityDay { day: day.into(), counts: counts.iter().map(|(name, count)| ((*name).to_string(), *count)).collect() }
    }

    #[test]
    fn a_day_begins_at_midnight_in_tashkent() {
        assert_eq!(day_of(NOON), "2026-12-26");
        assert_eq!(day_of(NOON + 12 * 3_600_000 - 1), "2026-12-26");
        assert_eq!(day_of(NOON + 12 * 3_600_000), "2026-12-27");
        assert_eq!(day_of(0), "1970-01-01");
        assert_eq!(day_of(1_709_164_800_000), "2024-02-29");
    }

    #[test]
    fn each_name_has_its_total_for_the_day() {
        let mut connection = database();
        for (name, at) in [("open", NOON), ("dictation.ok", NOON), ("dictation.ok", NOON + 1), ("dictation.ok", NOON + 12 * 3_600_000)] {
            count(&connection, name, at).unwrap();
        }
        let expected = [day("2026-12-26", &[("dictation.ok", 2), ("open", 1)]), day("2026-12-27", &[("dictation.ok", 1)])];
        assert_eq!(pending(&mut connection, "a").unwrap(), expected);
    }

    #[test]
    fn what_is_sent_does_not_go_again_and_what_comes_after_goes_as_the_days_total() {
        let mut connection = database();
        count(&connection, "hub", NOON).unwrap();
        let first = pending(&mut connection, "a").unwrap();
        // Counted while the first was on its way.
        set(&connection, "library_account", "a");
        count(&connection, "hub", NOON).unwrap();
        mark_sent(&mut connection, "a", &first).unwrap();
        let second = pending(&mut connection, "a").unwrap();
        assert_eq!(second, [day("2026-12-26", &[("hub", 2)])]);
        mark_sent(&mut connection, "a", &second).unwrap();
        assert_eq!(pending(&mut connection, "a").unwrap(), []);
    }

    #[test]
    fn nobody_is_told_of_what_another_account_did() {
        let mut connection = database();
        count(&connection, "setup.sign_in", NOON).unwrap();
        set(&connection, "library_account", "a");
        count(&connection, "hub", NOON).unwrap();
        assert_eq!(pending(&mut connection, "b").unwrap(), [day("2026-12-26", &[("setup.sign_in", 1)])], "before anyone signed in");
        assert_eq!(pending(&mut connection, "a").unwrap(), [day("2026-12-26", &[("hub", 1)])]);
    }

    #[test]
    fn turned_off_nothing_is_counted_or_sent_and_the_unsent_is_gone() {
        let mut connection = database();
        set(&connection, "library_account", "a");
        count(&connection, "hub", NOON).unwrap();
        let sent = pending(&mut connection, "a").unwrap();
        mark_sent(&mut connection, "a", &sent).unwrap();
        count(&connection, "hub", NOON).unwrap();
        count(&connection, "page.notes", NOON).unwrap();
        set(&connection, USAGE_COUNTS_SETTING, "off");
        forget_unsent(&connection).unwrap();
        count(&connection, "hub", NOON).unwrap();
        assert_eq!(pending(&mut connection, "a").unwrap(), []);

        set(&connection, USAGE_COUNTS_SETTING, "on");
        assert_eq!(pending(&mut connection, "a").unwrap(), [], "nothing of the time before comes back");
        count(&connection, "hub", NOON).unwrap();
        assert_eq!(pending(&mut connection, "a").unwrap(), [day("2026-12-26", &[("hub", 2)])], "the day's total goes on");
    }

    #[test]
    fn a_request_never_carries_more_than_the_backend_takes_and_the_rest_waits() {
        let mut connection = database();
        for name in 0..70 {
            count(&connection, &format!("page.n{name:02}"), NOON).unwrap();
        }
        for back in 1..20 {
            count(&connection, "open", NOON - back * DAY_MS).unwrap();
        }
        let first = pending(&mut connection, "a").unwrap();
        assert_eq!(first.len(), 14);
        mark_sent(&mut connection, "a", &first).unwrap();
        let second = pending(&mut connection, "a").unwrap();
        assert_eq!((second.len(), second.last().unwrap().counts.len()), (6, 60));
        mark_sent(&mut connection, "a", &second).unwrap();
        assert_eq!(pending(&mut connection, "a").unwrap()[0].counts.len(), 10);
    }

    #[test]
    fn a_month_later_a_day_is_forgotten() {
        let mut connection = database();
        count(&connection, "open", NOON - 31 * DAY_MS).unwrap();
        count(&connection, "open", NOON - 30 * DAY_MS).unwrap();
        count(&connection, "open", NOON).unwrap();
        let days: Vec<_> = pending(&mut connection, "a").unwrap().into_iter().map(|one| one.day).collect();
        assert_eq!(days, ["2026-11-26", "2026-12-26"]);
    }

    #[test]
    fn only_a_plain_name_is_counted() {
        let mut connection = database();
        for name in ["", "x", "Hub", "page/notes", "secret meeting", "ўзбек", &"a".repeat(41)] {
            count(&connection, name, NOON).unwrap();
        }
        assert_eq!(pending(&mut connection, "a").unwrap(), []);
    }
}
