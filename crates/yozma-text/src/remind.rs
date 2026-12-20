//! A time said in a note, read for a reminder: `ertaga soat 9 da`, `через 2 часа`, `tomorrow at
//! 9`, `har dushanba kechqurun`. Deterministic and on the device. It works in the device's own
//! local time and leaves time zones to whoever calls it.

use crate::dictionary::key;

/// A moment on the local clock, to the minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalTime {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    /// 1 to 31.
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl LocalTime {
    pub fn new(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Self {
        Self { year, month, day, hour, minute }
    }

    /// Days since 1970-01-01.
    fn days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    /// Monday is 0.
    pub fn weekday(self) -> u32 {
        (self.days() + 3).rem_euclid(7) as u32
    }

    fn minutes(self) -> i64 {
        self.days() * 1_440 + i64::from(self.hour) * 60 + i64::from(self.minute)
    }

    fn from_minutes(total: i64) -> Self {
        let (days, rest) = (total.div_euclid(1_440), total.rem_euclid(1_440));
        let (year, month, day) = civil_from_days(days);
        Self { year, month, day, hour: (rest / 60) as u32, minute: (rest % 60) as u32 }
    }

    fn with_days(self, days: i64) -> Self {
        let (year, month, day) = civil_from_days(self.days() + days);
        Self { year, month, day, ..self }
    }

    fn at(self, hour: u32, minute: u32) -> Self {
        Self { hour, minute, ..self }
    }
}

/// How often a reminder comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Daily,
    Weekly,
}

impl Repeat {
    pub fn as_str(self) -> &'static str {
        match self {
            Repeat::Daily => "daily",
            Repeat::Weekly => "weekly",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "daily" => Some(Repeat::Daily),
            "weekly" => Some(Repeat::Weekly),
            _ => None,
        }
    }

    /// In minutes.
    pub fn period_minutes(self) -> i64 {
        match self {
            Repeat::Daily => 1_440,
            Repeat::Weekly => 7 * 1_440,
        }
    }
}

/// The time found and where in the text it was said, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpokenTime {
    pub at: LocalTime,
    pub repeat: Option<Repeat>,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Morning,
    Noon,
    Afternoon,
    Evening,
    Night,
}

impl Part {
    fn default_hour(self) -> u32 {
        match self {
            Part::Morning => 9,
            Part::Noon => 13,
            Part::Afternoon => 15,
            Part::Evening => 19,
            Part::Night => 22,
        }
    }
}

#[derive(Debug)]
struct Token {
    word: String,
    start: usize,
    end: usize,
    /// `9:30` said as one.
    clock: Option<(u32, u32)>,
}

#[derive(Default)]
struct Found {
    relative: Option<i64>,
    day_offset: Option<i64>,
    weekday: Option<u32>,
    next: bool,
    clock: Option<(u32, u32)>,
    /// am or pm said outright.
    meridiem: Option<bool>,
    part: Option<Part>,
    repeat: Option<Repeat>,
    used: Vec<usize>,
}

const WEEKDAYS: &[(&str, u32)] = &[
    ("dushanba", 0),
    ("seshanba", 1),
    ("chorshanba", 2),
    ("payshanba", 3),
    ("juma", 4),
    ("shanba", 5),
    ("yakshanba", 6),
    ("ponedelnik", 0),
    ("ponedelnika", 0),
    ("vtornik", 1),
    ("vtornika", 1),
    ("sreda", 2),
    ("sredu", 2),
    ("chetverg", 3),
    ("chetverga", 3),
    ("pyatnitsa", 4),
    ("pyatnitsu", 4),
    ("subbota", 5),
    ("subbotu", 5),
    ("voskresenye", 6),
    ("voskresene", 6),
    ("voskresenya", 6),
    ("monday", 0),
    ("tuesday", 1),
    ("wednesday", 2),
    ("thursday", 3),
    ("friday", 4),
    ("saturday", 5),
    ("sunday", 6),
];

