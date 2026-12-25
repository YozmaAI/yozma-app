use super::*;
use chrono::{DateTime, Local, NaiveDate, TimeZone};

fn at(time: &str) -> u64 {
    DateTime::parse_from_rfc3339(time).unwrap().timestamp_millis() as u64
}

fn events(text: &str, from: &str, to: &str) -> Vec<Event> {
    read(text, at(from), at(to)).unwrap().events
}

/// A calendar of these lines, as Google sends it.
fn calendar(lines: &str) -> String {
    format!("BEGIN:VCALENDAR\nVERSION:2.0\nX-WR-CALNAME:nodira@example.com\n{lines}\nEND:VCALENDAR\n").replace('\n', "\r\n")
}

fn event(lines: &str) -> String {
    calendar(&format!("BEGIN:VEVENT\nUID:bir@example.com\n{lines}\nEND:VEVENT"))
}

/// When each begins, by the clock in Tashkent.
fn starts(events: &[Event]) -> Vec<String> {
    let zone = chrono::FixedOffset::east_opt(5 * 3600).unwrap();
    events.iter().map(|event| zone.timestamp_millis_opt(event.start_ms as i64).unwrap().format("%m-%d %H:%M").to_string()).collect()
}

const GOOGLE: &str = "BEGIN:VCALENDAR
PRODID:-//Google Inc//Google Calendar 70.9054//EN
VERSION:2.0
CALSCALE:GREGORIAN
METHOD:PUBLISH
X-WR-CALNAME:nodira@example.com
X-WR-TIMEZONE:Asia/Tashkent
BEGIN:VTIMEZONE
TZID:Asia/Tashkent
X-LIC-LOCATION:Asia/Tashkent
BEGIN:STANDARD
TZOFFSETFROM:+0500
TZOFFSETTO:+0500
TZNAME:GMT+5
DTSTART:19700101T000000
END:STANDARD
END:VTIMEZONE
BEGIN:VEVENT
DTSTART;TZID=Asia/Tashkent:20260202T100000
DTEND;TZID=Asia/Tashkent:20260202T103000
RRULE:FREQ=WEEKLY;BYDAY=MO
DTSTAMP:20260301T080000Z
ORGANIZER;CN=nodira@example.com:mailto:nodira@example.com
UID:haftalik@google.com
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;CN=nodira@
 example.com;X-NUM-GUESTS=0:mailto:nodira@example.com
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=NEEDS-ACTION;RSVP=T
 RUE;CN=\"Karimov, Bobur\";X-NUM-GUESTS=0:mailto:bobur@example.com
ATTENDEE;CUTYPE=INDIVIDUAL;ROLE=REQ-PARTICIPANT;PARTSTAT=ACCEPTED;CN=lola@ex
 ample.com;X-NUM-GUESTS=0:mailto:lola@example.com
ATTENDEE;CUTYPE=RESOURCE;PARTSTAT=ACCEPTED;CN=Katta xona:mailto:c_188@resour
 ce.calendar.google.com
