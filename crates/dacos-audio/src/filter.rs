//! The DAC's own filter, and its mode without oversampling (NOS), chosen in
//! Settings on one thread and given to the sound card by the thread that has
//! it open.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use dacos_ui_model::DacFilter;

#[derive(Debug)]
struct Wanted {
    filter: AtomicU8,
    nos: AtomicBool,
}

/// What is wanted of the DAC. Every copy is the same one.
#[derive(Debug, Clone)]
pub struct Filter(Arc<Wanted>);

impl Filter {
    pub fn new(chosen: DacFilter, nos: bool) -> Filter {
        Filter(Arc::new(Wanted {
            filter: AtomicU8::new(chosen.number()),
            nos: AtomicBool::new(nos),
        }))
    }

    pub fn choose(&self, chosen: DacFilter) {
        self.0.filter.store(chosen.number(), Ordering::Relaxed);
    }

    /// Without oversampling the DAC uses none of its filters.
    pub fn set_nos(&self, on: bool) {
        self.0.nos.store(on, Ordering::Relaxed);
    }
}

/// What the card has been given of it.
#[derive(Debug)]
pub struct Given {
    wanted: Filter,
    filter: Option<u8>,
    nos: Option<bool>,
}

impl Given {
    pub fn new(wanted: Filter) -> Given {
        Given {
            wanted,
            filter: None,
            nos: None,
        }
    }

    /// The driver's number for the filter, if the card has not been given it:
    /// each choice once, also if the card will not have it.
    pub fn due(&mut self) -> Option<u8> {
        let wanted = self.wanted.0.filter.load(Ordering::Relaxed);
        (self.filter.replace(wanted) != Some(wanted)).then_some(wanted)
    }

    /// NOS is to change.
    pub fn nos_waits(&self) -> bool {
        self.nos != Some(self.wanted.0.nos.load(Ordering::Relaxed))
    }

    /// The same as [`due`](Given::due) for NOS, on or off.
    pub fn nos_due(&mut self) -> Option<bool> {
        let wanted = self.wanted.0.nos.load(Ordering::Relaxed);
        (self.nos.replace(wanted) != Some(wanted)).then_some(wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_given_each_choice_once() {
        let wanted = Filter::new(DacFilter::default(), false);
        let mut given = Given::new(wanted.clone());
        // Whatever ran before may have left it another.
        assert_eq!(given.due(), Some(0), "the usual one too");
        assert_eq!(given.due(), None);
        wanted.choose(DacFilter::SlowLowLatency);
        assert_eq!(given.due(), Some(2));
        assert_eq!(given.due(), None);
        // There and back between two blocks of sound: nothing to do.
        wanted.choose(DacFilter::FastPhaseCompensated);
        wanted.choose(DacFilter::SlowLowLatency);
        assert_eq!(given.due(), None);

        // NOS goes its own way.
        assert_eq!(given.nos_due(), Some(false));
        assert_eq!(given.nos_due(), None);
        assert!(!given.nos_waits());
        wanted.set_nos(true);
        assert!(given.nos_waits());
        assert_eq!(given.due(), None);
        assert_eq!(given.nos_due(), Some(true));
        assert_eq!(given.nos_due(), None);
    }

    #[test]
    fn the_numbers_are_the_drivers() {
        assert_eq!(DacFilter::ALL.map(DacFilter::number), [0, 1, 2, 3]);
        // Bit 1 of the number is the slow roll-off, bit 0 the phase.
        assert_eq!(DacFilter::SlowPhaseCompensated.number(), 0b11);
    }
}