const DAYS: &[(&str, i64)] = &[
    ("bugun", 0),
    ("ertaga", 1),
    ("ertasiga", 1),
    ("indinga", 2),
    ("indin", 2),
    ("segodnya", 0),
    ("zavtra", 1),
    ("poslezavtra", 2),
    ("today", 0),
    ("tomorrow", 1),
];

const PARTS: &[(&str, Part)] = &[
    ("ertalab", Part::Morning),
    ("ertalabki", Part::Morning),
    ("tongda", Part::Morning),
    ("tushda", Part::Noon),
    ("tushlikda", Part::Noon),
    ("peshinda", Part::Noon),
    ("kechqurun", Part::Evening),
    ("kechki", Part::Evening),
    ("kechda", Part::Evening),
    ("oqshom", Part::Evening),
    ("kechasi", Part::Night),
    ("tunda", Part::Night),
    ("utrom", Part::Morning),
    ("utra", Part::Morning),
    ("dnem", Part::Afternoon),
    ("dnyom", Part::Afternoon),
    ("dnya", Part::Afternoon),
    ("vecherom", Part::Evening),
    ("vechera", Part::Evening),
    ("nochyu", Part::Night),
    ("nochi", Part::Night),
    ("morning", Part::Morning),
    ("noon", Part::Noon),
    ("midday", Part::Noon),
    ("afternoon", Part::Afternoon),
    ("evening", Part::Evening),
    ("tonight", Part::Evening),
    ("night", Part::Night),
];

const UNITS: &[(&str, i64)] = &[
    ("soat", 60),
    ("daqiqa", 1),
    ("minut", 1),
    ("kun", 1_440),
    ("hafta", 10_080),
    ("chas", 60),
    ("chasa", 60),
    ("chasov", 60),
    ("minuti", 1),
    ("minutu", 1),
    ("den", 1_440),
    ("dnya", 1_440),
    ("dney", 1_440),
    ("dnej", 1_440),
    ("nedelyu", 10_080),
    ("nedeli", 10_080),
    ("nedel", 10_080),
    ("hour", 60),
    ("hours", 60),
    ("minute", 1),
    ("minutes", 1),
    ("min", 1),
    ("mins", 1),
    ("day", 1_440),
    ("days", 1_440),
    ("week", 10_080),
    ("weeks", 10_080),
];

const NUMBER_WORDS: &[(&str, u32)] = &[
    ("bir", 1),
    ("ikki", 2),
    ("uch", 3),
    ("tort", 4),
    ("besh", 5),
    ("olti", 6),
    ("yetti", 7),
    ("sakkiz", 8),
    ("toqqiz", 9),
    ("on", 10),
    ("yigirma", 20),
    ("ottiz", 30),
    ("qirq", 40),
    ("ellik", 50),
    ("odin", 1),
    ("odnu", 1),
    ("odna", 1),
    ("dva", 2),
    ("dve", 2),
    ("tri", 3),
    ("chetire", 4),
    ("chetyre", 4),
    ("pyat", 5),
    ("shest", 6),
    ("sem", 7),
    ("vosem", 8),
    ("devyat", 9),
    ("desyat", 10),
    ("odinnadtsat", 11),
    ("dvenadtsat", 12),
    ("pyatnadtsat", 15),
    ("dvadtsat", 20),
    ("tridtsat", 30),
    ("sorok", 40),
    ("one", 1),
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
    ("fifteen", 15),
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("fifty", 50),
];

/// What Uzbek hangs on a number or a time word: `9da`, `to'qqizda`, `dushanbaga`.
const ENDINGS: &[&str] = &["gacha", "larda", "dagi", "dan", "da", "ga", "ta", "ni", "gi"];

fn strip_ending(word: &str) -> Vec<&str> {
    let mut forms = vec![word];
    for ending in ENDINGS {
        if let Some(stem) = word.strip_suffix(ending)
            && !stem.is_empty()
        {
            forms.push(stem.trim_end_matches('-'));
        }
    }
    forms
}

