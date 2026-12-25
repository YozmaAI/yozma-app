//! Kotib's calendars: read from the links the person gave, on this computer, and kept in memory
//! only. They say what meeting comes next, and what the one being recorded is called. Nothing of
//! them goes to Yozma's server.
//!
//! What counts as a meeting to remind of, and when, follows OpenWhispr (MIT, see NOTICE.md).

use reqwest::StatusCode;
use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tokio::runtime::Handle;
use yozma_calendar::Event;
use yozma_store::{CalendarLink, Store, StoreError, now_ms};

pub const MOST_LINKS: usize = 5;
/// The setting for being reminded of a meeting. On unless turned off.
pub const REMIND_SETTING: &str = "kotib_remind";

const MINUTE_MS: u64 = 60_000;
/// As far ahead as the Kotib page looks.
const AHEAD_MS: u64 = 7 * 24 * 60 * MINUTE_MS;
const READ_EVERY: Duration = Duration::from_secs(15 * 60);
/// Someone looks at the page: read again when it is older than this.
const FRESH: Duration = Duration::from_secs(2 * 60);
/// The longest wait between two looks, so that a computer that slept catches up.
const LOOK_EVERY: Duration = Duration::from_secs(20);
const REMIND_BEFORE_MS: u64 = MINUTE_MS;
/// Later than this the person is in the meeting, or is not coming.
const REMIND_UNTIL_MS: u64 = 2 * MINUTE_MS;
/// A recording that begins this long before a meeting is of that meeting.
const EARLY_MS: u64 = 15 * MINUTE_MS;
const TIMEOUT: Duration = Duration::from_secs(30);
/// Years of a busy calendar are a few megabytes.
const MOST_BYTES: usize = 25_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarProblem {
    BadLink,
    /// No internet, or the calendar's server does not answer.
    Offline,
    /// The server answers that there is no such calendar, or not for this link any more.
    Gone,
    NotACalendar,
    Full,
    Known,
    Failed,
}

impl CalendarProblem {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BadLink => "bad_link",
            Self::Offline => "offline",
            Self::Gone => "gone",
            Self::NotACalendar => "not_calendar",
            Self::Full => "full",
            Self::Known => "known",
            Self::Failed => "failed",
        }
    }
}

/// A calendar as the Kotib page lists it. The link itself is not shown again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarRow {
    pub id: i64,
    pub name: String,
    pub host: String,
    pub problem: Option<CalendarProblem>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CalendarState {
    pub links: Vec<CalendarRow>,
    /// From those going on now to a week ahead.
    pub events: Vec<Event>,
    pub reading: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CalendarNews {
    /// There is something new to show.
    Changed,
    /// This meeting begins within a minute.
    Soon(Event),
    /// The one last told about has begun a while ago.
    Passed,
}

#[derive(Default)]
struct Read {
    name: Option<String>,
    events: Vec<Event>,
    problem: Option<CalendarProblem>,
}

struct Shared {
    store: Store,
    http: reqwest::Client,
    runtime: Handle,
    /// By the id of the link. What was read stays when the next reading fails.
    read: Mutex<BTreeMap<i64, Read>>,
    /// When all were last read, and whether they are to be read now.
    last: Mutex<(Option<Instant>, bool)>,
    wake: Condvar,
    reading: Mutex<bool>,
}

#[derive(Clone)]
pub struct Calendars(Arc<Shared>);

/// A build for trying things out also reads a calendar served by this very computer.
const TRYING_OUT: bool = cfg!(debug_assertions);

fn link_of(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if TRYING_OUT && typed.starts_with("http://127.0.0.1:") { Some(typed.into()) } else { yozma_calendar::link(typed) }
}

fn host_of(link: &str) -> String {
    link.split_once("://").map_or(link, |(_, rest)| rest).split(['/', '?', '#', ':']).next().unwrap_or_default().into()
}

/// The meeting a recording that begins now is of: the one going on or about to, the latest to begin.
fn meeting_at(events: &[Event], now: u64) -> Option<&Event> {
    events.iter().filter(|event| event.meeting && event.start_ms <= now + EARLY_MS && now < event.end_ms).max_by_key(|event| {
        // One that has begun goes before one that is only near.
        if event.start_ms <= now { (1, event.start_ms) } else { (0, u64::MAX - event.start_ms) }
    })
}

/// Those to remind of now that nobody was reminded of yet.
fn due<'a>(events: &'a [Event], now: u64, told: &HashSet<String>) -> Option<&'a Event> {
    events.iter().find(|event| {
        event.meeting && event.start_ms <= now + REMIND_BEFORE_MS && now < event.start_ms + REMIND_UNTIL_MS && !told.contains(&event.id)
    })
}

