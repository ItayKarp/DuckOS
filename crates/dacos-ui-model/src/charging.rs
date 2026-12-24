//! How far the battery is charged: a choice in Settings.
//!
//! A battery that is kept full wears out sooner. So charging can be held at
//! 80%, always, or but for the time before the listener usually begins to
//! listen (Smart). When that is, is learnt from the plays: the hours of the
//! day in which this listener plays a lot, by their own average and not by
//! anybody else's.

use std::collections::VecDeque;

use crate::clock::{Hours, State};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChargeLimit {
    #[default]
    Off,
    Eighty,
    Smart,
}

impl ChargeLimit {
    pub const ALL: [ChargeLimit; 3] = [ChargeLimit::Off, ChargeLimit::Eighty, ChargeLimit::Smart];

    /// Its name in Settings, and in the file it is kept in.
    pub fn name(self) -> &'static str {
        match self {
            ChargeLimit::Off => "Off",
            ChargeLimit::Eighty => "80%",
            ChargeLimit::Smart => "Smart",
        }
    }

    pub fn named(name: &str) -> Option<ChargeLimit> {
        Self::ALL.into_iter().find(|limit| limit.name() == name)
    }
}

/// Whatever can stop the charging and let it go on.
pub trait Charger {
    /// Asked after every reading of the battery, also when nothing changed:
    /// a cable that goes in can undo it.
    fn allow(&mut self, charging: bool);
}

/// Charging stops here,
const HELD_AT: u8 = 80;
/// and goes on when it has fallen to this. Between the two it stays as it
/// was, or it would stop and go on all the time.
const AGAIN_AT: u8 = 75;
/// The last fifth is begun this long before it is wanted. On the player the
/// charge rose by 1% in 5 to 6 minutes between 94 and 97% (2026-12-20).
const FILL_MIN: u32 = 150;
/// A pause between two times of listening that is shorter than this is none.
const SHORT_H: usize = 3;
/// How far back plays count.
const WINDOW_DAYS: i64 = 28;
/// On so many days something must have been played before an average means
/// anything.
pub const LEARNT_DAYS: usize = 7;

const HOUR: i64 = 3_600;

/// When the listener listens: how long in each hour of each of the last days.
#[derive(Debug, Clone, Default)]
pub struct Habit {
    /// The day's number, and the seconds in each of its hours.
    days: VecDeque<(i64, [u16; 24])>,
}

impl Habit {
    /// From what was played: when it began, and for how many seconds.
    pub fn of(plays: impl IntoIterator<Item = (u32, u16)>, now: u32, offset_s: i32) -> Habit {
        let mut habit = Habit::default();
        let from = i64::from(now) - WINDOW_DAYS * 24 * HOUR;
        for (began, seconds) in plays {
            if i64::from(began) >= from && began <= now {
                habit.add(began, offset_s, seconds.into());
            }
        }
        habit
    }

    fn add(&mut self, began: u32, offset_s: i32, seconds: u32) {
        let mut at = i64::from(began) + i64::from(offset_s);
        let end = at + i64::from(seconds);
        while at < end {
            let next = ((at.div_euclid(HOUR) + 1) * HOUR).min(end);
            let day = at.div_euclid(24 * HOUR);
            let hour = (at.rem_euclid(24 * HOUR) / HOUR) as usize;
            let known = self.days.iter().rposition(|(known, _)| *known == day);
            let known = known.unwrap_or_else(|| {
                self.days.push_back((day, [0; 24]));
                self.days.len() - 1
            });
            let heard = &mut self.days[known].1[hour];
            *heard = (*heard + (next - at) as u16).min(HOUR as u16);
            at = next;
        }
        if let Some(last) = self.days.iter().map(|(day, _)| *day).max() {
            self.days.retain(|(day, _)| *day > last - WINDOW_DAYS);
        }
    }

