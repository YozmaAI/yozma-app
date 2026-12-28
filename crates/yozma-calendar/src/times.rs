//! Times of a calendar: zones, and the dates a rule gives.
//!
//! A rule is followed by the clock on the wall, and each of its times is then put into its zone, so a
//! meeting at ten stays at ten when the clocks change.

use calcard::common::PartialDateTime;
use calcard::common::timezone::Tz;
use calcard::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarEntry, ICalendarFrequency, ICalendarPeriod, ICalendarProperty,
    ICalendarRecurrenceRule, ICalendarValue,
};
use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Timelike};
use std::collections::HashMap;
use std::rc::Rc;
use std::str::FromStr;

/// How far this computer's clock is ahead of UTC at this moment: 300 in Tashkent.
pub fn utc_offset_minutes(at_ms: u64) -> i32 {
    let at = DateTime::from_timestamp_millis(i64::try_from(at_ms).unwrap_or(LAST_MS).min(LAST_MS));
    at.map_or(0, |at| Local.offset_from_utc_datetime(&at.naive_utc()).local_minus_utc() / 60)
}

/// So many times of one rule are looked at: a daily one of two centuries.
const MOST_TIMES: usize = 100_000;
/// No calendar goes on after this: the end of the year 9999.
const LAST_MS: i64 = 253_402_300_799_000;
const DAY_MS: i64 = 86_400_000;

#[derive(Clone)]
pub enum Zone {
    Known(Tz),
    /// Of the calendar's own making: from which time on the wall, how many seconds ahead of UTC.
    Own(Rc<[(NaiveDateTime, i64)]>),
    /// The one this computer is in.
    Here,
}

/// A time that the clocks skip is taken an hour later, and the first of two alike.
fn in_zone(zone: &impl TimeZone, local: NaiveDateTime) -> Option<i64> {
    let found = zone.from_local_datetime(&local).earliest();
    let found = found.or_else(|| zone.from_local_datetime(&local.checked_add_signed(TimeDelta::hours(1))?).earliest());
    found.map(|time| time.timestamp_millis())
}

impl Zone {
    fn ms(&self, local: NaiveDateTime) -> Option<i64> {
        match self {
            Self::Known(zone) => in_zone(zone, local),
            Self::Here => in_zone(&Local, local),
            Self::Own(changes) => {
                let ahead = changes.iter().rev().find(|(from, _)| *from <= local).or(changes.first())?.1;
                Some(local.and_utc().timestamp_millis() - ahead * 1000)
            }
        }
    }

    /// The clock on the wall at this moment.
    fn local(&self, ms: i64) -> Option<NaiveDateTime> {
        let utc = DateTime::from_timestamp_millis(ms.clamp(0, LAST_MS))?.naive_utc();
        match self {
            Self::Known(zone) => Some(zone.from_utc_datetime(&utc).naive_local()),
            Self::Here => Some(Local.from_utc_datetime(&utc).naive_local()),
            Self::Own(changes) => {
                let there = |ahead: i64| utc.checked_add_signed(TimeDelta::seconds(ahead));
                let (_, ahead) =
                    changes.iter().rev().find(|(from, ahead)| there(*ahead).is_some_and(|at| *from <= at)).or(changes.first())?;
                there(*ahead)
            }
        }
    }
}

/// One occurrence of a repeated event: calendars name it by its time, some only by its day.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Which {
    At(i64),
    On(NaiveDate),
}

/// A date of the calendar, with a time or without.
#[derive(Clone)]
pub struct Moment {
    pub ms: i64,
    pub whole_day: bool,
    local: NaiveDateTime,
    zone: Zone,
}

impl Moment {
    fn new(date: &PartialDateTime, zone: Zone) -> Option<Self> {
        let read = date.to_date_time()?;
        let zone = match read.offset {
            Some(offset) if offset.local_minus_utc() == 0 => Zone::Known(Tz::UTC),
            Some(offset) => Zone::Known(Tz::Fixed(offset)),
            None => zone,
        };
        Some(Self { ms: zone.ms(read.date_time)?, whole_day: !date.has_time(), local: read.date_time, zone })
    }