X-GOOGLE-CONFERENCE:https://meet.google.com/abc-defg-hij
SEQUENCE:0
STATUS:CONFIRMED
SUMMARY:Haftalik reja\\, savollar
DESCRIPTION:Join: https://zoom.us/j/1
TRANSP:OPAQUE
BEGIN:VALARM
ACTION:DISPLAY
DESCRIPTION:This is an event reminder
TRIGGER:-P0DT0H10M0S
END:VALARM
END:VEVENT
BEGIN:VEVENT
DTSTART;TZID=Asia/Tashkent:20260310T150000
DTEND;TZID=Asia/Tashkent:20260310T160000
UID:haftalik@google.com
RECURRENCE-ID;TZID=Asia/Tashkent:20260309T100000
SEQUENCE:2
STATUS:CONFIRMED
SUMMARY:Haftalik reja (ko'chdi)
END:VEVENT
BEGIN:VEVENT
DTSTART;TZID=Asia/Tashkent:20260316T100000
DTEND;TZID=Asia/Tashkent:20260316T103000
UID:haftalik@google.com
RECURRENCE-ID:20260316T050000Z
SEQUENCE:1
STATUS:CANCELLED
SUMMARY:Haftalik reja
END:VEVENT
BEGIN:VEVENT
DTSTART;VALUE=DATE:20260303
DTEND;VALUE=DATE:20260304
UID:kun@google.com
SUMMARY:Tug'ilgan kun
END:VEVENT
BEGIN:VEVENT
DTSTART:20260304T060000Z
DTEND:20260304T070000Z
UID:rad@google.com
ORGANIZER;CN=Bobur Karimov:mailto:bobur@example.com
ATTENDEE;PARTSTAT=DECLINED;CN=Nodira:mailto:Nodira@Example.com
SUMMARY:Bormayman
END:VEVENT
BEGIN:VEVENT
DTSTART:20260305T060000Z
DTEND:20260305T061500Z
UID:eslatma@google.com
SUMMARY:Dori
END:VEVENT
END:VCALENDAR
";

const OUTLOOK: &str = "BEGIN:VCALENDAR
METHOD:PUBLISH
PRODID:Microsoft Exchange Server 2010
VERSION:2.0
X-WR-CALNAME:Calendar
BEGIN:VTIMEZONE
TZID:West Asia Standard Time
BEGIN:STANDARD
DTSTART:16010101T000000
TZOFFSETFROM:+0500
TZOFFSETTO:+0500
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T000000
TZOFFSETFROM:+0500
TZOFFSETTO:+0500
END:DAYLIGHT
END:VTIMEZONE
BEGIN:VEVENT
DESCRIPTION:Salom!\\n________________\\nMicrosoft Teams meeting\\nJoin: <https:
 //teams.microsoft.com/l/meetup-join/19%3ameeting_Abc%40thread.v2/0?context
 =%7b%22Tid%22%3a%22x%22%7d>\\nMeeting ID: 123
RRULE:FREQ=DAILY;UNTIL=20260304T040000Z;INTERVAL=1
EXDATE;TZID=West Asia Standard Time:20260303T090000
UID:040000008200E00074C5B7101A82E008
SUMMARY:Loyiha holati
DTSTART;TZID=West Asia Standard Time:20260302T090000
DTEND;TZID=West Asia Standard Time:20260302T093000
CLASS:PUBLIC
LOCATION:Microsoft Teams Meeting
X-MICROSOFT-CDO-BUSYSTATUS:BUSY
END:VEVENT
END:VCALENDAR
";

const YANDEX: &str = "BEGIN:VCALENDAR
PRODID:-//Yandex LLC//Yandex Calendar//EN
VERSION:2.0
X-WR-CALNAME:Мои события
BEGIN:VEVENT
DTSTART;TZID=Asia/Tashkent:20260302T180000
DURATION:PT1H30M
SUMMARY:Созвон с командой
UID:abc123yandex.ru
URL:https://calendar.yandex.ru/event?event_id=1
LOCATION:https://telemost.yandex.ru/j/12345678901234
ORGANIZER;CN=Анна:mailto:anna@example.ru
ATTENDEE;PARTSTAT=ACCEPTED;CN=Анна;ROLE=REQ-PARTICIPANT:mailto:anna@example.
 ru
ATTENDEE;PARTSTAT=NEEDS-ACTION;ROLE=REQ-PARTICIPANT:mailto:timur@example.ru
END:VEVENT
END:VCALENDAR
";

#[test]
fn a_google_calendar_is_read_with_its_changed_dates() {
    let calendar = read(GOOGLE, at("2026-03-01T00:00:00+05:00"), at("2026-03-24T00:00:00+05:00")).unwrap();
    assert_eq!(calendar.name.as_deref(), Some("nodira@example.com"));
    // The ninth moved to the tenth, the sixteenth was cancelled; no whole day and nothing declined.
    assert_eq!(starts(&calendar.events), ["03-02 10:00", "03-05 11:00", "03-10 15:00", "03-23 10:00"]);
    let first = Event {
        id: format!("haftalik@google.com@{}", at("2026-03-02T10:00:00+05:00")),
        title: "Haftalik reja, savollar".into(),
        start_ms: at("2026-03-02T10:00:00+05:00"),
        end_ms: at("2026-03-02T10:30:00+05:00"),
        join_url: Some("https://meet.google.com/abc-defg-hij".into()),
        guests: vec!["Karimov, Bobur".into(), "lola".into()],
        meeting: true,
    };
    assert_eq!(calendar.events[0], first);
    assert_eq!((calendar.events[1].title.as_str(), calendar.events[1].meeting), ("Dori", false));
    assert_eq!(calendar.events[2].title, "Haftalik reja (ko'chdi)");
    assert_eq!(calendar, read(&GOOGLE.replace('\n', "\r\n"), at("2026-03-01T00:00:00+05:00"), at("2026-03-24T00:00:00+05:00")).unwrap());
}

#[test]
fn a_date_moved_into_the_window_is_there_and_one_moved_out_is_not() {
    assert_eq!(starts(&events(GOOGLE, "2026-03-10T00:00:00+05:00", "2026-03-11T00:00:00+05:00")), ["03-10 15:00"]);
    assert_eq!(starts(&events(GOOGLE, "2026-03-09T00:00:00+05:00", "2026-03-10T00:00:00+05:00")), [""; 0]);
}

#[test]
fn an_outlook_calendar_is_read_with_its_own_names_of_zones() {
    let found = events(OUTLOOK, "2026-03-01T00:00:00Z", "2026-04-01T00:00:00Z");
    assert_eq!(starts(&found), ["03-02 09:00", "03-04 09:00"]);
    let link = "https://teams.microsoft.com/l/meetup-join/19%3ameeting_Abc%40thread.v2/0?context=%7b%22Tid%22%3a%22x%22%7d";
    assert_eq!(found[0].join_url.as_deref(), Some(link));
    assert!(found[0].meeting && found[0].guests.is_empty());
}

#[test]
fn a_yandex_calendar_is_read() {
    let calendar = read(YANDEX, at("2026-03-02T00:00:00Z"), at("2026-03-03T00:00:00Z")).unwrap();
    assert_eq!(calendar.name.as_deref(), Some("Мои события"));
    let event = &calendar.events[0];
    assert_eq!((event.start_ms, event.end_ms), (at("2026-03-02T18:00:00+05:00"), at("2026-03-02T19:30:00+05:00")));
    assert_eq!(event.join_url.as_deref(), Some("https://telemost.yandex.ru/j/12345678901234"));
    assert_eq!(event.guests, ["Анна", "timur"]);
}

#[test]
fn a_meeting_stays_at_its_hour_when_the_clocks_change() {
    let text = event("DTSTART;TZID=Europe/Berlin:20260316T100000\nDURATION:PT1H\nRRULE:FREQ=WEEKLY;COUNT=4");
    let found = events(&text, "2026-03-01T00:00:00Z", "2026-06-01T00:00:00Z");
    let expected = ["2026-03-16T09:00:00Z", "2026-03-23T09:00:00Z", "2026-03-30T08:00:00Z", "2026-04-06T08:00:00Z"];
    assert_eq!(found.iter().map(|event| event.start_ms).collect::<Vec<_>>(), expected.map(at));
    // At half past two on that night there is no such time, and it is half past three.
    let text = event("DTSTART;TZID=Europe/Berlin:20260328T023000\nRRULE:FREQ=DAILY;COUNT=2");
    let found = events(&text, "2026-03-29T00:00:00Z", "2026-03-30T00:00:00Z");
    assert_eq!(found[0].start_ms, at("2026-03-29T03:30:00+02:00"));
}

#[test]
fn a_zone_nobody_knows_is_taken_from_its_description() {
    let zone = "BEGIN:VTIMEZONE
TZID:Bizning vaqt
BEGIN:STANDARD
DTSTART:16010101T030000
TZOFFSETFROM:+0200
TZOFFSETTO:+0100
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T020000
TZOFFSETFROM:+0100
TZOFFSETTO:+0200
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3
END:DAYLIGHT
END:VTIMEZONE
BEGIN:VEVENT
UID:bir
DTSTART;TZID=Bizning vaqt:20260323T100000
RRULE:FREQ=WEEKLY;UNTIL=20260330T080000Z
END:VEVENT";
    let found = events(&calendar(zone), "2026-01-01T00:00:00Z", "2027-01-01T00:00:00Z");
    assert_eq!(found.iter().map(|event| event.start_ms).collect::<Vec<_>>(), ["2026-03-23T09:00:00Z", "2026-03-30T08:00:00Z"].map(at));
}

#[test]
fn a_time_without_a_zone_is_by_the_clock_of_this_computer() {
    let local = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap().and_hms_opt(12, 0, 0).unwrap();
    let here = Local.from_local_datetime(&local).earliest().unwrap().timestamp_millis() as u64;
    for start in ["DTSTART:20260302T120000", "DTSTART;TZID=Hech qayer:20260302T120000"] {
        let found = events(&event(start), "2026-03-01T00:00:00Z", "2026-03-04T00:00:00Z");
        assert_eq!(found[0].start_ms, here, "{start}");
    }
}

#[test]
fn the_last_date_of_a_rule_is_counted_by_the_clock_of_the_event() {
    // The end is said in UTC, five hours behind: the meeting at eight in the evening is before it.
    for until in ["20260304T185959Z", "20260304", "20260304T200000"] {
        let text = event(&format!("DTSTART;TZID=Asia/Tashkent:20260302T200000\nRRULE:FREQ=DAILY;UNTIL={until}"));
        let found = events(&text, "2026-03-01T00:00:00Z", "2026-04-01T00:00:00Z");
        assert_eq!(starts(&found), ["03-02 20:00", "03-03 20:00", "03-04 20:00"], "{until}");
    }
}

#[test]
fn dates_are_added_and_taken_out() {
    let text = event(
        "DTSTART;TZID=Asia/Tashkent:20260302T100000
DTEND;TZID=Asia/Tashkent:20260302T110000
RRULE:FREQ=MONTHLY;BYDAY=1MO;COUNT=3
RDATE;TZID=Asia/Tashkent:20260310T120000,20260311T120000
RDATE;VALUE=PERIOD:20260312T070000Z/PT2H
EXDATE;TZID=Asia/Tashkent:20260311T120000
EXDATE;VALUE=DATE:20260406",
    );
    let found = events(&text, "2026-03-01T00:00:00Z", "2026-07-01T00:00:00Z");
    assert_eq!(starts(&found), ["03-02 10:00", "03-10 12:00", "03-12 12:00", "05-04 10:00"]);
    assert_eq!(found[2].end_ms - found[2].start_ms, 2 * 3_600_000);
}

#[test]
fn changes_of_one_series_do_not_touch_another_at_the_same_time() {
    let series =
        |uid: &str| format!("BEGIN:VEVENT\nUID:{uid}\nSUMMARY:{uid}\nDTSTART:20260302T050000Z\nRRULE:FREQ=DAILY;COUNT=2\nEND:VEVENT\n");
    let change = "BEGIN:VEVENT\nUID:bir\nSUMMARY:yangi\nRECURRENCE-ID:20260303T050000Z\nDTSTART:20260303T060000Z\nEND:VEVENT";
    let found = events(&calendar(&(series("bir") + &series("ikki") + change)), "2026-03-03T00:00:00Z", "2026-03-04T00:00:00Z");
    assert_eq!(found.iter().map(|event| event.title.as_str()).collect::<Vec<_>>(), ["ikki", "yangi"]);
}

#[test]
fn what_goes_on_at_the_edges_of_the_window_is_in_it() {
    let text = event("DTSTART:20260302T100000Z\nDTEND:20260302T110000Z");
    assert_eq!(events(&text, "2026-03-02T10:59:00Z", "2026-03-02T12:00:00Z").len(), 1);
    assert_eq!(events(&text, "2026-03-02T09:00:00Z", "2026-03-02T10:01:00Z").len(), 1);
    assert_eq!(events(&text, "2026-03-02T11:00:00Z", "2026-03-02T12:00:00Z").len(), 0);
    assert_eq!(events(&text, "2026-03-02T09:00:00Z", "2026-03-02T10:00:00Z").len(), 0);
}

#[test]
fn an_event_there_twice_is_read_once_in_its_later_version() {
    let one =
        |sequence: u8| format!("BEGIN:VEVENT\nUID:a\nSUMMARY:{sequence}\nSEQUENCE:{sequence}\nDTSTART:20260302T100000Z\nEND:VEVENT\n");
    let found = events(&calendar(&(one(1) + &one(3) + &one(2))), "2026-03-01T00:00:00Z", "2026-03-04T00:00:00Z");
    assert_eq!(found.iter().map(|event| event.title.as_str()).collect::<Vec<_>>(), ["3"]);
}

#[test]
fn the_organizer_alone_is_a_guest_only_when_not_the_owner() {
    let text = event("DTSTART:20260302T100000Z\nORGANIZER;CN=Bobur Karimov:mailto:bobur@example.com");
    let window = ["2026-03-02T00:00:00Z", "2026-03-03T00:00:00Z"];
    assert_eq!(events(&text, window[0], window[1])[0].guests, ["Bobur Karimov"]);
    // It is not known whose calendar this is.
    let found = events(&text.replace("CALNAME:nodira@example.com", "CALNAME:Ish"), window[0], window[1]);
    assert!(found[0].guests.is_empty() && !found[0].meeting);
}

#[test]
fn a_long_title_and_many_guests_are_cut() {
    let guests: String = (0..80).map(|number| format!("\nATTENDEE;CN=\" Mehmon\t{number} \":mailto:m{number}@example.com")).collect();
    let text =
        event(&format!("DTSTART:20260302T100000Z\nSUMMARY:  Bir\\nikki {}{guests}\nATTENDEE:mailto:m1@example.com", "ў".repeat(300)));
    let found = events(&text, "2026-03-02T00:00:00Z", "2026-03-03T00:00:00Z");
    assert!(found[0].title.starts_with("Bir ikki ўў") && found[0].title.chars().count() == 200, "{}", found[0].title);
    assert_eq!(found[0].guests.len(), 50);
    assert_eq!(found[0].guests[1], "Mehmon 1");
}

#[test]
fn a_broken_event_does_not_hide_the_others() {
    let broken = "BEGIN:VEVENT\nUID:a\nDTSTART:ertaga\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nEND:VEVENT\nBEGIN:VEVENT\nUID:c\nDTSTART:20261345T996100Z\nEND:VEVENT
BEGIN:VEVENT\nUID:d\nDTSTART:20260302T100000Z\nRRULE:FREQ=DAILY;INTERVAL=0\nEND:VEVENT\nBEGIN:VEVENT\nUID:e\nSUMMARY:Yaxshi\nDTSTART:20260302T100000Z\nEND:VEVENT";
    let found = events(&calendar(broken), "2026-03-01T00:00:00Z", "2026-03-04T00:00:00Z");
    assert!(found.iter().any(|event| event.title == "Yaxshi"), "{found:?}");
}

#[test]
fn other_text_is_not_a_calendar() {
    for text in ["", "<html>Sign in to BEGIN:VCALENDAR</html>", "BEGIN:VCARD\nEND:VCARD", "BEGIN:VEVENT"] {
        assert_eq!(read(text, 0, u64::MAX), Err(NotACalendar), "{text}");
    }
    assert_eq!(read("\u{feff}begin:vcalendar\r\nEND:VCALENDAR", 0, 1), Ok(Calendar { name: None, events: Vec::new() }));
}

#[test]
fn rules_that_began_years_ago_are_read_quickly() {
    let one = |number: usize| {
        let rule = ["DAILY", "WEEKLY;BYDAY=MO,TU,WE,TH,FR", "MONTHLY;BYDAY=-1FR", "HOURLY"][number % 4];
        format!("BEGIN:VEVENT\nUID:{number}\nDTSTART;TZID=Asia/Tashkent:20160301T100000\nRRULE:FREQ={rule}\nEND:VEVENT\n")
    };
    let text = calendar(&(0..8).map(one).collect::<String>());
    let begun = Instant::now();
    let found = events(&text, "2026-03-02T04:30:00Z", "2026-03-02T05:30:00Z");
    assert_eq!(starts(&found), ["03-02 10:00"; 6]);
    assert!(begun.elapsed() < Duration::from_secs(2), "{:?}", begun.elapsed());
}

#[test]
fn a_rule_keeps_its_step_over_the_years() {
    // Every third week, on two days, counted from the beginning and from later on: the same dates.
    let rule = "DTSTART;TZID=Asia/Tashkent:20160106T100000\nRRULE:FREQ=WEEKLY;INTERVAL=3;WKST=SU;BYDAY=SU,WE";
    let window = ["2026-03-01T00:00:00Z", "2026-05-01T00:00:00Z"];
    let found = events(&event(rule), window[0], window[1]);
    assert_eq!(found, events(&event(&format!("{rule};COUNT=5000")), window[0], window[1]));
    assert!(found.len() > 4);
    let rule = "DTSTART:20160106T100000Z\nRRULE:FREQ=HOURLY;INTERVAL=7;BYDAY=MO,TU";
    let found = events(&event(rule), window[0], window[1]);
    assert_eq!(found, events(&event(&format!("{rule};COUNT=5000")), window[0], window[1]));
    assert!(found.len() > 40);
}

/// Rules without an end, without a single date, or with far too many.
#[test]
fn a_rule_without_end_is_not_followed_for_ever() {
    let begun = Instant::now();
    for rule in [
        "SECONDLY",
        "DAILY;BYMONTH=2;BYMONTHDAY=30",
        "YEARLY;BYMONTH=2;BYMONTHDAY=30",
        "SECONDLY;BYMONTH=1;BYSECOND=59",
        "MINUTELY;BYHOUR=3",
    ] {
        let text = event(&format!("DTSTART:19700101T000000Z\nRRULE:FREQ={rule}"));
        read(&text, at("2026-03-01T00:00:00Z"), at("2026-03-02T00:00:00Z")).unwrap();
    }
    assert!(begun.elapsed() < Duration::from_secs(30), "{:?}", begun.elapsed());
}

/// Always the same numbers, in no order.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % end as u64) as usize
    }
}

