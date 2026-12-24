//! The time of day: the clock and the time zone, and a [`FakeClock`].
//!
//! Every time zone there is comes with DACOS (`zones.txt`, 12 KB): for each
//! its name and the rule it keeps now, as the time zone database writes it.
//! What zones did in past years is left out, which is most of that database:
//! DACOS shows the present. The file is made from the Mac's own database,
//! version 2026f: the names in its `zone.tab`, and the last line of each
//! zone's file. Compared with the whole database at 5.7 million moments up to
//! 2045 (2026-12-19), three zones differ, by an hour, because the database has
//! exceptions there that no rule can say: Havana until March 2027, and Gaza
//! and Hebron for parts of the years from October 2036.

/// A name and a rule on each line, in order of the names.
const ZONES: &str = include_str!("zones.txt");

const DAY: i64 = 86_400;

/// The clock is not believed when it reads earlier than this: 2026-12-01,
/// before DACOS had played anything. A player whose clock was never set
/// starts in some year long gone.
pub const FLOOR: u32 = 1_796_083_200;

/// The years that can be chosen, from the first the clock is believed in.
pub const YEARS: std::ops::RangeInclusive<i32> = 2026..=2045;

/// The names of all time zones ("Asia/Jerusalem"), in order.
pub fn zones() -> impl Iterator<Item = &'static str> {
    ZONES
        .lines()
        .filter_map(|line| Some(line.split_once(' ')?.0))
}

/// The parts of the world the zones are sorted by, as the database and as
/// people call them.
pub const REGIONS: [(&str, &str); 10] = [
    ("Africa", "Africa"),
    ("America", "America"),
    ("Antarctica", "Antarctica"),
    ("Arctic", "Arctic"),
    ("Asia", "Asia"),
    ("Atlantic", "Atlantic Ocean"),
    ("Australia", "Australia"),
    ("Europe", "Europe"),
    ("Indian", "Indian Ocean"),
    ("Pacific", "Pacific Ocean"),
];

/// The zone's place as it is shown: "New York", or "Knox, Indiana".
pub fn place(zone: &str) -> String {
    let mut parts = zone.split('/').skip(1);
    let first = parts.next().unwrap_or(zone);
    match parts.next() {
        Some(town) => format!("{town}, {first}"),
        None => first.to_string(),
    }
    .replace('_', " ")
}

/// How far a time zone is ahead of UTC, and when that changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    standard_s: i32,
    summer: Option<Summer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Summer {
    offset_s: i32,
    starts: Change,
    ends: Change,
}

/// The `week`th such weekday of a month (5: the last), so many seconds after
/// its midnight, by the clock as it stood until then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Change {
    month: u32,
    week: i64,
    weekday: i64,
    at_s: i64,
}

impl Rule {
    /// The rule of a zone, by its name.
    pub fn of(zone: &str) -> Option<Rule> {
        let line = ZONES
            .lines()
            .find(|line| line.split_once(' ').is_some_and(|(name, _)| name == zone))?;
        Rule::parse(line.split_once(' ')?.1)
    }

    /// Reads a rule as the database writes it: `IST-2IDT,M3.4.4/26,M10.5.0`.
    fn parse(text: &str) -> Option<Rule> {
        let mut parts = text.split(',');
        let zone = skip_name(parts.next()?)?;
        let end = zone
            .find(|c: char| c.is_ascii_alphabetic() || c == '<')
            .unwrap_or(zone.len());
        // It is written the other way about: how far UTC is ahead.
        let standard_s = -seconds(&zone[..end])? as i32;
        let summer = match (&zone[end..], parts.next(), parts.next()) {
            ("", None, None) => None,
            (name, Some(starts), Some(ends)) => {
                let offset_s = match skip_name(name)? {
                    "" => standard_s + 3600,
                    own => -seconds(own)? as i32,
                };
                Some(Summer {
                    offset_s,
                    starts: Change::parse(starts)?,
                    ends: Change::parse(ends)?,
                })
            }
            _ => return None,
        };
        Some(Rule { standard_s, summer })
    }