fn tokens(text: &str) -> Vec<Token> {
    let runs = crate::split_words(text);
    let mut offsets = Vec::with_capacity(runs.len());
    let mut at = 0;
    for (run, _) in &runs {
        offsets.push(at);
        at += run.len();
    }
    let mut out: Vec<Token> = Vec::new();
    let mut index = 0;
    while index < runs.len() {
        let (run, is_word) = runs[index];
        if !is_word {
            index += 1;
            continue;
        }
        let word: String = key(run).chars().filter(|ch| *ch != '\'').collect();
        let start = offsets[index];
        // `9:30` and `9.30` are one time. `9.30` closing a sentence would need a space after the dot.
        if let Some(hour) = leading_number(&word).filter(|(_, rest)| rest.is_empty()).map(|(hour, _)| hour)
            && hour < 24
            && let Some((separator, _)) = runs.get(index + 1)
            && matches!(*separator, ":" | ".")
            && let Some((minutes_run, true)) = runs.get(index + 2)
        {
            let minutes_word: String = key(minutes_run).chars().filter(|ch| *ch != '\'').collect();
            let digits: String = minutes_word.chars().take_while(char::is_ascii_digit).collect();
            if digits.len() == 2
                && let Ok(minute) = digits.parse::<u32>()
                && minute < 60
            {
                let rest = minutes_word[digits.len()..].trim_start_matches('-').to_string();
                out.push(Token { word: rest, start, end: offsets[index + 2] + minutes_run.len(), clock: Some((hour, minute)) });
                index += 3;
                continue;
            }
        }
        out.push(Token { word, start, end: start + run.len(), clock: None });
        index += 1;
    }
    out
}

/// `9da` is 9 and `da`.
fn leading_number(word: &str) -> Option<(u32, &str)> {
    let digits = word.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 4 {
        return None;
    }
    let value = word[..digits].parse().ok()?;
    Some((value, word[digits..].trim_start_matches('-')))
}

/// A number said with digits or words, from token `at`: its value in halves (so `yarim` fits)
/// and how many tokens it took.
fn number(tokens: &[Token], at: usize) -> Option<(u32, usize)> {
    let token = tokens.get(at)?;
    if token.clock.is_some() {
        return None;
    }
    let single = |word: &str| -> Option<u32> {
        if let Some((value, rest)) = leading_number(word)
            && (rest.is_empty() || ENDINGS.contains(&rest) || matches!(rest, "am" | "pm"))
        {
            return Some(value);
        }
        strip_ending(word).into_iter().find_map(|form| NUMBER_WORDS.iter().find(|(name, _)| *name == form).map(|(_, value)| *value))
    };
    let first = single(&token.word)?;
    let mut value = first * 2;
    let mut used = 1;
    // `o'n besh`, `yigirma besh`.
    if first % 10 == 0
        && first >= 10
        && let Some(next) = tokens.get(at + 1)
        && let Some(unit) = single(&next.word)
        && unit < 10
        && leading_number(&next.word).is_none()
    {
        value += unit * 2;
        used += 1;
    }
    // `bir yarim soat`, `9 yarimda`.
    if let Some(next) = tokens.get(at + used)
        && strip_ending(&next.word).contains(&"yarim")
    {
        value += 1;
        used += 1;
    }
    Some((value, used))
}

fn unit_minutes(word: &str) -> Option<i64> {
    let bare = word.strip_suffix("dan").unwrap_or(word);
    UNITS.iter().find(|(name, _)| *name == bare || *name == word).map(|(_, minutes)| *minutes)
}

fn weekday_of(word: &str) -> Option<u32> {
    strip_ending(word).into_iter().find_map(|form| WEEKDAYS.iter().find(|(name, _)| *name == form).map(|(_, day)| *day))
}

fn part_of(word: &str) -> Option<Part> {
    PARTS.iter().find(|(name, _)| *name == word).map(|(_, part)| *part)
}

/// Finds a time said in the text, relative to `now`. `None` when there is none, or it does not
/// make a valid time.
pub fn find_spoken_time(text: &str, now: LocalTime) -> Option<SpokenTime> {
    let tokens = tokens(text);
    let mut found = Found::default();
    let mut index = 0;
    while index < tokens.len() {
        let taken = read_at(&tokens, index, &mut found);
        index += taken.max(1);
    }
    if found.used.is_empty() {
        return None;
    }
    let at = resolve(&found, now)?;
    let start = found.used.iter().map(|&at| tokens[at].start).min()?;
    let end = found.used.iter().map(|&at| tokens[at].end).max()?;
    Some(SpokenTime { at, repeat: found.repeat, start, end })
}

