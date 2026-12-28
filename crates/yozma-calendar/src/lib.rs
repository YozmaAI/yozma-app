//! Turns the text behind a calendar link (iCalendar, .ics) into the meetings of a stretch of time.
//!
//! Google, Outlook, Yandex and others all give such a link. The text comes from the internet, so
//! nothing in it can stop the reading: an event that makes no sense is left out and the rest stay.
//! Fetching and keeping it is not done here.

mod links;
mod times;

pub use links::link;
pub use times::utc_offset_minutes;

use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarEntry, ICalendarParameterName, ICalendarProperty, ICalendarValue,
};
use calcard::{Entry, Parser};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use times::{Moment, Which, Zones};

const TITLE_CHARS: usize = 200;
const MOST_GUESTS: usize = 50;
/// Rules are followed for so long in all. Real calendars take a small part of it; one made to keep the
/// computer busy loses the rest of its repeated events.
const MOST_WORK: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// The same after every reading: the uid and when this occurrence begins.
    pub id: String,
    /// Empty when it has none; one line, trimmed, at most 200 characters.
    pub title: String,
    /// Unix milliseconds.
    pub start_ms: u64,
    pub end_ms: u64,
    pub join_url: Option<String>,
    /// Names of those invited, without the calendar's owner and rooms: the display name, else what
    /// stands before the @ of the address. No duplicates, at most 50.
    pub guests: Vec<String>,
    /// Someone else is invited, or there is a link to join: a meeting, not a reminder to oneself.
    pub meeting: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Calendar {
    pub name: Option<String>,
    /// Sorted by start.
    pub events: Vec<Event>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct NotACalendar;

/// The meetings that go on at some moment between the two.
///
/// Left out are whole days, what was cancelled, and what the owner declined; the owner is known when
/// the calendar is named by an address, as Google's main one is.
pub fn read(text: &str, from_ms: u64, to_ms: u64) -> Result<Calendar, NotACalendar> {
    const BEGIN: &[u8] = b"BEGIN:VCALENDAR";
    if !text.lines().any(|line| {
        let line = line.trim_start_matches('\u{feff}').trim().as_bytes();
        line.eq_ignore_ascii_case(BEGIN)
    }) {
        return Err(NotACalendar);
    }
    let window = Window { from: ms(from_ms), to: ms(to_ms) };
    let calendars = parse(text);
    let mut zones = Zones::default();
    for calendar in &calendars {
        zones.add(calendar, window.to);
    }
    let name = calendars.iter().find_map(name);
    let owner = name.as_deref().filter(|name| is_address(name)).map(str::to_lowercase);
    let reading = Reading { zones, window, owner, until: Instant::now() + MOST_WORK };
    let events = calendars.iter().flat_map(|calendar| &calendar.components);
    let events = reading.events(events.filter(|part| part.component_type == ICalendarComponentType::VEvent));
    Ok(Calendar { name, events })
}

fn ms(ms: u64) -> i64 {
    i64::try_from(ms).unwrap_or(i64::MAX)
}

fn parse(text: &str) -> Vec<ICalendar> {
    let mut parser = Parser::new(text);
    let mut found = Vec::new();
    loop {
        match parser.entry() {
            Entry::ICalendar(calendar) => found.push(calendar),
            Entry::Eof => return found,
            _ => {}
        }
    }
}

struct Window {
    from: i64,
    to: i64,
}

/// When an event begins and how long it takes.
type Time = (i64, i64);

impl Window {
    fn sees(&self, (start, length): Time) -> bool {
        start < self.to && (start >= self.from || start.saturating_add(length) > self.from)
    }
}

/// One date of a repeated event that was moved, renamed or cancelled.
struct Changed<'a> {
    was: Moment,
    now: &'a ICalendarComponent,
}

type Changes<'a> = HashMap<Which, Changed<'a>>;

struct Reading {
    zones: Zones,
    window: Window,
    /// Their address, in small letters.
    owner: Option<String>,
    /// No rule is followed after this.
    until: Instant,
}

