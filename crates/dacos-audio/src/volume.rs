//! The volume scale.
//!
//! Volume is set in the DAC itself, through the sound card's two volume
//! controls, so the samples are never scaled. On the Variations V1 those
//! controls are **attenuation**: 0 is full volume and larger numbers are
//! quieter (heard on the owner's unit, 2026-12-19; half a decibel a unit by
//! other owners' notes), with 255 the quiet end. They always read back as 0,
//! so the level has to be remembered here, and anything that sets them must
//! never fall back to 0 by accident.

/// The loudest step of the user's scale: volume runs from 0 to 100, as on
/// the stock player and most others.
pub const MAX_STEP: u8 = 100;
/// The control value that means silence.
pub const SILENT: u8 = 255;

/// What an attenuation is as a multiplier, for an output with no volume
/// control of its own (Bluetooth): 1.0 at full volume, 0.0 at silence, half
/// a decibel down for each unit in between.
pub fn gain(attenuation: u8) -> f32 {
    if attenuation == SILENT {
        0.0
    } else {
        10f32.powf(-0.5 * f32::from(attenuation) / 20.0)
    }
}

/// The attenuation of the left and the right side, of which one is so many
/// decibels quieter or off (`Balance::quieter`).
pub fn sides(attenuation: u8, quieter: [Option<u8>; 2]) -> [u8; 2] {
    quieter.map(|by| {
        by.map_or(SILENT, |by| {
            attenuation.saturating_add(by.saturating_mul(2))
        })
    })
}

/// The multiplier for a step of the scale on a Bluetooth device whose own
/// volume is left alone: half a decibel a step all the way down, so 50 dB
/// in all, which is about what a phone does. The scale of the DAC goes
/// down to 78 dB, for earphones right at the ear; on a speaker with a
/// volume of its own its lower third would be silence.
pub fn scaled(step: u8) -> f32 {
    match step.min(MAX_STEP) {
        0 => 0.0,
        step => gain(MAX_STEP - step),
    }
}

/// Below this step, each step is a whole decibel, not half of one.
const FINE_FROM: u8 = 40;
/// Below this step, each step is two decibels.
const MIDDLE_FROM: u8 = 10;

/// The attenuation to write to the volume controls for a step of the scale.
///
/// Step 0 is silence and step 100 is full volume. In between the steps are
/// finest where people listen and coarser where it is too quiet to tell
/// small steps apart, so that 100 steps reach from 78 dB down to full:
///
/// | steps     | each step | from       | to         |
/// |-----------|-----------|------------|------------|
/// | 1 to 10   | 2 dB      | 78 dB down | 60 dB down |
/// | 10 to 40  | 1 dB      | 60 dB down | 30 dB down |
/// | 40 to 100 | 0.5 dB    | 30 dB down | full       |
pub fn attenuation(step: u8) -> u8 {
    let step = step.min(MAX_STEP);
    let fine = u16::from(MAX_STEP - FINE_FROM);
    let middle = fine + 2 * u16::from(FINE_FROM - MIDDLE_FROM);
    let units = match step {
        0 => return SILENT,
        s if s >= FINE_FROM => u16::from(MAX_STEP - s),
        s if s >= MIDDLE_FROM => fine + 2 * u16::from(FINE_FROM - s),
        s => middle + 4 * u16::from(MIDDLE_FROM - s),
    };
    units as u8
}

/// The step of the scale an attenuation stands for: the loudest step that
/// is no louder than it. The way back from [`attenuation`], for an output
/// that sets its level in steps and not decibels (headphones with a volume
/// of their own).
pub fn step(attenuation: u8) -> u8 {
    (0..=MAX_STEP)
        .rev()
        .find(|step| self::attenuation(*step) >= attenuation)
        .unwrap_or(0)
}

/// How far below full volume a step is, in decibels, for showing to a person.
/// `None` for silence.
pub fn decibels(step: u8) -> Option<f32> {
    (step > 0).then(|| -f32::from(attenuation(step)) / 2.0)
}

/// A level and a ceiling it may not pass.
///
/// The ceiling is there for the listener's ears: a held volume key, a slip,
/// or a fault elsewhere cannot go past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    step: u8,
    ceiling: u8,
    /// As high as the ceiling can be put.
    highest: u8,
}

impl Volume {
    pub fn new(step: u8, ceiling: u8) -> Volume {
        let ceiling = ceiling.min(MAX_STEP);
        Volume {
            step: step.min(ceiling),
            ceiling,
            highest: ceiling,
        }
    }

    pub fn step(self) -> u8 {
        self.step
    }

    pub fn ceiling(self) -> u8 {
        self.ceiling
    }

    pub fn attenuation(self) -> u8 {
        attenuation(self.step)
    }

    /// One step louder, if the ceiling allows. Returns whether it changed.
    pub fn up(&mut self) -> bool {
        let before = self.step;
        self.step = (self.step + 1).min(self.ceiling);
        self.step != before
    }

    /// To this step, or to the ceiling if that is lower. Returns whether it
    /// changed.
    pub fn set(&mut self, step: u8) -> bool {
        let before = self.step;
        self.step = step.min(self.ceiling);
        self.step != before
    }

