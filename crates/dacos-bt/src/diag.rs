//! What the player's Bluetooth daemons are doing, for the log.
//!
//! When BlueZ stops answering there is nothing on the bus to ask, and the
//! stock system keeps no log of its own. What the kernel says about the
//! processes is the only evidence: whether each is there at all, and what
//! it is waiting in. Read from `/proc`, so it says nothing on the Mac.

use std::fs;

/// The daemons a connection for sound needs, in the order they depend on
/// each other.
const DAEMONS: [&str; 3] = ["dbus-daemon", "bluetoothd", "bluealsa"];

/// One line for each daemon: not running, or its state and where in the
/// kernel it waits (the top of its kernel stack, when that can be read).
/// Empty where there is no `/proc`.
pub fn daemons() -> String {
    let Ok(entries) = fs::read_dir("/proc") else {
        return String::new();
    };
    let mut found: Vec<(String, u32)> = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
            continue;
        };
        if let Ok(name) = fs::read_to_string(entry.path().join("comm")) {
            found.push((name.trim().to_owned(), pid));
        }
    }
    if found.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for daemon in DAEMONS {
        let Some((_, pid)) = found.iter().find(|(name, _)| name == daemon) else {
            out.push_str(&format!("  {daemon}: not running\n"));
            continue;
        };
        let read = |file: &str| fs::read_to_string(format!("/proc/{pid}/{file}"));
        // The state is the field after the name, which is in brackets and
        // may hold spaces.
        let state = read("stat")
            .ok()
            .and_then(|stat| {
                let after = stat.rsplit_once(") ")?.1;
                after.split(' ').next().map(str::to_owned)
            })
            .unwrap_or_else(|| "?".into());
        let stack: Vec<String> = read("stack")
            .map(|stack| {
                stack
                    .lines()
                    .take(4)
                    .filter_map(|line| line.split_whitespace().nth(1))
                    .map(|frame| frame.split('+').next().unwrap_or(frame).to_owned())
                    .collect()
            })
            .unwrap_or_default();
        let waits = if stack.is_empty() {
            read("wchan").unwrap_or_default().trim().to_owned()
        } else {
            stack.join(" < ")
        };
        out.push_str(&format!(
            "  {daemon} (pid {pid}): state {state}, in {}\n",
            if waits.is_empty() || waits == "0" {
                "nothing the kernel names"
            } else {
                &waits
            }
        ));
    }
    out
}