impl Reading {
    fn events<'a>(&self, parts: impl Iterator<Item = &'a ICalendarComponent>) -> Vec<Event> {
        let mut series = Vec::new();
        let mut changed: HashMap<&str, Changes> = HashMap::new();
        for part in parts {
            let Some(was) = part.property(&ICalendarProperty::RecurrenceId) else {
                series.push(part);
                continue;
            };
            let (Some(uid), Some(was)) = (part.uid(), self.zones.first(was)) else { continue };
            let changes = changed.entry(uid).or_default();
            // Of two changes to one date the later counts.
            if changes.get(&was.which()).is_none_or(|other| sequence(part) >= sequence(other.now)) {
                changes.insert(was.which(), Changed { was, now: part });
            }
        }

        let mut found = Vec::new();
        for part in series {
            let times = self.times(part, part.uid().and_then(|uid| changed.get(uid)));
            self.add(part, &times, &mut found);
        }
        for change in changed.values().flat_map(HashMap::values) {
            let start = change.now.property(&ICalendarProperty::Dtstart).map_or(Some(change.was.clone()), |entry| self.zones.first(entry));
            if let Some(start) = start.filter(|start| !start.whole_day) {
                let time = (start.ms, self.length(change.now, start.ms));
                self.add(change.now, &[time], &mut found);
            }
        }
        // An event may be there twice; the later version of it is first.
        found.sort_by(|(one, first), (other, second)| {
            (first.start_ms, &first.id).cmp(&(second.start_ms, &second.id)).then_with(|| other.cmp(one))
        });
        found.dedup_by(|(_, next), (_, event)| next.id == event.id);
        found.into_iter().map(|(_, event)| event).collect()
    }

    /// When an event is on within the window, without the dates taken out of it or changed.
    fn times(&self, part: &ICalendarComponent, changes: Option<&Changes>) -> Vec<Time> {
        let start = part.property(&ICalendarProperty::Dtstart).and_then(|entry| self.zones.first(entry));
        let Some(start) = start.filter(|start| !start.whole_day) else { return Vec::new() };
        let length = self.length(part, start.ms);
        let mut times = Vec::new();
        match part.property(&ICalendarProperty::Rrule).and_then(|entry| entry.values.first()) {
            Some(ICalendarValue::RecurrenceRule(rule)) => {
                if start.ms < self.window.to && Instant::now() < self.until {
                    let earliest = self.window.from.saturating_sub(length);
                    times.extend(start.repeated(rule, earliest, self.window.to).into_iter().map(|start| (start, length)));
                }
            }
            _ => times.push((start.ms, length)),
        }
        for entry in part.properties(&ICalendarProperty::Rdate) {
            let added = self.zones.all(entry).filter(|(added, _)| !added.whole_day);
            times.extend(added.map(|(added, own)| (added.ms, own.unwrap_or(length).max(0))));
        }
        times.retain(|&time| self.window.sees(time));
        if times.is_empty() {
            return times;
        }
        let out = part.properties(&ICalendarProperty::Exdate).flat_map(|entry| self.zones.all(entry));
        let out: HashSet<Which> = out.map(|(moment, _)| moment.which()).collect();
        let gone = |which: &Which| out.contains(which) || changes.is_some_and(|changes| changes.contains_key(which));
        times.retain(|&(ms, _)| !start.both(ms).iter().flatten().any(gone));
        times
    }

    fn length(&self, part: &ICalendarComponent, start: i64) -> i64 {
        let end = part.property(&ICalendarProperty::Dtend).and_then(|entry| self.zones.first(entry));
        let length = end.map(|end| end.ms - start).or_else(|| match part.property(&ICalendarProperty::Duration)?.values.first()? {
            ICalendarValue::Duration(duration) => Some(duration.as_seconds() * 1000),
            _ => None,
        });
        length.unwrap_or(0).max(0)
    }

    /// Puts an event with its version into the list, once for each of the times.
    fn add(&self, part: &ICalendarComponent, times: &[Time], found: &mut Vec<(i64, Event)>) {
        let mut times = times.iter().filter(|&&time| self.window.sees(time)).peekable();
        let status = part.property(&ICalendarProperty::Status).and_then(text);
        let cancelled = status.is_some_and(|status| ["CANCELLED", "CANCELED"].iter().any(|word| status.eq_ignore_ascii_case(word)));
        if times.peek().is_none() || cancelled || self.declined(part) {
            return;
        }
        let title = part.property(&ICalendarProperty::Summary).and_then(text).map(one_line).unwrap_or_default();
        let guests = self.guests(part);
        let join_url = join_url(part);
        let meeting = !guests.is_empty() || join_url.is_some();
        let uid = part.uid().unwrap_or(&title).to_owned();
        for &(start, length) in times {
            let (Ok(start_ms), Ok(end_ms)) = (u64::try_from(start), u64::try_from(start.saturating_add(length))) else { continue };
            let (title, guests, join_url) = (title.clone(), guests.clone(), join_url.clone());
            let event = Event { id: format!("{uid}@{start_ms}"), title, start_ms, end_ms, join_url, guests, meeting };
            found.push((sequence(part), event));
        }
    }

    fn is_owner(&self, person: &ICalendarEntry) -> bool {
        self.owner.is_some() && person.calendar_address().map(str::to_lowercase) == self.owner
    }

    fn declined(&self, part: &ICalendarComponent) -> bool {
        part.properties(&ICalendarProperty::Attendee)
            .any(|person| self.is_owner(person) && parameter(person, &ICalendarParameterName::Partstat).eq_ignore_ascii_case("DECLINED"))
    }

    fn guests(&self, part: &ICalendarComponent) -> Vec<String> {
        let mut invited = part.properties(&ICalendarProperty::Attendee).peekable();
        // Alone in an event of an unknown owner, the organizer is most likely the owner.
        let by_someone = invited.peek().is_some() || self.owner.is_some();
        let organizer = part.property(&ICalendarProperty::Organizer).filter(|_| by_someone);
        let mut addresses = Vec::new();
        let mut names: Vec<String> = Vec::new();
        for person in organizer.into_iter().chain(invited) {
            let kind = parameter(person, &ICalendarParameterName::Cutype);
            if self.is_owner(person) || ["ROOM", "RESOURCE"].iter().any(|room| kind.eq_ignore_ascii_case(room)) {
                continue;
            }
            let address = person.calendar_address().unwrap_or_default().trim().to_lowercase();
            // Google's calendars and rooms have addresses as well.
            if address.rsplit('@').next().is_some_and(|host| host == "calendar.google.com" || host.ends_with(".calendar.google.com")) {
                continue;
            }
            let shown = one_line(parameter(person, &ICalendarParameterName::Cn));
            let shown = if shown.is_empty() { one_line(&address) } else { shown };
            let name = if is_address(&shown) { shown.split('@').next().unwrap_or_default().to_owned() } else { shown };
            if name.is_empty() || names.contains(&name) || (!address.is_empty() && addresses.contains(&address)) {
                continue;
            }
            addresses.push(address);
            names.push(name);
            if names.len() == MOST_GUESTS {
                break;
            }
        }
        names
    }
}