    /// Puts the ceiling here, though never higher than it was at first. A
    /// level above it comes down to it; one below it stays, also when the
    /// ceiling goes up again. Returns whether the level changed.
    pub fn limit(&mut self, ceiling: u8) -> bool {
        self.ceiling = ceiling.min(self.highest);
        self.set(self.step)
    }

    /// One step quieter. Returns whether it changed.
    pub fn down(&mut self) -> bool {
        let before = self.step;
        self.step = self.step.saturating_sub(1);
        self.step != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_is_found_again_from_its_attenuation() {
        for s in 0..=MAX_STEP {
            assert_eq!(step(attenuation(s)), s);
        }
        // Between two steps: the quieter one.
        assert_eq!(step(attenuation(50) + 1), 49);
        assert_eq!(step(254), 0);
    }

    #[test]
    fn a_side_is_turned_down_and_never_up() {
        let same = [Some(0), Some(0)];
        assert_eq!(sides(100, same), [100, 100]);
        assert_eq!(sides(100, [Some(3), Some(0)]), [106, 100], "half decibels");
        assert_eq!(sides(0, [Some(0), None]), [0, SILENT]);
        assert_eq!(sides(SILENT, same), [SILENT; 2], "silence stays silence");
        // Past the quiet end it is off, and does not come round to loud.
        assert_eq!(sides(230, [Some(20), Some(0)]), [SILENT, 230]);
    }

    #[test]
    fn a_scaled_level_is_half_a_decibel_a_step() {
        assert_eq!((scaled(0), scaled(100), scaled(255)), (0.0, 1.0, 1.0));
        for step in 1..MAX_STEP {
            let down = 20.0 * (scaled(step + 1) / scaled(step)).log10();
            assert!((down - 0.5).abs() < 0.01, "step {step}: {down} dB");
            // Never quieter than the DAC's scale, and the same at the top.
            assert!(scaled(step) >= gain(attenuation(step)));
        }
        assert_eq!(scaled(40), gain(attenuation(40)));
    }

    #[test]
    fn attenuation_as_a_multiplier() {
        assert_eq!(gain(0), 1.0);
        assert_eq!(gain(SILENT), 0.0);
        assert!((gain(12) - 0.501).abs() < 0.001, "6 dB down is half");
        assert!((gain(40) - 0.1).abs() < 0.001, "20 dB down is a tenth");
    }

    #[test]
    fn the_scale_runs_from_silence_to_full_volume() {
        assert_eq!(MAX_STEP, 100, "volume is 0 to 100");
        assert_eq!(attenuation(0), 255, "silence");
        assert_eq!(attenuation(1), 156, "78 dB down");
        assert_eq!(attenuation(10), 120, "60 dB down");
        assert_eq!(attenuation(40), 60, "30 dB down");
        assert_eq!(attenuation(MAX_STEP), 0, "full volume");
        assert_eq!(attenuation(200), 0, "past the end is the end");
        // Every step up is louder: by 2 dB at the bottom, 1 dB in the
        // middle and half a decibel from 40 up.
        for step in 1..MAX_STEP {
            let wanted = match step {
                1..=9 => 4,
                10..=39 => 2,
                _ => 1,
            };
            assert_eq!(
                attenuation(step) - attenuation(step + 1),
                wanted,
                "step {step}"
            );
        }
        assert_eq!(decibels(0), None);
        assert_eq!(decibels(MAX_STEP), Some(0.0));
        assert_eq!(decibels(70), Some(-15.0));
        assert_eq!(decibels(25), Some(-45.0));
    }

    #[test]
    fn only_the_top_step_reaches_full_volume() {
        // The dangerous value is 0. Nothing but the top step may produce it.
        for step in 0..MAX_STEP {
            assert_ne!(attenuation(step), 0, "step {step}");
        }
    }

    #[test]
    fn the_ceiling_holds() {
        let mut v = Volume::new(30, 20);
        assert_eq!(v.step(), 20, "a start above the ceiling is brought down");
        assert!(!v.up());
        assert_eq!(v.step(), 20);
        assert!(v.down());
        assert_eq!(v.step(), 19);
        assert!(v.up());
        assert_eq!(v.attenuation(), 100);

        let mut quiet = Volume::new(1, 40);
        assert!(quiet.down());
        assert_eq!(quiet.attenuation(), 255);
        assert!(!quiet.down(), "nothing below silence");

        assert_eq!(Volume::new(10, 200).ceiling(), MAX_STEP);
    }

    #[test]
    fn the_ceiling_can_be_put_lower_and_back() {
        let mut v = Volume::new(50, 80);
        assert!(v.limit(30));
        assert_eq!((v.step(), v.ceiling()), (30, 30));
        assert!(!v.up() && !v.set(90));
        // Nothing gets louder by itself.
        assert!(!v.limit(70));
        assert_eq!((v.step(), v.ceiling()), (30, 70));
        v.limit(MAX_STEP);
        assert_eq!(v.ceiling(), 80, "never over the first");
    }
}
