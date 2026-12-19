//! The light behind the panel, and the panel itself, off and on.
//!
//! A black picture is not a dark screen: the light behind it goes on
//! shining through, and goes on using the battery. Both are switched through
//! files of the kernel's: the light's strength (0 to 101 on the Variations
//! V1), and whether the panel is asleep.
//!
//! While the panel sleeps it takes no pictures: a page flip is refused. Its
//! memory does not outlast the sleep either: woken, it holds dots at random
//! until it is sent a picture (seen by the owner, 2026-12-19). So the light
//! always comes after a picture.

// Off the player only the tests use it: there is no light to switch.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::{Path, PathBuf};

/// Awake, and powered down, as the kernel numbers them (`linux/fb.h`).
const AWAKE: &str = "0";
const ASLEEP: &str = "4";
/// For a light found at nothing: there is no other way to know its level.
const USUAL: u32 = 60;

pub struct Light {
    strength: PathBuf,
    blank: PathBuf,
    /// What to give the light back.
    level: u32,
    asleep: bool,
    /// The panel is awake and the light is still to come.
    due: bool,
}

impl Light {
    pub fn new() -> Light {
        Light::at(
            "/sys/class/backlight/backlight_pwm0/brightness".into(),
            "/sys/class/graphics/fb0/blank".into(),
        )
    }

    fn at(strength: PathBuf, blank: PathBuf) -> Light {
        Light {
            strength,
            blank,
            level: USUAL,
            asleep: false,
            due: false,
        }
    }

    /// For the start: whatever had the screen before may have left it off.
    /// Then the panel is woken now and the light comes with the first
    /// picture. A screen that is on is left alone.
    pub fn take_over(&mut self) -> Result<(), String> {
        if self.strength() != Some(0) {
            return Ok(());
        }
        self.asleep = true;
        self.wake()
    }

    /// How strong the light is now, if that can be read.
    pub fn strength(&self) -> Option<u32> {
        let text = std::fs::read_to_string(&self.strength).ok()?;
        text.trim().parse().ok()
    }

    /// The light goes out first, so that the panel is not seen going. If one
    /// of the two cannot be switched the other still is.
    pub fn off(&mut self) -> Result<(), String> {
        if let Some(level) = self.strength().filter(|&level| level > 0) {
            self.level = level;
        }
        self.due = false;
        self.asleep = true;
        let light = write(&self.strength, "0");
        let panel = write(&self.blank, ASLEEP);
        light.and(panel)
    }

    /// Wakes the panel, if [`Light::off`] put it to sleep. The light waits
    /// for [`Light::shine`], when there is a picture to see: until then the
    /// panel holds an old one.
    pub fn wake(&mut self) -> Result<(), String> {
        if !self.asleep {
            return Ok(());
        }
        self.asleep = false;
        self.due = true;
        write(&self.blank, AWAKE)
    }

    /// Whether the panel has been woken and the light not yet given back.
    pub fn is_due(&self) -> bool {
        self.due
    }

    /// Gives the light back as it was.
    pub fn shine(&mut self) -> Result<(), String> {
        if !self.due {
            return Ok(());
        }
        self.due = false;
        write(&self.strength, &self.level.to_string())
    }
}

fn write(path: &Path, what: &str) -> Result<(), String> {
    std::fs::write(path, what).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(name: &str, strength: &str) -> (PathBuf, PathBuf) {
        let folder =
            std::env::temp_dir().join(format!("dacos-light-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let files = (folder.join("brightness"), folder.join("blank"));
        std::fs::write(&files.0, strength).unwrap();
        std::fs::write(&files.1, "0").unwrap();
        files
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn the_light_goes_out_and_comes_back_as_it_was() {
        let (strength, blank) = files("back", "35\n");
        let mut light = Light::at(strength.clone(), blank.clone());
        // Nothing to wake: nothing is touched.
        light.wake().unwrap();
        light.shine().unwrap();
        assert_eq!(read(&strength), "35\n");

        light.off().unwrap();
        assert_eq!((read(&strength), read(&blank)), ("0".into(), "4".into()));
        // Off twice does not forget the level.
        light.off().unwrap();
        // Awake, but dark until there is a picture.
        light.wake().unwrap();
        assert_eq!((read(&strength), read(&blank)), ("0".into(), "0".into()));
        assert!(light.is_due());
        light.shine().unwrap();
        assert_eq!(read(&strength), "35");
        assert!(!light.is_due());
        std::fs::remove_dir_all(strength.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_screen_found_off_is_woken_and_lit_with_the_first_picture() {
        let (strength, blank) = files("found", "0\n");
        std::fs::write(&blank, "4").unwrap();
        let mut light = Light::at(strength.clone(), blank.clone());
        light.take_over().unwrap();
        assert_eq!((read(&strength), read(&blank)), ("0\n".into(), "0".into()));
        assert!(light.is_due());
        light.shine().unwrap();
        assert_eq!(read(&strength), USUAL.to_string());

        // One that is on is not touched.
        std::fs::write(&strength, "35\n").unwrap();
        let mut light = Light::at(strength.clone(), blank);
        light.take_over().unwrap();
        assert!(!light.is_due());
        assert_eq!(read(&strength), "35\n");
        std::fs::remove_dir_all(strength.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_light_that_was_already_out_still_comes_on() {
        let (strength, blank) = files("out", "0\n");
        let mut light = Light::at(strength.clone(), blank);
        light.off().unwrap();
        light.wake().unwrap();
        light.shine().unwrap();
        assert_eq!(read(&strength), USUAL.to_string());
        std::fs::remove_dir_all(strength.parent().unwrap()).unwrap();
    }

    #[test]
    fn without_a_light_to_switch_the_panel_still_sleeps_and_wakes() {
        let (strength, blank) = files("none", "35");
        let missing = strength.parent().unwrap().join("no-such-folder/brightness");
        let mut light = Light::at(missing, blank.clone());
        assert!(light.off().is_err());
        assert_eq!(read(&blank), "4");
        light.wake().unwrap();
        assert_eq!(read(&blank), "0");
        assert!(light.shine().is_err());
        std::fs::remove_dir_all(strength.parent().unwrap()).unwrap();
    }
}