    /// Which occurrence of a repeated event is meant by this date.
    pub fn which(&self) -> Which {
        if self.whole_day { Which::On(self.local.date()) } else { Which::At(self.ms) }
    }

    /// Both ways to mean the occurrence that begins then, of an event that began now.
    pub fn both(&self, ms: i64) -> [Option<Which>; 2] {
        [Some(Which::At(ms)), self.zone.local(ms).map(|local| Which::On(local.date()))]
    }

    /// When something that begins now and repeats by the rule begins, up to the given moment.
    pub fn repeated(&self, rule: &ICalendarRecurrenceRule, from: i64, to: i64) -> Vec<i64> {
        // A day more, for the nights when the clocks go back.
        let Some(mut last) = self.zone.local(to.saturating_add(DAY_MS)) else { return Vec::new() };
        if let Some(until) = &rule.until
            && let Some(until) = Moment::new(until, self.zone.clone())
        {
            // The last day counts whole.
            let end = if until.whole_day { until.local.date().and_hms_opt(23, 59, 59) } else { self.zone.local(until.ms) };
            last = end.map_or(last, |end| end.min(last));
        }
        if self.zone.ms(last).is_some_and(|last| last < from) {
            return Vec::new();
        }
        let first = self.zone.local(from.saturating_sub(DAY_MS)).map_or(self.local, |from| later(self.local, rule, from));
        follow(first, rule, last).into_iter().filter_map(|local| self.zone.ms(local)).filter(|&ms| ms >= from).collect()
    }
}

fn partial(local: NaiveDateTime) -> Option<PartialDateTime> {
    Some(PartialDateTime {
        year: Some(u16::try_from(local.year()).ok()?),
        month: u8::try_from(local.month()).ok(),
        day: u8::try_from(local.day()).ok(),
        hour: u8::try_from(local.hour()).ok(),
        minute: u8::try_from(local.minute()).ok(),
        second: u8::try_from(local.second()).ok(),
        ..Default::default()
    })
}

/// Where to begin following a rule that began long ago: whole steps of it later, but before the given
/// time. One that ends after so many times is followed from its beginning, and so are those by months
/// and years, which are few and of different lengths.
fn later(first: NaiveDateTime, rule: &ICalendarRecurrenceRule, before: NaiveDateTime) -> NaiveDateTime {
    let step = match rule.freq {
        ICalendarFrequency::Weekly => 7 * 86_400,
        ICalendarFrequency::Daily => 86_400,
        ICalendarFrequency::Hourly => 3_600,
        ICalendarFrequency::Minutely => 60,
        ICalendarFrequency::Secondly => 1,
        ICalendarFrequency::Monthly | ICalendarFrequency::Yearly => return first,
    } * i64::from(rule.interval.unwrap_or(1).max(1));
    let steps = (before - first).num_seconds() / step - 1;
    if rule.count.is_some() || steps <= 0 {
        return first;
    }
    first.checked_add_signed(TimeDelta::seconds(steps * step)).unwrap_or(first)
}

/// The dates of a rule by the clock on the wall. The library is given this one event with an end: with
/// a whole calendar it mixes up events of different people that were moved from the same time, and
/// it compares the end in UTC with the local time.
fn follow(first: NaiveDateTime, rule: &ICalendarRecurrenceRule, last: NaiveDateTime) -> Vec<NaiveDateTime> {
    let (Some(start), Some(until)) = (partial(first), partial(last)) else { return Vec::new() };
    if last < first {
        return Vec::new();
    }
    let rule = ICalendarRecurrenceRule { until: Some(until), ..rule.clone() };
    let mut event = ICalendarComponent::new(ICalendarComponentType::VEvent);
    event.entries.push(ICalendarEntry::new(ICalendarProperty::Dtstart).with_value(start));
    event.entries.push(ICalendarEntry::new(ICalendarProperty::Rrule).with_value(rule));
    let found = ICalendar { components: vec![event] }.expand_dates(Tz::Floating, MOST_TIMES);
    found.events.into_iter().map(|event| event.start.naive_local()).collect()
}