    /// Seconds ahead of UTC at a time.
    pub fn offset_s(&self, utc: u32) -> i32 {
        let Some(summer) = self.summer else {
            return self.standard_s;
        };
        let utc = i64::from(utc);
        let (year, ..) = date((utc + i64::from(self.standard_s)).div_euclid(DAY));
        let starts = summer.starts.in_year(year) - i64::from(self.standard_s);
        let ends = summer.ends.in_year(year) - i64::from(summer.offset_s);
        let is_summer = if starts < ends {
            (starts..ends).contains(&utc)
        } else {
            // South of the equator, where it lasts over the new year.
            !(ends..starts).contains(&utc)
        };
        if is_summer {
            summer.offset_s
        } else {
            self.standard_s
        }
    }
}

impl Change {
    fn parse(text: &str) -> Option<Change> {
        let (day, at_s) = match text.split_once('/') {
            Some((day, at)) => (day, seconds(at)?),
            None => (text, 2 * 3600),
        };
        let mut numbers = day.strip_prefix('M')?.split('.').map(str::parse::<i64>);
        let mut next = || numbers.next()?.ok();
        Some(Change {
            month: next()? as u32,
            week: next()?,
            weekday: next()?,
            at_s,
        })
    }

    /// Seconds since 1970 by the local clock.
    fn in_year(&self, year: i32) -> i64 {
        let first = days(year, self.month, 1);
        // 1970-01-01 was a Thursday; 0 is Sunday.
        let until = (self.weekday - (first + 4)).rem_euclid(7);
        let mut day = until + 7 * (self.week - 1);
        if day >= i64::from(month_length(year, self.month)) {
            day -= 7;
        }
        (first + day) * DAY + self.at_s
    }
}

/// What comes after the name a rule starts with: letters, or anything
/// between angle brackets.
fn skip_name(text: &str) -> Option<&str> {
    match text.strip_prefix('<') {
        Some(inside) => Some(inside.split_once('>')?.1),
        None => Some(text.trim_start_matches(|c: char| c.is_ascii_alphabetic())),
    }
}

/// `-5:30` in seconds.
fn seconds(text: &str) -> Option<i64> {
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text),
    };
    let mut total = 0;
    for (part, worth) in text.split(':').zip([3600, 60, 1]) {
        total += part.parse::<i64>().ok()? * worth;
    }
    Some(sign * total)
}

/// Days from 1970-01-01 to a date.
fn days(year: i32, month: u32, day: u32) -> i64 {
    // Counted in years that start in March, so that the odd day is the last.
    let (month, day) = (i64::from(month), i64::from(day));
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// The year, month and day so many days after 1970-01-01.
fn date(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let m = (5 * of_year + 2) / 153;
    let day = (of_year - (153 * m + 2) / 5 + 1) as u32;
    let month = if m < 10 { m + 3 } else { m - 9 } as u32;
    (
        (year + era * 400) as i32 + i32::from(month <= 2),
        month,
        day,
    )
}

pub fn month_length(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A moment as a clock and a calendar on the wall show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Local {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    /// 1 to 31.
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Local {
    pub fn at(utc: u32, offset_s: i32) -> Local {
        let local = i64::from(utc) + i64::from(offset_s);
        let (year, month, day) = date(local.div_euclid(DAY));
        let second = local.rem_euclid(DAY) as u32;
        Local {
            year,
            month,
            day,
            hour: second / 3600,
            minute: second / 60 % 60,
            second: second % 60,
        }
    }

    /// The moment that is shown as this in a place `offset_s` ahead of UTC
    /// at the time it is asked about.
    pub fn to_utc(self, offset_s: impl Fn(u32) -> i32) -> u32 {
        // A day that the month has not got is its last.
        let day = self.day.min(month_length(self.year, self.month));
        let local = days(self.year, self.month, day) * DAY
            + i64::from(self.hour * 3600 + self.minute * 60 + self.second);
        let back = |offset: i32| (local - i64::from(offset)).clamp(0, i64::from(u32::MAX)) as u32;
        // The offset depends on the moment and the moment on the offset:
        // the second guess is right but for the hour that a change skips.
        back(offset_s(back(offset_s(back(0)))))
    }
}

/// How the hours of a day are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hours {
    #[default]
    TwentyFour,
    Twelve,
}

impl Hours {
    /// The hour's figure alone: midnight and noon are 12 to those who count
    /// to twelve.
    fn figure(self, hour: u32) -> u32 {
        match self {
            Hours::TwentyFour => hour,
            Hours::Twelve => (hour + 11) % 12 + 1,
        }
    }

    /// An hour by itself, `20` or `8 PM`.
    pub fn hour(self, hour: u32) -> String {
        format!("{}{}", self.figure(hour), self.half(hour))
    }

    /// `20:15`, or `8:15 PM`.
    pub fn time(self, hour: u32, minute: u32) -> String {
        format!("{}{}", self.short(hour, minute), self.half(hour))
    }

    /// `20:15`, or `8:15`: for the status bar, where there is no room for
    /// more, and where phones leave it out too.
    pub fn short(self, hour: u32, minute: u32) -> String {
        format!("{}:{minute:02}", self.figure(hour))
    }

    fn half(self, hour: u32) -> &'static str {
        match self {
            Hours::TwentyFour => "",
            Hours::Twelve if hour < 12 => " AM",
            Hours::Twelve => " PM",
        }
    }
}

/// How the clock stands. It changes once a minute, or when it is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The start of this minute.
    pub utc: u32,
    /// How far local time is ahead of UTC.
    pub offset_s: i32,
    /// The zone that was chosen, if one was.
    pub zone: Option<String>,
}

