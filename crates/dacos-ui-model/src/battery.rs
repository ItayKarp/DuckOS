//! The battery: its charge in the status bar, a word when it gets low, and
//! the player turned off before it is empty.

/// What the battery says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Charge {
    /// 0..=100.
    pub percent: u8,
    /// The cable is in.
    pub plugged: bool,
}

/// Whatever can tell the charge.
pub trait Gauge {
    /// `None` if it cannot be told now.
    fn read(&mut self) -> Option<Charge>;
}

/// How often it is read.
const EVERY_MS: u32 = 20_000;
/// At these the listener is told, once each.
const LOW: [u8; 2] = [10, 5];
/// How long that is shown.
const TOLD_MS: u32 = 6_000;
/// At this charge the player is turned off, so that it ends what it is
/// doing, and not wherever it is when the power goes.
const EMPTY: u8 = 2;
/// If it says so this many times in a row: one wrong reading must not end
/// the music.
const SURELY: u8 = 3;

pub(crate) struct Battery {
    gauge: Box<dyn Gauge>,
    charge: Option<Charge>,
    next_ms: u32,
    /// The lowest of [`LOW`] that has been told.
    told: u8,
    telling_ms: u32,
    empty: u8,
}

impl Battery {
    pub fn new(gauge: Box<dyn Gauge>) -> Battery {
        let mut battery = Battery {
            gauge,
            charge: None,
            next_ms: 0,
            told: u8::MAX,
            telling_ms: 0,
            empty: 0,
        };
        battery.read();
        battery
    }

    fn read(&mut self) {
        self.next_ms = EVERY_MS;
        // What cannot be read stays as it was, and is no sign of anything.
        let Some(charge) = self.gauge.read() else {
            return;
        };
        self.charge = Some(charge);
        if charge.plugged {
            self.told = u8::MAX;
            self.telling_ms = 0;
            self.empty = 0;
            return;
        }
        let low = LOW.into_iter().rfind(|&low| charge.percent <= low);
        if let Some(low) = low.filter(|&low| low < self.told) {
            self.told = low;
            self.telling_ms = TOLD_MS;
        }
        self.empty = if charge.percent <= EMPTY {
            self.empty.saturating_add(1)
        } else {
            0
        };
    }

    /// `seen`: the screen is on. What is told waits for that.
    pub fn tick(&mut self, elapsed_ms: u32, seen: bool) {
        if seen {
            self.telling_ms = self.telling_ms.saturating_sub(elapsed_ms);
        }
        if self.next_ms > elapsed_ms {
            self.next_ms -= elapsed_ms;
        } else {
            self.read();
        }
    }

    pub fn charge(&self) -> Option<Charge> {
        self.charge
    }

    pub fn plugged(&self) -> bool {
        self.charge.is_some_and(|charge| charge.plugged)
    }

    /// The listener is being told that it is low.
    pub fn telling(&self) -> bool {
        self.telling_ms > 0
    }

    pub fn is_empty(&self) -> bool {
        self.empty >= SURELY
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    struct Said(Rc<Cell<Option<Charge>>>);

    impl Gauge for Said {
        fn read(&mut self) -> Option<Charge> {
            self.0.get()
        }
    }

    #[test]
    fn it_tells_once_at_each_level_and_is_empty_only_when_sure() {
        let on = |percent| {
            Some(Charge {
                percent,
                plugged: false,
            })
        };
        let says = Rc::new(Cell::new(on(60)));
        let mut battery = Battery::new(Box::new(Said(says.clone())));
        assert_eq!(battery.charge(), on(60));
        // With the screen off it is not told until somebody can see it.
        says.set(on(10));
        battery.tick(EVERY_MS, false);
        battery.tick(EVERY_MS, false);
        assert!(battery.telling());
        battery.tick(TOLD_MS, true);
        assert!(!battery.telling());
        says.set(on(8));
        battery.tick(EVERY_MS, true);
        assert!(!battery.telling(), "told at ten already");
        says.set(on(4));
        battery.tick(EVERY_MS, true);
        assert!(battery.telling());
        battery.tick(TOLD_MS, true);

        // A wrong nought or two is nothing; neither is no answer.
        for said in [on(0), on(0), None, on(4), on(1), on(1)] {
            says.set(said);
            battery.tick(EVERY_MS, true);
            assert!(!battery.is_empty(), "{said:?}");
        }
        battery.tick(EVERY_MS, true);
        assert!(battery.is_empty());

        // The cable ends all that, and then it starts again.
        says.set(Some(Charge {
            percent: 1,
            plugged: true,
        }));
        battery.tick(EVERY_MS, true);
        assert!(battery.plugged() && !battery.is_empty() && !battery.telling());
        says.set(on(9));
        battery.tick(EVERY_MS, true);
        assert!(battery.telling());
    }
}