#[test]
fn no_text_stops_the_reading() {
    let samples = [GOOGLE, OUTLOOK, YANDEX];
    let window = (at("2026-03-01T00:00:00Z"), at("2026-04-01T00:00:00Z"));
    for sample in samples {
        for (end, _) in sample.char_indices().step_by(3) {
            let _ = read(&sample[..end], window.0, window.1);
        }
    }
    let odd = [
        "\\",
        ";",
        ":",
        ",",
        "=",
        "\"",
        "\n",
        "\r\n ",
        "\r",
        "\t",
        "-",
        "0",
        "9999999999",
        "65535",
        "ў",
        "\u{0}",
        "\u{feff}",
        "T",
        "Z",
        "/",
        "@",
        "https://",
        "BEGIN:VEVENT\n",
        "END:VEVENT\n",
        "BEGIN:VTIMEZONE\n",
        "RRULE:FREQ=YEARLY;BYWEEKNO=53;BYDAY=5MO\n",
        "DURATION:-P4294967295W\n",
        "DTSTART:00000101T000000\n",
        "DTEND:99991231T235959Z\n",
        "ENCODING=BASE64",
        "ENCODING=QUOTED-PRINTABLE",
        "VALUE=PERIOD",
        "UNTIL=20990101",
    ];
    let mut numbers = Numbers(20_260_302);
    for turn in 0..turns() {
        let mut text: Vec<char> = samples[turn % samples.len()].chars().collect();
        for _ in 0..=numbers.below(12) {
            let place = numbers.below(text.len());
            let end = (place + numbers.below(12)).min(text.len());
            let new = odd[numbers.below(odd.len())];
            match numbers.below(3) {
                0 => drop(text.drain(place..end)),
                1 => drop(text.splice(place..place, new.chars())),
                _ => drop(text.splice(place..end, new.chars())),
            }
        }
        let text = format!("BEGIN:VCALENDAR\n{}", text.into_iter().collect::<String>());
        let _ = read(&text, window.0, window.1);
        let _ = read(&text, 0, window.1);
    }
}

/// More with `TURNS=100000 cargo test --release -p yozma-calendar`.
fn turns() -> usize {
    std::env::var("TURNS").ok().and_then(|turns| turns.parse().ok()).unwrap_or(600)
}