impl State {
    /// The clock has been set, and what it says can be shown.
    pub fn is_set(&self) -> bool {
        self.utc >= FLOOR
    }

    pub fn local(&self) -> Local {
        Local::at(self.utc, self.offset_s)
    }

    /// `9:07`, or nothing from a clock that was never set.
    pub fn text(&self) -> Option<String> {
        self.text_in(Hours::TwentyFour)
    }

    /// The same, or `9:07 AM`.
    pub fn text_in(&self, hours: Hours) -> Option<String> {
        let Local { hour, minute, .. } = self.local();
        self.is_set().then(|| hours.time(hour, minute))
    }

    /// The same for the status bar.
    pub fn short(&self, hours: Hours) -> Option<String> {
        let Local { hour, minute, .. } = self.local();
        self.is_set().then(|| hours.short(hour, minute))
    }
}

/// The clock, as the interface uses it.
pub trait Clock {
    /// How it stands now.
    fn state(&self) -> State;
    /// Lets time pass.
    fn tick(&mut self, elapsed_ms: u32);
    /// Sets it to what is on the wall, by the zone it has.
    fn set(&mut self, to: Local);
    fn set_zone(&mut self, zone: &str);
}

/// A clock that only counts what it is ticked by, for the simulator and for
/// tests.
#[derive(Debug, Clone)]
pub struct FakeClock {
    now_ms: u64,
    /// For as long as no zone has been chosen.
    offset_s: i32,
    zone: Option<(String, Rule)>,
}

impl FakeClock {
    pub fn new(utc: u32, offset_s: i32) -> FakeClock {
        FakeClock {
            now_ms: u64::from(utc) * 1000,
            offset_s,
            zone: None,
        }
    }

    fn offset_at(&self, utc: u32) -> i32 {
        self.zone
            .as_ref()
            .map_or(self.offset_s, |(_, rule)| rule.offset_s(utc))
    }
}

impl Clock for FakeClock {
    fn state(&self) -> State {
        let utc = (self.now_ms / 60_000 * 60) as u32;
        State {
            utc,
            offset_s: self.offset_at(utc),
            zone: self.zone.as_ref().map(|(name, _)| name.clone()),
        }
    }

    fn tick(&mut self, elapsed_ms: u32) {
        self.now_ms += u64::from(elapsed_ms);
    }

    fn set(&mut self, to: Local) {
        self.now_ms = u64::from(to.to_utc(|utc| self.offset_at(utc))) * 1000;
    }

