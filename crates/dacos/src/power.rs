//! The player off, or started again.
//!
//! Both are asked of the system's own `init`, as the stock player does: it
//! ends every program, unmounts the card and the flash, and only then has
//! the kernel cut the power.

use std::path::Path;
use std::process::Command;

use dacos_ui_model::Ending;

/// The program that asks `init` for it, if the system is to go down.
fn program(ending: Ending) -> Option<&'static str> {
    match ending {
        Ending::PowerOff => Some("poweroff"),
        Ending::Restart | Ending::Stock => Some("reboot"),
        // The second does not come here: nothing ends (`itself.rs`).
        Ending::Change | Ending::Again => None,
    }
}

/// What DACOS ends with when the system is going down: whoever started it
/// is to start nothing else (`os/card/start.sh`).
pub const GOING_DOWN: u8 = 10;
/// And when it is to be started again, as another version of itself.
pub const CHANGE: u8 = 11;
/// The file that has the player's own system start, one time.
const STOCK_ONCE: &str = "stock-once";
/// Here while this version has not shown yet that it works: its number, and
/// under it that it was started (`os/card/start.sh`).
const TRIAL: &str = "trial";

/// Turned off by the listener in the middle of its trial, a version has not
/// failed: it is as if it had not been started yet. `start.sh` does this
/// too, but the system may end it first when it goes down.
fn trial_again(data: &Path) -> std::io::Result<()> {
    let file = data.join(TRIAL);
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Ok(());
    };
    let beside = data.join("trial.tmp");
    let version = text.lines().next().unwrap_or_default();
    std::fs::write(&beside, format!("{version}\n"))?;
    std::fs::rename(beside, file)
}

/// The last thing DACOS does. The music has stopped by now, and what is kept
/// on the card has been written; here it is also brought onto the card, in
/// case the rest does not go as it should. Returns what DACOS is to end with.
pub fn end(ending: Ending, data: &Path) -> Result<u8, String> {
    if ending == Ending::Stock {
        let file = data.join(STOCK_ONCE);
        std::fs::write(&file, "").map_err(|e| format!("{}: {e}", file.display()))?;
    }
    if let Err(why) = trial_again(data) {
        println!("  the trial cannot be kept: {why}");
    }
    // SAFETY: it takes nothing and cannot fail.
    unsafe { libc::sync() };
    let Some(program) = program(ending) else {
        return Ok(CHANGE);
    };
    let status = Command::new(program)
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    if status.success() {
        Ok(GOING_DOWN)
    } else {
        Err(format!("{program}: {status}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turned_off_in_its_trial_a_version_has_not_failed() {
        let data = std::env::temp_dir().join(format!("dacos-power-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let trial = data.join(TRIAL);
        trial_again(&data).unwrap();
        assert!(!trial.exists(), "none is made");
        std::fs::write(&trial, "0.4.0\ntried\n").unwrap();
        trial_again(&data).unwrap();
        assert_eq!(std::fs::read_to_string(&trial).unwrap(), "0.4.0\n");
        let _ = std::fs::remove_dir_all(&data);
    }
}
