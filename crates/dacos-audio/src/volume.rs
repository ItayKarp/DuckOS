//! The volume scale.
//!
//! Volume is set in the DAC itself, through the sound card's two volume
//! controls, so the samples are never scaled. On the Variations V1 those
//! controls are **attenuation**: 0 is full volume and larger numbers are
//! quieter (heard on the owner's unit, 2026-12-19; half a decibel a unit by
//! other owners' notes), with 255 the quiet end. They always read back as 0,
//! so the level has to be remembered here, and anything that sets them must
//! never fall back to 0 by accident.

/// The loudest step of the user's scale.
pub const MAX_STEP: u8 = 40;
/// Units of attenuation between neighbouring steps: 1.5 dB at half a decibel a unit.
const UNITS_PER_STEP: u16 = 3;
/// The control value that means silence.
pub const SILENT: u8 = 255;

/// The attenuation to write to the volume controls for a step of the scale.
///
/// Step 0 is silence. Step 1 is the quietest sound (58.5 dB down) and each
/// step up is 1.5 dB louder, until `MAX_STEP` is full volume.
pub fn attenuation(step: u8) -> u8 {
    match step.min(MAX_STEP) {
        0 => SILENT,
        step => (u16::from(MAX_STEP - step) * UNITS_PER_STEP) as u8,
    }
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
}

impl Volume {
    pub fn new(step: u8, ceiling: u8) -> Volume {
        let ceiling = ceiling.min(MAX_STEP);
        Volume {
            step: step.min(ceiling),
            ceiling,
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
    fn the_scale_runs_from_silence_to_full_volume() {
        assert_eq!(attenuation(0), 255, "silence");
        assert_eq!(attenuation(1), 117, "58.5 dB down");
        assert_eq!(attenuation(MAX_STEP), 0, "full volume");
        assert_eq!(attenuation(200), 0, "past the end is the end");
        // Louder steps never attenuate more.
        for step in 1..MAX_STEP {
            assert_eq!(attenuation(step) - attenuation(step + 1), 3);
        }
        assert_eq!(decibels(0), None);
        assert_eq!(decibels(MAX_STEP), Some(0.0));
        assert_eq!(decibels(20), Some(-30.0));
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
        assert_eq!(v.attenuation(), 60);

        let mut quiet = Volume::new(1, 40);
        assert!(quiet.down());
        assert_eq!(quiet.attenuation(), 255);
        assert!(!quiet.down(), "nothing below silence");

        assert_eq!(Volume::new(10, 99).ceiling(), MAX_STEP);
    }
}