    fn set_zone(&mut self, zone: &str) {
        if let Some(rule) = Rule::of(zone) {
            self.zone = Some((zone.to_string(), rule));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-19 18:15 UTC.
    const NOW: u32 = 1_797_704_100;

    fn utc(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> u32 {
        (days(year, month, day) * DAY) as u32 + hour * 3600 + minute * 60
    }

    #[test]
    fn every_zone_has_a_rule_a_region_and_a_place() {
        let names: Vec<_> = zones().collect();
        assert_eq!(names.len(), 418);
        assert!(names.is_sorted());
        for name in &names {
            let rule = Rule::of(name).unwrap_or_else(|| panic!("{name} has no rule"));
            assert!(rule.offset_s(NOW).abs() <= 14 * 3600, "{name}");
            let region = name.split('/').next().unwrap();
            assert!(REGIONS.iter().any(|(r, _)| *r == region), "{name}");
        }
        assert_eq!(place("America/New_York"), "New York");
        assert_eq!(place("America/Indiana/Knox"), "Knox, Indiana");
        assert_eq!(Rule::of("Asia/Nowhere"), None);
    }

    #[test]
    fn summer_time_comes_and_goes_to_the_second() {
        let offset = |zone: &str, at: u32| Rule::of(zone).unwrap().offset_s(at);
        // Israel: the Friday before the last Sunday of March, at 2:00,
        // written as 26:00 of the Thursday; back on October's last Sunday.
        let on = utc(2027, 3, 26, 0, 0);
        assert_eq!(offset("Asia/Jerusalem", on - 1), 2 * 3600);
        assert_eq!(offset("Asia/Jerusalem", on), 3 * 3600);
        let off = utc(2027, 10, 30, 23, 0);
        assert_eq!(offset("Asia/Jerusalem", off - 1), 3 * 3600);
        assert_eq!(offset("Asia/Jerusalem", off), 2 * 3600);
        // Where summer is over the new year, and by half an hour.
        assert_eq!(offset("Australia/Lord_Howe", NOW), 11 * 3600);
        assert_eq!(offset("Australia/Lord_Howe", utc(2027, 7, 1, 0, 0)), 37_800);
        // Never, and not by whole hours.
        assert_eq!(offset("Asia/Kathmandu", NOW), 20_700);
        assert_eq!(offset("America/New_York", NOW), -5 * 3600);
    }

    #[test]
    fn a_moment_is_shown_and_found_again() {
        let there = Local::at(NOW, 2 * 3600);
        assert_eq!(
            (there.year, there.month, there.day, there.hour, there.minute),
            (2026, 12, 19, 20, 15)
        );
        for zone in ["Asia/Jerusalem", "America/New_York", "Pacific/Auckland"] {
            let rule = Rule::of(zone).unwrap();
            // Every seven hours and a bit for three years, leap day and all.
            for at in (NOW..NOW + 3 * 366 * 86_400).step_by(25_261) {
                let offset = rule.offset_s(at);
                let back = Local::at(at, offset).to_utc(|utc| rule.offset_s(utc));
                // An hour comes twice when summer ends: either is right.
                assert!(
                    back == at || back.abs_diff(at) == 3600,
                    "{zone} {at} {back}"
                );
            }
        }
        // The 31st, with the month turned to February.
        let local = Local {
            month: 2,
            day: 31,
            ..there
        };
        assert_eq!(Local::at(local.to_utc(|_| 0), 0).day, 28);
    }

    #[test]
    fn a_clock_that_was_never_set_shows_nothing() {
        // As the player's read on 2026-12-19.
        let mut clock = FakeClock::new(1_583_178_083, 2 * 3600);
        assert!(!clock.state().is_set());
        assert_eq!(clock.state().text(), None);
        clock.set(Local::at(NOW, 2 * 3600));
        assert_eq!(clock.state().text().as_deref(), Some("20:15"));
        clock.set_zone("America/New_York");
        assert_eq!(clock.state().text().as_deref(), Some("13:15"));
        clock.set_zone("Asia/Nowhere");
        assert_eq!(clock.state().zone.as_deref(), Some("America/New_York"));
        clock.tick(60_000);
        assert_eq!(clock.state().text().as_deref(), Some("13:16"));
    }

    #[test]
    fn hours_are_counted_to_twelve_or_to_twenty_four() {
        for (hour, says) in [
            (0, "12:05 AM"),
            (1, "1:05 AM"),
            (11, "11:05 AM"),
            (12, "12:05 PM"),
            (13, "1:05 PM"),
            (23, "11:05 PM"),
        ] {
            assert_eq!(Hours::Twelve.time(hour, 5), says);
            assert_eq!(Hours::TwentyFour.time(hour, 5), format!("{hour}:05"));
        }
        assert_eq!(Hours::Twelve.hour(20), "8 PM");
        assert_eq!(Hours::Twelve.short(20, 15), "8:15");
        assert_eq!(Hours::TwentyFour.hour(20), "20");
    }
}
