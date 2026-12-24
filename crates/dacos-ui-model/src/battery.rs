//! The battery: its charge in the status bar, and the player turned off
//! before it is empty.

/// What the battery says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Charge {
    /// 0..=100.
    pub percent: u8,
    /// The cable is in, and the battery is not running down all the same.
    pub plugged: bool,
}

/// Whatever can tell the charge.
pub trait Gauge {
    /// `None` if it cannot be told now.
    fn read(&mut self) -> Option<Charge>;

    /// Whether the cable has gone in or out, or the charging begun or ended,
    /// so that it is to be read at once. Asked at every turn of the main
    /// loop, so it must cost next to nothing.
    fn changed(&mut self) -> bool {
        false
    }
}

/// How often it is read when nothing has changed but the charge.
const EVERY_MS: u32 = 20_000;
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
    empty: u8,
}

impl Battery {
    pub fn new(gauge: Box<dyn Gauge>) -> Battery {
        let mut battery = Battery {
            gauge,
            charge: None,
            next_ms: 0,
            empty: 0,
        };
        battery.next_ms = EVERY_MS;
        battery.read(true);
        battery
    }

    /// `counts` for one of the readings that come at their time: only those
    /// tell that it is empty. Several at once, as a cable goes in or out,
    /// are no surer than one.
    fn read(&mut self, counts: bool) {
        // What cannot be read stays as it was, and is no sign of anything.
        let Some(charge) = self.gauge.read() else {
            return;
        };
        self.charge = Some(charge);
        if charge.percent > EMPTY || charge.plugged {
            self.empty = 0;
        } else if counts {
            self.empty = self.empty.saturating_add(1);
        }
    }

    /// Whether it was read just now.
    pub fn tick(&mut self, elapsed_ms: u32) -> bool {
        if self.next_ms > elapsed_ms {
            self.next_ms -= elapsed_ms;
            let changed = self.gauge.changed();
            if changed {
                self.read(false);
            }
            changed
        } else {
            self.next_ms = EVERY_MS;
            self.read(true);
            true
        }
    }

    pub fn charge(&self) -> Option<Charge> {
        self.charge
    }

    pub fn plugged(&self) -> bool {
        self.charge.is_some_and(|charge| charge.plugged)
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

    /// What it says, and whether it says that this is new.
    #[derive(Clone, Default)]
    struct Said(Rc<Cell<Option<Charge>>>, Rc<Cell<bool>>);

    impl Gauge for Said {
        fn read(&mut self) -> Option<Charge> {
            self.0.get()
        }

        fn changed(&mut self) -> bool {
            self.1.take()
        }
    }

    #[test]
    fn the_cable_is_seen_at_once_and_not_at_the_next_reading() {
        let says = |percent, plugged| Some(Charge { percent, plugged });
        let said = Said::default();
        said.0.set(says(60, false));
        let mut battery = Battery::new(Box::new(said.clone()));
        battery.tick(1_000);
        said.0.set(says(60, true));
        battery.tick(5);
        assert!(!battery.plugged(), "nobody has said so");
        said.1.set(true);
        battery.tick(5);
        assert!(battery.plugged());
        said.0.set(says(60, false));
        said.1.set(true);
        battery.tick(5);
        assert!(!battery.plugged());
        // The reading at its time is not put off by that.
        said.0.set(says(59, false));
        battery.tick(EVERY_MS - 1_020);
        assert_eq!(battery.charge(), says(60, false));
        battery.tick(5);
        assert_eq!(battery.charge(), says(59, false));
    }

    #[test]
    fn many_changes_at_once_do_not_make_it_empty() {
        let said = Said::default();
        said.0.set(Some(Charge {
            percent: 0,
            plugged: false,
        }));
        let mut battery = Battery::new(Box::new(said.clone()));
        for _ in 0..10 {
            said.1.set(true);
            battery.tick(5);
        }
        assert!(!battery.is_empty());
    }

    #[test]
    fn it_is_empty_only_when_sure() {
        let on = |percent| {
            Some(Charge {
                percent,
                plugged: false,
            })
        };
        let says = Rc::new(Cell::new(on(60)));
        let mut battery = Battery::new(Box::new(Said(says.clone(), Rc::default())));
        assert_eq!(battery.charge(), on(60));
        // A wrong nought or two is nothing; neither is no answer.
        for said in [on(0), on(0), None, on(4), on(1), on(1)] {
            says.set(said);
            battery.tick(EVERY_MS);
            assert!(!battery.is_empty(), "{said:?}");
        }
        battery.tick(EVERY_MS);
        assert!(battery.is_empty());

        // The cable ends all that, and then it starts again.
        says.set(Some(Charge {
            percent: 1,
            plugged: true,
        }));
        battery.tick(EVERY_MS);
        assert!(battery.plugged() && !battery.is_empty());
        says.set(on(1));
        battery.tick(EVERY_MS);
        assert!(!battery.is_empty());
    }
}
