//! The stock system's programs that nobody needs while DACOS runs.
//!
//! Two were found on the player (2026-12-23), which together held 0.7 MB:
//!
//! - `dmrd`, which plays what other devices in the house send (DLNA). The
//!   stock player has it started when it starts, and ends it itself.
//! - The first of two message buses. The stock system starts one, and its
//!   Bluetooth script then another in the same place, where everybody finds
//!   that one. The first has nobody on it.
//!
//! Only `dacos run --alone` ends them: with the stock player there, it is
//! the one to say what runs.

// Off the player only the tests use this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

/// A process: its number, and the words it was started with.
type Process = (i32, Vec<String>);

/// Those of `all` that can go, each with its name.
fn unused(all: &[Process]) -> Vec<(i32, &'static str)> {
    let is = |words: &[String], name: &str| {
        let program = words.first().map_or("", String::as_str);
        program.rsplit('/').next() == Some(name)
    };
    let has = |words: &[String], begins: &str| words.iter().any(|w| w.starts_with(begins));
    // Without the second bus the first is the one in use.
    let second = all
        .iter()
        .any(|(_, w)| is(w, "dbus-daemon") && has(w, "--config-file="));
    all.iter()
        .filter_map(|(pid, words)| {
            if is(words, "dmrd") {
                Some((*pid, "dmrd"))
            } else if second && is(words, "dbus-daemon") && has(words, "--system") {
                Some((*pid, "the first dbus-daemon"))
            } else {
                None
            }
        })
        .collect()
}

/// Ends them. Does nothing the next time, unless there are some again.
#[cfg(target_os = "linux")]
pub fn stop() {
    let processes = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let all: Vec<Process> = processes
        .filter_map(|entry| {
            let pid = entry.file_name().to_str()?.parse().ok()?;
            let line = std::fs::read(entry.path().join("cmdline")).ok()?;
            let words = line.split(|&byte| byte == 0);
            let words = words.map(|word| String::from_utf8_lossy(word).into_owned());
            Some((pid, words.collect()))
        })
        .collect();
    for (pid, name) in unused(&all) {
        println!("  {name} (process {pid}) is not needed and is ended");
        // SAFETY: plain numbers go in.
        unsafe { libc::kill(pid, libc::SIGTERM) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: i32, line: &str) -> Process {
        (pid, line.split(' ').map(str::to_owned).collect())
    }

    /// As they ran on the player on 2026-12-23.
    fn on_the_player() -> Vec<Process> {
        vec![
            process(1, "init"),
            process(939, "dbus-daemon --system"),
            process(961, "/usr/bin/sys_server"),
            process(
                981,
                "dbus-daemon --config-file=/usr/share/dbus-1/system.conf",
            ),
            process(1148, "/usr/libexec/bluetooth/bluetoothd -E -C"),
            process(1185, "dmrd -f TempoTec V1"),
            process(1860, "/usr/data/mnt/sd_0/.dacos/dacos run --alone"),
        ]
    }

    #[test]
    fn only_what_nobody_needs_is_ended() {
        let ended: Vec<i32> = unused(&on_the_player())
            .iter()
            .map(|(pid, _)| *pid)
            .collect();
        assert_eq!(ended, [939, 1185]);
    }

    #[test]
    fn the_only_message_bus_stays() {
        let mut all = on_the_player();
        all.retain(|(pid, _)| *pid != 981);
        let ended: Vec<i32> = unused(&all).iter().map(|(pid, _)| *pid).collect();
        assert_eq!(ended, [1185]);
    }
}