/// Reads what token `index` starts and returns how many tokens it took, 0 for none.
fn read_at(tokens: &[Token], index: usize, found: &mut Found) -> usize {
    let word = tokens[index].word.as_str();
    let next = tokens.get(index + 1).map(|token| token.word.as_str()).unwrap_or("");
    let mark = |count: usize, found: &mut Found| {
        found.used.extend(index..index + count);
        count
    };

    if let Some(clock) = tokens[index].clock {
        found.clock = Some(clock);
        let mut taken = 1;
        taken += meridiem_after(tokens, index + 1, found);
        return mark(taken, found);
    }

    // Every day, every week, every Monday.
    if matches!(word, "har" | "kajdiy" | "kajduyu" | "kajdoe" | "kajdiye" | "every" | "po") {
        let after = strip_ending(next);
        if after.iter().any(|form| matches!(*form, "kun" | "kuni" | "den" | "day")) || next == "kunda" {
            found.repeat = Some(Repeat::Daily);
            return mark(2, found);
        }
        if after.iter().any(|form| matches!(*form, "hafta" | "nedelyu" | "week")) {
            found.repeat = Some(Repeat::Weekly);
            return mark(2, found);
        }
        let weekday = weekday_of(next).or_else(|| next.strip_suffix('m').and_then(weekday_of)).or_else(|| {
            next.strip_suffix("am").and_then(|stem| WEEKDAYS.iter().find(|(name, _)| name.starts_with(stem)).map(|(_, day)| *day))
        });
        if let Some(day) = weekday {
            found.repeat = Some(Repeat::Weekly);
            found.weekday = Some(day);
            return mark(2, found);
        }
        return 0;
    }
    if matches!(word, "daily" | "ejednevno" | "harkuni") {
        found.repeat = Some(Repeat::Daily);
        return mark(1, found);
    }
    if matches!(word, "weekly" | "ejenedelno") {
        found.repeat = Some(Repeat::Weekly);
        return mark(1, found);
    }

    // In two hours.
    if matches!(word, "cherez" | "in") {
        if matches!(next, "polchasa") {
            found.relative = Some(30);
            return mark(2, found);
        }
        if word == "in" && next == "half" {
            let unit = tokens.get(index + 3).and_then(|token| unit_minutes(&token.word));
            if matches!(tokens.get(index + 2).map(|token| token.word.as_str()), Some("an" | "a"))
                && let Some(unit) = unit
            {
                found.relative = Some(unit / 2);
                return mark(4, found);
            }
        }
        let (halves, used) = match number(tokens, index + 1) {
            Some(number) => number,
            None if matches!(next, "an" | "a") => (2, 1),
            None => (2, 0),
        };
        if let Some(unit) = tokens.get(index + 1 + used).and_then(|token| unit_minutes(&token.word)) {
            found.relative = Some(i64::from(halves) * unit / 2);
            return mark(2 + used, found);
        }
        // Russian `poltora chasa`.
        if next == "poltora"
            && let Some(unit) = tokens.get(index + 2).and_then(|token| unit_minutes(&token.word))
        {
            found.relative = Some(unit * 3 / 2);
            return mark(3, found);
        }
        return 0;
    }

    // Uzbek: `2 soatdan keyin`, `yarim soatdan so'ng`.
    let (halves, used) = if word == "yarim" { (1, 1) } else { number(tokens, index).unwrap_or((0, 0)) };
    if used > 0
        && let Some(unit_token) = tokens.get(index + used)
        && unit_token.word.ends_with("dan")
        && let Some(unit) = unit_minutes(&unit_token.word)
        && matches!(tokens.get(index + used + 1).map(|token| token.word.as_str()), Some("keyin" | "song" | "kegin"))
    {
        found.relative = Some(i64::from(halves) * unit / 2);
        return mark(used + 2, found);
    }

    // `tushdan keyin` is the afternoon, not a time from now.
    if word == "tushdan" && matches!(next, "keyin" | "song") {
        found.part = Some(Part::Afternoon);
        return mark(2, found);
    }

    if let Some(offset) = DAYS.iter().find(|(name, _)| strip_ending(word).contains(name)).map(|(_, offset)| *offset) {
        found.day_offset = Some(offset);
        if word == "tonight" {
            found.part = Some(Part::Evening);
        }
        return mark(1, found);
    }
    if matches!(word, "keyingi" | "next" | "sleduyushiy" | "sleduyushchiy" | "sleduyushuyu") && weekday_of(next).is_some() {
        found.next = true;
        return mark(1, found);
    }
    if let Some(day) = weekday_of(word) {
        found.weekday = Some(day);
        // `dushanba kuni`.
        let taken = if matches!(next, "kuni") { 2 } else { 1 };
        return mark(taken, found);
    }
    if let Some(part) = part_of(word) {
        found.part = Some(part);
        // `this evening`: the `this` is part of it.
        return mark(1, found);
    }
    if word == "this" && part_of(next).is_some() {
        found.day_offset.get_or_insert(0);
        return mark(1, found);
    }

    // At a time: `soat 9 da`, `в 9`, `at 9 pm`.
    if matches!(word, "soat" | "v" | "k" | "at" | "vo") {
        if let Some(clock) = tokens.get(index + 1).and_then(|token| token.clock) {
            found.clock = Some(clock);
            let taken = 2 + meridiem_after(tokens, index + 2, found);
            return mark(taken, found);
        }
        if let Some((halves, used)) = number(tokens, index + 1)
            && halves / 2 < 24
        {
            found.clock = Some((halves / 2, (halves % 2) * 30));
            // `at 7pm` said as one word.
            if let Some((_, rest)) = leading_number(&tokens[index + used].word)
                && matches!(rest, "am" | "pm")
            {
                found.meridiem = Some(rest == "pm");
            }
            let mut taken = 1 + used;
            // `soat 9 da`.
            if matches!(tokens.get(index + taken).map(|token| token.word.as_str()), Some("da" | "ga" | "gacha")) {
                taken += 1;
            }
            taken += meridiem_after(tokens, index + taken, found);
            return mark(taken, found);
        }
        return 0;
    }
    // A bare `9am`, `9 pm`, `9da` beside a day or a part of the day.
    if let Some((hour, rest)) = leading_number(word)
        && hour > 0
        && hour < 24
    {
        if matches!(rest, "am" | "pm") {
            found.clock = Some((hour, 0));
            found.meridiem = Some(rest == "pm");
            return mark(1, found);
        }
        if rest.is_empty() && matches!(next, "am" | "pm") {
            found.clock = Some((hour, 0));
            found.meridiem = Some(next == "pm");
            return mark(2, found);
        }
        let near_day = index > 0 && found.used.contains(&(index - 1));
        if near_day && matches!(rest, "da" | "ga") {
            found.clock = Some((hour, 0));
            return mark(1, found);
        }
        if near_day && rest.is_empty() && matches!(next, "da" | "ga") {
            found.clock = Some((hour, 0));
            return mark(2, found);
        }
    }
    0
}

