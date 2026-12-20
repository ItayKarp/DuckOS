//! The player off, or started again.
//!
//! Both are asked of the system's own `init`, as the stock player does: it
//! ends every program, unmounts the card and the flash, and only then has
//! the kernel cut the power.

use std::path::Path;
use std::process::Command;

use dacos_ui_model::Ending;

/// The program that asks `init` for it.
fn program(ending: Ending) -> &'static str {
    match ending {
        Ending::PowerOff => "poweroff",
        Ending::Restart | Ending::Stock => "reboot",
    }
}

/// What DACOS ends with when the system is going down: whoever started it
/// is to start nothing else (`os/card/start.sh`).
pub const GOING_DOWN: u8 = 10;
/// The file that has the player's own system start, one time.
const STOCK_ONCE: &str = "stock-once";

/// The last thing DACOS does. The music has stopped by now, and what is kept
/// on the card has been written; here it is also brought onto the card, in
/// case the rest does not go as it should.
pub fn end(ending: Ending, data: &Path) -> Result<(), String> {
    if ending == Ending::Stock {
        let file = data.join(STOCK_ONCE);
        std::fs::write(&file, "").map_err(|e| format!("{}: {e}", file.display()))?;
    }
    // SAFETY: it takes nothing and cannot fail.
    unsafe { libc::sync() };
    let program = program(ending);
    let status = Command::new(program)
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program}: {status}"))
    }
}
