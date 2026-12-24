//! The switch of the power chip's charger, `axp_battery/charger`.
//!
//! What it does was read out of the maker's driver (`axp2101.ko`,
//! docs/hardware.md, 2026-12-24): 0 sets the current into the battery to
//! nothing, 1 sets it back to what it was, and the player runs from the cable
//! either way. A few seconds after a cable goes in the driver sets the
//! current again by itself, while the file still says 0. So 0 is written each
//! time and not only when the file says something else.

// Off the player only the tests use this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::{Path, PathBuf};

use dacos_ui_model::charging::Charger;

pub const SWITCH: &str = "/sys/class/power_supply/axp_battery/charger";

pub struct Chip {
    file: PathBuf,
    held: bool,
    /// Said once that it cannot be done.
    told: bool,
}

impl Chip {
    /// `None` if there is no such switch here.
    pub fn at(file: &Path) -> Option<Chip> {
        file.exists().then(|| Chip {
            file: file.to_path_buf(),
            held: false,
            told: false,
        })
    }

    fn set(&mut self, word: &str) {
        if let Err(why) = std::fs::write(&self.file, word)
            && !std::mem::replace(&mut self.told, true)
        {
            println!("  the charging cannot be changed: {why}");
        }
    }
}

impl Charger for Chip {
    fn allow(&mut self, charging: bool) {
        if charging == self.held {
            println!(
                "  charging {}",
                if charging { "goes on" } else { "is held" }
            );
        }
        self.held = !charging;
        if self.held {
            self.set("0");
        } else {
            // What DACOS held before it was killed is let go here, too.
            let now = std::fs::read_to_string(&self.file).unwrap_or_default();
            if now.trim() == "0" {
                self.set("1");
            }
        }
    }
}

/// Without DACOS nobody would let it go on, and the player would be empty
/// one day with the cable in.
impl Drop for Chip {
    fn drop(&mut self) {
        self.allow(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_held_each_time_anew_and_let_go_at_the_end() {
        let file = std::env::temp_dir().join(format!("dacos-charger-{}", std::process::id()));
        let says = || std::fs::read_to_string(&file).unwrap();
        let _ = std::fs::remove_file(&file);
        assert!(Chip::at(&file).is_none(), "another player");
        assert!(!file.exists(), "none is made");

        // Left behind by a DACOS that was killed.
        std::fs::write(&file, "0\n").unwrap();
        let mut chip = Chip::at(&file).unwrap();
        chip.allow(true);
        assert_eq!(says(), "1");
        chip.allow(false);
        assert_eq!(says(), "0");
        // Whatever the file says.
        std::fs::write(&file, "undone").unwrap();
        chip.allow(false);
        assert_eq!(says(), "0");
        drop(chip);
        assert_eq!(says(), "1");
        // One that charges is left alone.
        std::fs::write(&file, "1\n").unwrap();
        Chip::at(&file).unwrap().allow(true);
        assert_eq!(says(), "1\n");
        let _ = std::fs::remove_file(&file);
    }
}