/// am or pm, or `утра` and `вечера`, right after a time.
fn meridiem_after(tokens: &[Token], at: usize, found: &mut Found) -> usize {
    match tokens.get(at).map(|token| token.word.as_str()) {
        Some("am") => {
            found.meridiem = Some(false);
            1
        }
        Some("pm") => {
            found.meridiem = Some(true);
            1
        }
        Some(word) if matches!(word, "da" | "ga") && found.clock.is_some() => 1,
        Some(word) => match part_of(word) {
            Some(part) => {
                found.part = Some(part);
                1
            }
            None => 0,
        },
        None => 0,
    }
}

fn resolve(found: &Found, now: LocalTime) -> Option<LocalTime> {
    if let Some(minutes) = found.relative {
        if minutes <= 0 {
            return None;
        }
        return Some(LocalTime::from_minutes(now.minutes() + minutes));
    }
    let (mut hour, minute) = match found.clock {
        Some((hour, minute)) => (clock_hour(hour, found)?, minute),
        None => (found.part.map_or(9, Part::default_hour), 0),
    };
    let bare =
        found.repeat.is_none() && found.meridiem.is_none() && found.part.is_none() && found.day_offset.is_none() && found.weekday.is_none();
    // `soat 8 da` said in the afternoon is tonight, not tomorrow morning.
    if bare && found.clock.is_some() && (7..12).contains(&hour) && now.at(hour, minute) <= now && now.at(hour + 12, minute) > now {
        hour += 12;
    }
    let today = now.at(hour, minute);
    let at = if let Some(day) = found.weekday {
        let ahead = (i64::from(day) - i64::from(now.weekday())).rem_euclid(7);
        let candidate = today.with_days(ahead);
        if ahead == 0 && (found.next || candidate <= now) { candidate.with_days(7) } else { candidate }
    } else if let Some(offset) = found.day_offset {
        today.with_days(offset)
    } else if today > now {
        today
    } else {
        today.with_days(1)
    };
    // `bugun soat 8` said at ten: it has gone, so it is not a reminder.
    (at > now).then_some(at)
}