impl Calendars {
    pub(crate) fn new(store: Store, runtime: Handle) -> Self {
        // A calendar behind plain http could be read by anyone on the way.
        let http = reqwest::Client::builder().timeout(TIMEOUT).https_only(!TRYING_OUT).user_agent("Yozma").build().unwrap_or_default();
        Self(Arc::new(Shared {
            store,
            http,
            runtime,
            read: Mutex::default(),
            last: Mutex::default(),
            wake: Condvar::new(),
            reading: Mutex::new(false),
        }))
    }

    fn links(&self) -> Vec<CalendarLink> {
        self.0.store.calendar_links().inspect_err(|error| log::error!("calendar: {error}")).unwrap_or_default()
    }

    /// The same invitation in two calendars is one meeting.
    fn events(&self) -> Vec<Event> {
        let (now, links) = (now_ms(), self.links());
        let read = self.0.read.lock().unwrap();
        let mut events: Vec<Event> = links
            .iter()
            .filter_map(|link| read.get(&link.id))
            .flat_map(|read| &read.events)
            .filter(|event| event.end_ms > now)
            .cloned()
            .collect();
        events.sort_by(|a, b| (a.start_ms, &a.id).cmp(&(b.start_ms, &b.id)));
        events.dedup_by(|a, b| a.id == b.id);
        events
    }

    /// For the Kotib page, which is being looked at: what is old is read again.
    pub fn state(&self) -> CalendarState {
        let links = self.links();
        if !links.is_empty() {
            let mut last = self.0.last.lock().unwrap();
            if last.0.is_none_or(|at| at.elapsed() > FRESH) {
                last.1 = true;
                self.0.wake.notify_all();
            }
        }
        let row = |link: CalendarLink| {
            let read = self.0.read.lock().unwrap();
            let read = read.get(&link.id);
            let name = read.and_then(|read| read.name.clone()).unwrap_or(link.name);
            CalendarRow { id: link.id, name, host: host_of(&link.link), problem: read.and_then(|read| read.problem) }
        };
        CalendarState { links: links.into_iter().map(row).collect(), events: self.events(), reading: *self.0.reading.lock().unwrap() }
    }

    /// Reads the calendar first: only a link that works is kept.
    pub async fn add(&self, typed: &str) -> Result<(), CalendarProblem> {
        let link = link_of(typed).ok_or(CalendarProblem::BadLink)?;
        let links = self.links();
        if links.iter().any(|known| known.link == link) {
            return Err(CalendarProblem::Known);
        }
        if links.len() >= MOST_LINKS {
            return Err(CalendarProblem::Full);
        }
        let calendar = self.fetch(link.clone()).await?;
        let kept = self.0.store.add_calendar_link(&link, calendar.name.as_deref().unwrap_or_default());
        let id = kept.inspect_err(|error| log::error!("calendar: {error}")).ok().flatten().ok_or(CalendarProblem::Failed)?;
        self.0.read.lock().unwrap().insert(id, Read { name: calendar.name, events: calendar.events, problem: None });
        Ok(())
    }

    pub fn remove(&self, id: i64) {
        if let Err(error) = self.0.store.delete_calendar_link(id) {
            log::error!("calendar: {error}");
        }
        self.0.read.lock().unwrap().remove(&id);
    }

    /// All of them, and what was read from them.
    pub fn remove_all(&self) -> Result<(), StoreError> {
        for link in self.0.store.calendar_links()? {
            self.0.store.delete_calendar_link(link.id)?;
            self.0.read.lock().unwrap().remove(&link.id);
        }
        Ok(())
    }

    /// Where to join this meeting.
    pub fn join_url(&self, id: &str) -> Option<String> {
        self.events().into_iter().find(|event| event.id == id)?.join_url
    }

    /// The meeting going on, or about to begin.
    pub fn now(&self) -> Option<Event> {
        meeting_at(&self.events(), now_ms()).cloned()
    }