/// The zones a calendar describes, by the name it gives them.
#[derive(Default)]
pub struct Zones(HashMap<String, Zone>);

impl Zones {
    pub fn add(&mut self, calendar: &ICalendar, to: i64) {
        for zone in calendar.timezones() {
            let Some(name) = zone.property(&ICalendarProperty::Tzid).and_then(|entry| entry.values.first()?.as_text()) else { continue };
            // One known only by the hours in its name has no summer time, so its description is better.
            let known = zone.timezone().map(|(_, known)| known).filter(|known| !known.name().is_some_and(|name| name.starts_with("Etc/")));
            if let Some(zone) = known.map(Zone::Known).or_else(|| described(calendar, zone, to)) {
                self.0.insert(name.into(), zone);
            }
        }
    }

    /// The zone of a date. One without a name, or with a name nobody knows, is by the clock of this computer.
    fn of(&self, entry: &ICalendarEntry) -> Zone {
        let Some(name) = entry.tz_id() else { return Zone::Here };
        self.0.get(name).cloned().or_else(|| Tz::from_str(name).ok().map(Zone::Known)).unwrap_or(Zone::Here)
    }

    pub fn first(&self, entry: &ICalendarEntry) -> Option<Moment> {
        self.all(entry).next().map(|(moment, _)| moment)
    }

    /// The dates of an entry, some with a length of their own.
    pub fn all<'a>(&self, entry: &'a ICalendarEntry) -> impl Iterator<Item = (Moment, Option<i64>)> + 'a {
        let zone = self.of(entry);
        entry.values.iter().filter_map(move |value| match value {
            ICalendarValue::PartialDateTime(date) => Some((Moment::new(date, zone.clone())?, None)),
            ICalendarValue::Period(ICalendarPeriod::Range { start, end }) => {
                let (start, end) = (Moment::new(start, zone.clone())?, Moment::new(end, zone.clone())?);
                let length = end.ms - start.ms;
                Some((start, Some(length)))
            }
            ICalendarValue::Period(ICalendarPeriod::Duration { start, duration }) => {
                Some((Moment::new(start, zone.clone())?, Some(duration.as_seconds() * 1000)))
            }
            _ => None,
        })
    }
}

/// What the calendar itself says of when its clocks change.
fn described(calendar: &ICalendar, zone: &ICalendarComponent, to: i64) -> Option<Zone> {
    let mut changes = Vec::new();
    for part in zone.component_ids.iter().filter_map(|&id| calendar.component_by_id(id)) {
        let value = |name| part.property(&name).and_then(|entry| entry.values.first());
        let ahead = |name| {
            let offset = value(name)?.as_partial_date_time()?;
            let seconds = i64::from(offset.tz_hour?) * 3600 + i64::from(offset.tz_minute.unwrap_or(0)) * 60;
            Some(if offset.tz_minus { -seconds } else { seconds })
        };
        let (Some(start), Some(after)) =
            (value(ICalendarProperty::Dtstart).and_then(|date| date.as_partial_date_time()), ahead(ICalendarProperty::Tzoffsetto))
        else {
            continue;
        };
        let before = ahead(ICalendarProperty::Tzoffsetfrom).unwrap_or(after);
        let Some(start) = Moment::new(start, Zone::Own(Rc::new([(NaiveDateTime::MIN, before)]))) else { continue };
        changes.push((start.local, after));
        if let Some(ICalendarValue::RecurrenceRule(rule)) = value(ICalendarProperty::Rrule) {
            let times = start.repeated(rule, i64::MIN, to).into_iter().filter_map(|ms| start.zone.local(ms));
            changes.extend(times.map(|local| (local, after)));
        }
    }
    changes.sort_unstable();
    (!changes.is_empty()).then(|| Zone::Own(changes.into()))
}