    /// The hours in which this listener usually listens: at least half as
    /// much as in an average hour of their day. `None` while too little is
    /// known.
    fn busy(&self) -> Option<[bool; 24]> {
        if self.days.len() < LEARNT_DAYS {
            return None;
        }
        let mut heard = [0u32; 24];
        for (_, day) in &self.days {
            for (sum, &seconds) in heard.iter_mut().zip(day) {
                *sum += u32::from(seconds);
            }
        }
        let all: u32 = heard.iter().sum();
        let mut busy = heard.map(|sum| sum * 24 * 2 >= all);
        // Short pauses are part of the time around them.
        let often = busy;
        for hour in (0..24).filter(|&h| often[h] && !often[(h + 1) % 24]) {
            let pause = (1..24).take_while(|n| !often[(hour + n) % 24]).count();
            if pause < SHORT_H {
                for n in 1..=pause {
                    busy[(hour + n) % 24] = true;
                }
            }
        }
        Some(busy)
    }
}

/// What Smart does about the charge now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// So many days are known, too few.
    Learning(usize),
    /// Nothing can be planned by a clock that is not set.
    NoClock,
    /// There is no hour long quiet enough to fill it in.
    NeverQuiet,
    /// It is to be full at this hour of the day, and may be filled `now`.
    FullBy { hour: u32, now: bool },
}

impl Plan {
    pub fn of(habit: &Habit, clock: Option<&State>) -> Plan {
        let Some(busy) = habit.busy() else {
            return Plan::Learning(habit.days.len());
        };
        let Some(clock) = clock.filter(|clock| clock.is_set()) else {
            return Plan::NoClock;
        };
        let local = clock.local();
        let here = local.hour as usize;
        // The next hour that is busy after a quiet one.
        let begins = (1..=24).find(|n| busy[(here + n) % 24] && !busy[(here + n - 1) % 24]);
        let Some(hours) = begins else {
            return Plan::NeverQuiet;
        };
        let left = hours as u32 * 60 - local.minute;
        Plan::FullBy {
            hour: ((here + hours) % 24) as u32,
            now: !busy[here] && left <= FILL_MIN,
        }
    }

    /// As Settings says it.
    pub fn says(self, hours: Hours) -> String {
        match self {
            Plan::Learning(days) => format!("Learning: {days} of {LEARNT_DAYS} days"),
            Plan::NoClock => "Set the clock first".to_string(),
            Plan::NeverQuiet => "Stays at 80%".to_string(),
            Plan::FullBy { hour, .. } => {
                let when = match hours {
                    Hours::Twelve => hours.hour(hour),
                    Hours::TwentyFour => hours.time(hour, 0),
                };
                format!("80%, full by {when}")
            }
        }
    }
}

pub(crate) struct Charging {
    pub limit: ChargeLimit,
    pub keep: Box<dyn Fn(ChargeLimit)>,
    habit: Habit,
    charger: Box<dyn Charger>,
    held: bool,
    /// Played since that was last added to the habit.
    played_ms: u32,
}

impl Charging {
    pub fn new(
        limit: ChargeLimit,
        habit: Habit,
        charger: Box<dyn Charger>,
        keep: Box<dyn Fn(ChargeLimit)>,
    ) -> Charging {
        Charging {
            limit,
            keep,
            habit,
            charger,
            held: false,
            played_ms: 0,
        }
    }

    pub fn plan(&self, clock: Option<&State>) -> Plan {
        Plan::of(&self.habit, clock)
    }

    /// Music plays. What is played today counts tomorrow.
    pub fn plays(&mut self, elapsed_ms: u32, clock: Option<&State>) {
        self.played_ms = self.played_ms.saturating_add(elapsed_ms);
        if self.played_ms < 60_000 {
            return;
        }
        let seconds = std::mem::take(&mut self.played_ms) / 1_000;
        if let Some(clock) = clock.filter(|clock| clock.is_set()) {
            self.habit.add(clock.utc, clock.offset_s, seconds);
        }
    }