fn clock_hour(hour: u32, found: &Found) -> Option<u32> {
    if hour > 23 {
        return None;
    }
    let hour = match (found.meridiem, found.part) {
        (Some(true), _) if hour < 12 => hour + 12,
        (Some(false), _) if hour == 12 => 0,
        (Some(_), _) => hour,
        (None, Some(Part::Afternoon | Part::Evening)) if hour < 12 => hour + 12,
        (None, Some(Part::Night)) if (6..12).contains(&hour) => hour + 12,
        (None, Some(Part::Noon)) if hour < 6 => hour + 12,
        (None, Some(_)) => hour,
        // A reminder at 3 means the afternoon: hardly anyone sets one for three at night.
        (None, None) if (1..=6).contains(&hour) => hour + 12,
        (None, None) => hour,
    };
    Some(hour)
}

/// Howard Hinnant's algorithm: days since 1970-01-01 for a date.
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_index + 2) / 5 + 1) as u32;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year as i32, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Friday 19 December 2026, 14:20.
    const NOW: LocalTime = LocalTime { year: 2026, month: 12, day: 19, hour: 14, minute: 20 };

    fn at(text: &str) -> Option<LocalTime> {
        find_spoken_time(text, NOW).map(|found| found.at)
    }

    fn t(month: u32, day: u32, hour: u32, minute: u32) -> Option<LocalTime> {
        Some(LocalTime::new(2026, month, day, hour, minute))
    }

    #[test]
    fn the_calendar_arithmetic_is_right() {
        assert_eq!(NOW.weekday(), 5, "19 December 2026 is a Saturday");
        assert_eq!(LocalTime::new(1970, 1, 1, 0, 0).weekday(), 3);
        assert_eq!(LocalTime::new(2026, 12, 31, 23, 50).with_days(1), LocalTime::new(2027, 1, 1, 23, 50));
        assert_eq!(LocalTime::new(2028, 2, 28, 0, 0).with_days(1), LocalTime::new(2028, 2, 29, 0, 0));
        assert_eq!(LocalTime::from_minutes(LocalTime::new(2026, 12, 31, 23, 50).minutes() + 20), LocalTime::new(2027, 1, 1, 0, 10));
    }

    #[test]
    fn uzbek_days_and_hours() {
        assert_eq!(at("Ertaga soat 9 da bozorga borish"), t(12, 20, 9, 0));
        assert_eq!(at("ertaga soat 9da"), t(12, 20, 9, 0));
        assert_eq!(at("Ertaga soat 9:30 da uchrashuv"), t(12, 20, 9, 30));
        assert_eq!(at("ertaga soat 9 yarimda"), t(12, 20, 9, 30));
        assert_eq!(at("Ertaga soat toʻqqizda"), t(12, 20, 9, 0));
        assert_eq!(at("Эртага соат 9 да дорини ичиш"), t(12, 20, 9, 0));
        assert_eq!(at("Ertaga ertalab onamga qoʻngʻiroq"), t(12, 20, 9, 0));
        assert_eq!(at("Bugun kechqurun soat 7 da"), t(12, 19, 19, 0));
        assert_eq!(at("bugun kechqurun"), t(12, 19, 19, 0));
        assert_eq!(at("Indinga soat 15:00 da"), t(12, 21, 15, 0));
        assert_eq!(at("ertaga tushdan keyin"), t(12, 20, 15, 0));
        assert_eq!(at("Ertaga soat 21 da"), t(12, 20, 21, 0));
        assert_eq!(at("Ertaga 10 da"), t(12, 20, 10, 0));
    }

    #[test]
    fn uzbek_time_from_now() {
        assert_eq!(at("2 soatdan keyin non olish"), t(12, 19, 16, 20));
        assert_eq!(at("ikki soatdan keyin"), t(12, 19, 16, 20));
        assert_eq!(at("yarim soatdan keyin"), t(12, 19, 14, 50));
        assert_eq!(at("bir yarim soatdan soʻng"), t(12, 19, 15, 50));
        assert_eq!(at("15 daqiqadan keyin"), t(12, 19, 14, 35));
        assert_eq!(at("oʻn besh daqiqadan keyin"), t(12, 19, 14, 35));
        assert_eq!(at("3 kundan keyin"), t(12, 22, 14, 20));
    }

    #[test]
    fn uzbek_weekdays_and_the_2026_letters() {
        assert_eq!(at("Dushanba kuni soat 10 da yigʻilish"), t(12, 21, 10, 0));
        assert_eq!(at("duşanba soat 10 da"), t(12, 21, 10, 0));
        assert_eq!(at("Juma kuni"), t(12, 25, 9, 0));
        assert_eq!(at("shanba kechqurun"), t(12, 19, 19, 0), "today is Saturday and the evening is still ahead");
        assert_eq!(at("shanba ertalab"), t(12, 26, 9, 0), "the morning has gone, so next week");
        assert_eq!(at("keyingi shanba"), t(12, 26, 9, 0));
        assert_eq!(at("chorşanbaga"), t(12, 23, 9, 0));
    }

    #[test]
    fn russian() {
        assert_eq!(at("через 2 часа позвонить"), t(12, 19, 16, 20));
        assert_eq!(at("Через два часа"), t(12, 19, 16, 20));
        assert_eq!(at("через час"), t(12, 19, 15, 20));
        assert_eq!(at("через полчаса"), t(12, 19, 14, 50));
        assert_eq!(at("через 10 минут"), t(12, 19, 14, 30));
        assert_eq!(at("через 3 дня"), t(12, 22, 14, 20));
        assert_eq!(at("Завтра в 9 утра"), t(12, 20, 9, 0));
        assert_eq!(at("завтра в 7 вечера"), t(12, 20, 19, 0));
        assert_eq!(at("послезавтра в 18:30"), t(12, 21, 18, 30));
        assert_eq!(at("сегодня вечером"), t(12, 19, 19, 0));
        assert_eq!(at("в понедельник в 10"), t(12, 21, 10, 0));
        assert_eq!(at("в пятницу"), t(12, 25, 9, 0));
    }

    #[test]
    fn english() {
        assert_eq!(at("Tomorrow at 9 call the bank"), t(12, 20, 9, 0));
        assert_eq!(at("tomorrow at 9:15 am"), t(12, 20, 9, 15));
        assert_eq!(at("tomorrow at 7pm"), t(12, 20, 19, 0));
        assert_eq!(at("tomorrow 7 pm"), t(12, 20, 19, 0));
        assert_eq!(at("tomorrow morning"), t(12, 20, 9, 0));
        assert_eq!(at("this evening"), t(12, 19, 19, 0));
        assert_eq!(at("tonight"), t(12, 19, 19, 0));
        assert_eq!(at("in 2 hours"), t(12, 19, 16, 20));
        assert_eq!(at("in an hour"), t(12, 19, 15, 20));
        assert_eq!(at("in half an hour"), t(12, 19, 14, 50));
        assert_eq!(at("in 20 minutes"), t(12, 19, 14, 40));
        assert_eq!(at("next monday at 10"), t(12, 21, 10, 0));
        assert_eq!(at("at 12 am"), t(12, 20, 0, 0));
    }

    #[test]
    fn a_time_alone_is_the_next_time_it_comes() {
        assert_eq!(at("soat 16:00 da"), t(12, 19, 16, 0));
        assert_eq!(at("soat 9 da"), t(12, 19, 21, 0), "nine in the morning has gone, so the evening");
        assert_eq!(at("soat 13 da"), t(12, 20, 13, 0), "said in 24 hours, it is tomorrow");
        assert_eq!(at("soat 3 da"), t(12, 19, 15, 0), "three means the afternoon");
        assert_eq!(at("в 18:00"), t(12, 19, 18, 0));
        assert_eq!(at("at 8"), t(12, 19, 20, 0));
    }

    #[test]
    fn repeats() {
        let daily = find_spoken_time("Har kuni soat 8 da dori ichish", NOW).unwrap();
        assert_eq!((daily.at, daily.repeat), (LocalTime::new(2026, 12, 20, 8, 0), Some(Repeat::Daily)));
        let weekly = find_spoken_time("har dushanba ertalab hisobot", NOW).unwrap();
        assert_eq!((weekly.at, weekly.repeat), (LocalTime::new(2026, 12, 21, 9, 0), Some(Repeat::Weekly)));
        let russian = find_spoken_time("каждый день в 21:00", NOW).unwrap();
        assert_eq!((russian.at, russian.repeat), (LocalTime::new(2026, 12, 19, 21, 0), Some(Repeat::Daily)));
        let english = find_spoken_time("every week on friday", NOW).unwrap();
        assert_eq!(english.repeat, Some(Repeat::Weekly));
        assert_eq!(find_spoken_time("har hafta", NOW).unwrap().repeat, Some(Repeat::Weekly));
        assert_eq!(find_spoken_time("every monday at 9", NOW).unwrap().at, LocalTime::new(2026, 12, 21, 9, 0));
        assert_eq!(find_spoken_time("каждый понедельник", NOW).unwrap().repeat, Some(Repeat::Weekly));
        assert_eq!(Repeat::parse(Repeat::Weekly.as_str()), Some(Repeat::Weekly));
    }

    #[test]
    fn the_span_says_where_the_time_was_said() {
        let text = "Ertaga soat 9 da bozorga borish";
        let found = find_spoken_time(text, NOW).unwrap();
        assert_eq!(&text[found.start..found.end], "Ertaga soat 9 da");
        let text = "Onamga qoʻngʻiroq qilish, 2 soatdan keyin.";
        let found = find_spoken_time(text, NOW).unwrap();
        assert_eq!(&text[found.start..found.end], "2 soatdan keyin");
    }

    #[test]
    fn notes_without_a_time_have_none() {
        for text in [
            "Non, sut, tuxum",
            "Kitobni oʻqib chiqish kerak",
            "3 ta olma va 2 ta non",
            "Yozma 0.4.0 chiqdi",
            "Uchrashuv haqida gaplashdik",
            "Купить хлеб и молоко",
            "Call mom about the trip",
            "Bu soatni tuzatish kerak",
            "Он сказал в 2026 году",
            "Telefon raqami 90 123 45 67",
            "Biz 2 soat gaplashdik",
            "I live in Tashkent",
            "Сходить в магазин и к врачу",
            "Har doim shunday",
        ] {
            assert_eq!(find_spoken_time(text, NOW), None, "{text}");
        }
    }

    #[test]
    fn a_time_already_gone_today_is_not_a_reminder() {
        assert_eq!(at("bugun soat 9 da"), None);
        assert_eq!(at("bugun ertalab"), None);
        assert_eq!(at("soat 25 da"), None);
    }
}