fn text(entry: &ICalendarEntry) -> Option<&str> {
    entry.values.first()?.as_text()
}

fn parameter<'a>(entry: &'a ICalendarEntry, name: &ICalendarParameterName) -> &'a str {
    entry.parameter(name).and_then(|value| value.as_text()).unwrap_or_default()
}

fn sequence(part: &ICalendarComponent) -> i64 {
    part.property(&ICalendarProperty::Sequence).and_then(|entry| entry.values.first()?.as_integer()).unwrap_or(0)
}

fn one_line(text: &str) -> String {
    let line = text.split(|ch: char| ch.is_whitespace() || ch.is_control()).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    line.chars().take(TITLE_CHARS).collect::<String>().trim_end().to_owned()
}

fn is_address(name: &str) -> bool {
    let sides = name.split_once('@');
    sides.is_some_and(|(who, host)| !who.is_empty() && host.contains('.') && !host.contains('@')) && !name.contains(char::is_whitespace)
}

fn named<'a>(part: &'a ICalendarComponent, name: &str) -> Option<&'a ICalendarEntry> {
    part.entries.iter().find(|entry| entry.name.as_str().eq_ignore_ascii_case(name))
}

fn name(calendar: &ICalendar) -> Option<String> {
    let root = calendar.components.first()?;
    let entry = named(root, "X-WR-CALNAME").or_else(|| root.property(&ICalendarProperty::Name))?;
    // The library takes a semicolon in it for a new value.
    let whole = entry.values.iter().filter_map(ICalendarValue::as_text).collect::<Vec<_>>().join(";");
    Some(one_line(&whole)).filter(|name| !name.is_empty())
}

fn join_url(part: &ICalendarComponent) -> Option<String> {
    let first = named(part, "X-GOOGLE-CONFERENCE").and_then(text).and_then(links::join);
    let places = [ICalendarProperty::Conference, ICalendarProperty::Url, ICalendarProperty::Location, ICalendarProperty::Description];
    first.or_else(|| places.iter().find_map(|place| part.properties(place).filter_map(text).find_map(links::join)))
}

#[cfg(test)]
mod tests;