    async fn fetch(&self, link: String) -> Result<yozma_calendar::Calendar, CalendarProblem> {
        let http = self.0.http.clone();
        let read = self.0.runtime.spawn(async move {
            // The address is a secret: errors are told without it.
            let offline = |error: reqwest::Error| {
                log::info!("calendar: not read: {}", error.without_url());
                CalendarProblem::Offline
            };
            let mut response = http.get(&link).send().await.map_err(offline)?;
            match response.status() {
                status if status.is_success() => {}
                StatusCode::NOT_FOUND | StatusCode::GONE | StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED | StatusCode::BAD_REQUEST => {
                    return Err(CalendarProblem::Gone);
                }
                status => {
                    log::info!("calendar: not read: {status}");
                    return Err(CalendarProblem::Offline);
                }
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(offline)? {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > MOST_BYTES {
                    return Err(CalendarProblem::NotACalendar);
                }
            }
            let now = now_ms();
            // Years of repeating meetings take a moment to go through: not on a thread others wait for.
            let calendar = tokio::task::spawn_blocking(move || yozma_calendar::read(&String::from_utf8_lossy(&bytes), now, now + AHEAD_MS));
            calendar.await.map_err(|_| CalendarProblem::NotACalendar)?.map_err(|_| CalendarProblem::NotACalendar)
        });
        read.await.unwrap_or(Err(CalendarProblem::Failed))
    }

    fn read_all(&self) {
        let links = self.links();
        *self.0.reading.lock().unwrap() = !links.is_empty();
        for link in links {
            let result = self.0.runtime.block_on(self.fetch(link.link));
            let mut read = self.0.read.lock().unwrap();
            let kept = read.entry(link.id).or_default();
            match result {
                Ok(calendar) => *kept = Read { name: calendar.name, events: calendar.events, problem: None },
                Err(problem) => kept.problem = Some(problem),
            }
        }
        *self.0.reading.lock().unwrap() = false;
        *self.0.last.lock().unwrap() = (Some(Instant::now()), false);
    }

    /// Until Yozma closes: reads the calendars again now and then, and tells of what begins soon.
    /// `tell` is called on the watching thread.
    pub fn watch(&self, tell: impl Fn(CalendarNews) + Send + 'static) {
        let weak = Arc::downgrade(&self.0);
        let spawned = std::thread::Builder::new().name("yozma-calendar".into()).spawn(move || {
            let (mut told, mut shown) = (HashSet::new(), None::<Event>);
            loop {
                let Some(calendars) = weak.upgrade().map(Calendars) else { return };
                let wanted = {
                    let last = calendars.0.last.lock().unwrap();
                    last.1 || last.0.is_none_or(|at| at.elapsed() > READ_EVERY)
                };
                if wanted {
                    calendars.read_all();
                    tell(CalendarNews::Changed);
                }
                let now = now_ms();
                if shown.as_ref().is_some_and(|event| now >= event.start_ms + REMIND_UNTIL_MS) {
                    shown = None;
                    tell(CalendarNews::Passed);
                }
                let on = calendars.0.store.hub_setting(REMIND_SETTING).ok().flatten().as_deref() != Some("off");
                if on && let Some(event) = due(&calendars.events(), now, &told) {
                    told.insert(event.id.clone());
                    shown = Some(event.clone());
                    tell(CalendarNews::Soon(event.clone()));
                }
                let last = calendars.0.last.lock().unwrap();
                if !last.1 {
                    let _ = calendars.0.wake.wait_timeout(last, LOOK_EVERY);
                }
            }
        });
        if let Err(error) = spawned {
            log::error!("calendar: no thread: {error}");
        }
    }
}

#[cfg(test)]
impl Calendars {
    /// As if this had been read from a link.
    pub(crate) fn with(store: Store, runtime: Handle, events: Vec<Event>) -> Self {
        let calendars = Self::new(store, runtime);
        let id = calendars.0.store.add_calendar_link("https://calendar.example/a.ics", "").unwrap().unwrap();
        calendars.0.read.lock().unwrap().insert(id, Read { events, ..Default::default() });
        calendars
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: &str, start_min: u64, end_min: u64, meeting: bool) -> Event {
        Event {
            id: id.into(),
            title: id.into(),
            start_ms: start_min * MINUTE_MS,
            end_ms: end_min * MINUTE_MS,
            join_url: None,
            guests: Vec::new(),
            meeting,
        }
    }

    #[test]
    fn a_recording_is_of_the_meeting_going_on_or_about_to_begin() {
        let events = [
            event("ertalabki", 100, 160, true),
            event("tushlik", 120, 180, false),
            event("qoʻngʻiroq", 130, 145, true),
            event("keyingi", 150, 200, true),
        ];
        let at = |minute: u64| meeting_at(&events, minute * MINUTE_MS).map(|event| event.id.as_str());
        assert_eq!(at(80), None);
        assert_eq!(at(90), Some("ertalabki"), "a little early");
        assert_eq!(at(125), Some("ertalabki"), "lunch is no meeting, and the call is not on yet");
        assert_eq!(at(132), Some("qoʻngʻiroq"), "the later of two that go on");
        assert_eq!(at(148), Some("ertalabki"), "the one going on, not the next");
        assert_eq!(at(210), None);
    }

    #[test]
    fn a_meeting_is_told_about_once_in_the_minute_before_it() {
        let events = [event("yakka", 10, 20, false), event("uchrashuv", 10, 20, true)];
        let mut told = HashSet::new();
        let at = |minute: u64, told: &HashSet<String>| due(&events, minute * MINUTE_MS, told).map(|event| event.id.clone());
        assert_eq!(at(8, &told), None);
        assert_eq!(at(9, &told).as_deref(), Some("uchrashuv"));
        assert_eq!(at(13, &told), None, "too late to help");
        told.insert("uchrashuv".into());
        assert_eq!(at(9, &told), None);
    }

    #[test]
    fn a_calendar_is_shown_by_its_host_and_never_by_its_link() {
        assert_eq!(host_of("https://calendar.google.com/calendar/ical/x/private-abc/basic.ics"), "calendar.google.com");
        assert_eq!(host_of("https://a.example:8443?key=1"), "a.example");
    }
}