    /// The battery has been read, or something else was chosen.
    pub fn look(&mut self, percent: u8, plugged: bool, clock: Option<&State>) {
        let limited = match self.limit {
            ChargeLimit::Off => false,
            ChargeLimit::Eighty => true,
            ChargeLimit::Smart => !matches!(self.plan(clock), Plan::FullBy { now: true, .. }),
        };
        // Without a cable there is nothing to hold, and one that goes in
        // later finds a charger that works, whatever becomes of DACOS.
        self.held = plugged
            && limited
            && match percent {
                HELD_AT.. => true,
                ..=AGAIN_AT => false,
                _ => self.held,
            };
        self.charger.allow(!self.held);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    const DAY: u32 = 86_400;
    /// Midnight, UTC.
    const MIDNIGHT: u32 = 1_800_000_000 / DAY * DAY;

    fn clock(hour: u32, minute: u32) -> State {
        State {
            utc: MIDNIGHT + hour * 3_600 + minute * 60,
            offset_s: 0,
            zone: None,
        }
    }

    /// An hour of music at each of these hours, on each of the days before.
    fn listens(days: u32, hours: &[u32]) -> Habit {
        let plays = (1..=days).flat_map(|day| {
            hours
                .iter()
                .map(move |hour| (MIDNIGHT - day * DAY + hour * 3_600, 3_600))
        });
        Habit::of(plays, MIDNIGHT, 0)
    }

    fn full_by(hour: u32, now: bool) -> Plan {
        Plan::FullBy { hour, now }
    }

    #[test]
    fn it_is_full_when_this_listener_begins_and_not_long_before() {
        // Somebody who listens at 4 in the morning, and somebody at 1 in the
        // afternoon.
        for begins in [4, 13] {
            let habit = listens(10, &[begins, begins + 1]);
            let at = |hour, minute| Plan::of(&habit, Some(&clock(hour, minute)));
            assert_eq!(at(begins - 4, 0), full_by(begins, false));
            assert_eq!(at(begins - 3, 29), full_by(begins, false));
            assert_eq!(at(begins - 3, 30), full_by(begins, true));
            assert_eq!(at(begins - 1, 59), full_by(begins, true));
            // While they listen it is held again.
            assert_eq!(at(begins, 0), full_by(begins, false));
            assert_eq!(at(begins + 1, 30), full_by(begins, false));
            assert_eq!(at(begins + 2, 0), full_by(begins, false));
        }
    }

    #[test]
    fn midnight_and_the_time_zone_are_no_trouble() {
        let habit = listens(10, &[0, 1]);
        let at = |hour, minute| Plan::of(&habit, Some(&clock(hour, minute)));
        assert_eq!(at(21, 0), full_by(0, false));
        assert_eq!(at(22, 0), full_by(0, true));
        // The same plays, two hours east of there.
        let plays = (1..=10).map(|day| (MIDNIGHT - day * DAY, 3_600));
        let habit = Habit::of(plays, MIDNIGHT, 7_200);
        let east = State {
            offset_s: 7_200,
            ..clock(22, 30)
        };
        assert_eq!(east.local().hour, 0);
        assert_eq!(Plan::of(&habit, Some(&east)), full_by(2, true));
    }

    #[test]
    fn a_short_pause_is_no_quiet_time_and_a_rare_hour_no_habit() {
        // Two hours without music in between are not worth filling it in;
        // three are.
        let habit = listens(10, &[9, 12, 16]);
        let at = |hour| Plan::of(&habit, Some(&clock(hour, 0)));
        assert_eq!(at(10), full_by(16, false));
        assert_eq!(at(13), full_by(16, false));
        assert_eq!(at(14), full_by(16, true));
        // One song in one night of ten changes nothing.
        let mut habit = listens(10, &[13, 14, 15]);
        habit.add(MIDNIGHT - DAY + 3 * 3_600, 0, 240);
        assert_eq!(Plan::of(&habit, Some(&clock(1, 0))), full_by(13, false));
        // Somebody who always listens is never without it.
        let all: Vec<u32> = (0..24).collect();
        let habit = listens(10, &all);
        assert_eq!(Plan::of(&habit, Some(&clock(3, 0))), Plan::NeverQuiet);
    }

    #[test]
    fn little_known_or_no_clock_is_no_plan() {
        assert_eq!(
            Plan::of(&listens(6, &[13]), Some(&clock(12, 0))),
            Plan::Learning(6)
        );
        let known = listens(7, &[13]);
        assert_eq!(Plan::of(&known, Some(&clock(12, 0))), full_by(13, true));
        assert_eq!(Plan::of(&known, None), Plan::NoClock);
        let lost = State {
            utc: 86_400,
            offset_s: 0,
            zone: None,
        };
        assert_eq!(Plan::of(&known, Some(&lost)), Plan::NoClock);
    }

    #[test]
    fn old_plays_are_forgotten_and_new_ones_learnt() {
        // A month at 1, and since then at 20.
        let old = (30..60).map(|day| (MIDNIGHT - day * DAY + 3_600, 3_600));
        let new = (1..=8).map(|day| (MIDNIGHT - day * DAY + 20 * 3_600, 3_600));
        let habit = Habit::of(old.chain(new), MIDNIGHT, 0);
        assert_eq!(Plan::of(&habit, Some(&clock(12, 0))), full_by(20, false));

        // The seventh day is learnt while it plays.
        let mut charging = Charging::new(
            ChargeLimit::Smart,
            listens(6, &[13]),
            Box::new(Says::default()),
            Box::new(|_| ()),
        );
        let now = clock(13, 5);
        assert_eq!(charging.plan(Some(&now)), Plan::Learning(6));
        charging.plays(30_000, Some(&now));
        assert_eq!(charging.plan(Some(&now)), Plan::Learning(6));
        charging.plays(30_000, Some(&now));
        assert_eq!(charging.plan(Some(&now)), full_by(13, false));
    }

    #[derive(Clone, Default)]
    struct Says(Rc<Cell<Option<bool>>>);

    impl Charger for Says {
        fn allow(&mut self, charging: bool) {
            self.0.set(Some(charging));
        }
    }

    #[test]
    fn it_stops_at_eighty_and_goes_on_at_seventy_five() {
        let said = Says::default();
        let mut charging = Charging::new(
            ChargeLimit::Eighty,
            Habit::default(),
            Box::new(said.clone()),
            Box::new(|_| ()),
        );
        let mut at = |percent, plugged| {
            // It is told each time, changed or not.
            said.0.set(None);
            charging.look(percent, plugged, None);
            said.0.get().unwrap()
        };
        for (percent, goes_on) in [
            (60, true),
            (79, true),
            (80, false),
            (80, false),
            (77, false),
            (75, true),
            (79, true),
            (95, false),
        ] {
            assert_eq!(at(percent, true), goes_on, "{percent}%");
        }
        // The cable out: nothing is held.
        assert!(at(95, false));
        assert!(!at(95, true));
        charging.limit = ChargeLimit::Off;
        charging.look(95, true, None);
        assert_eq!(said.0.get(), Some(true));
    }

    #[test]
    fn smart_lets_the_last_fifth_in_at_its_time() {
        let said = Says::default();
        let mut charging = Charging::new(
            ChargeLimit::Smart,
            listens(10, &[13, 14]),
            Box::new(said.clone()),
            Box::new(|_| ()),
        );
        let mut at = |percent, hour| {
            charging.look(percent, true, Some(&clock(hour, 0)));
            said.0.get().unwrap()
        };
        assert!(!at(80, 2));
        assert!(!at(80, 10));
        assert!(at(80, 11));
        assert!(at(97, 12));
        // Full, and the music begins with the cable still in.
        assert!(!at(100, 13));
    }

    #[test]
    fn a_choice_is_known_by_its_name() {
        for limit in ChargeLimit::ALL {
            assert_eq!(ChargeLimit::named(limit.name()), Some(limit));
        }
        assert_eq!(ChargeLimit::named(""), None);
    }
}
