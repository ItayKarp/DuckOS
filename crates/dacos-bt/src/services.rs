//! The stock system's Bluetooth programs, stopped while the radio is off.
//!
//! The stock system starts them when the player is turned on and leaves them
//! running with the radio off: the one that keeps the chip going
//! (`brcm_patchram_plus`), BlueZ, the agent that agrees to pairing, and
//! BlueALSA. Together they held 1.8 MB on the player (2026-12-23), and the
//! chip had its power. The message bus stays: it is small, and DACOS and the
//! programs find each other on it again.
//!
//! They are started again with the very words they were running with, which
//! are read before they are stopped: the chip's firmware and address are
//! chosen by the stock system's script, not here.

use std::io;

/// The programs, for [`crate::BluezBluetooth`]. None of the calls may take
/// longer than a few seconds.
pub trait Services: Send + std::fmt::Debug {
    /// Ends the programs and takes the chip's power away. After an error
    /// they are left alone from then on.
    fn stop(&mut self) -> io::Result<()>;
    /// Begins to start the chip and BlueZ, and does not wait for them.
    fn start(&mut self) -> io::Result<()>;
    /// BlueZ answers: starts what needs it.
    fn ready(&mut self) -> io::Result<()>;
    /// DACOS ends while they are stopped: whoever comes next has them.
    fn leave(&mut self);
}

/// Words for a shell, each kept as it is.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn quoted(words: &[String]) -> String {
    let quote = |word: &String| format!("'{}'", word.replace('\'', r"'\''"));
    words.iter().map(quote).collect::<Vec<_>>().join(" ")
}

/// Runs `words` with nobody waiting for it and nothing to read or say.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn apart(words: &[String]) -> String {
    format!("{} </dev/null >/dev/null 2>&1 &\n", quoted(words))
}

/// The chip, then BlueZ once the chip is there.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn starting(chip: &[String], bluez: &[String]) -> String {
    format!(
        "echo 1 > {POWER}\nsleep 0.2\n{}\
         n=0\nwhile [ ! -e {HCI} ] && [ $n -lt 100 ]; do sleep 0.1; n=$((n + 1)); done\n\
         hciconfig hci0 up\n{}",
        apart(chip),
        apart(bluez)
    )
}

/// The chip's power, as the stock scripts switch it.
const POWER: &str = "/sys/class/rfkill/rfkill0/state";
/// The chip has its firmware and is a Bluetooth adapter.
const HCI: &str = "/sys/class/bluetooth/hci0";

#[cfg(target_os = "linux")]
pub use player::Stock;

#[cfg(target_os = "linux")]
mod player {
    use std::io;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use super::{POWER, Services, apart, starting};

    /// The stock system has Bluetooth ready if this is there. Another
    /// program that starts meanwhile is to wait.
    const READY: &str = "/tmp/bt_init_ok";
    /// There while the programs are stopped, so that they can be started
    /// again if DACOS ends without doing so (`os/card/start.sh`).
    const RESTS: &str = "/tmp/dacos-bt-rests";
    /// Everything from the beginning, as the stock system does it. It takes
    /// some 15 s and makes `READY` in the end.
    const AFRESH: &str = "(bt_suspend; bt_resume) </dev/null >/dev/null 2>&1 &";
    /// How long the programs may take to end.
    const END: Duration = Duration::from_secs(2);

    /// The programs of the player.
    #[derive(Debug, Default)]
    pub struct Stock {
        /// With what each was started: the chip's, BlueZ, BlueALSA, the agent.
        chip: Vec<String>,
        bluez: Vec<String>,
        sound: Vec<String>,
        agent: Vec<String>,
    }

    fn shell(script: &str) -> io::Result<()> {
        let status = Command::new("sh")
            .args(["-c", script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!("sh: {status}")))
        }
    }

    /// The process whose program has this name, and its words.
    fn running(name: &str) -> Option<(i32, Vec<String>)> {
        std::fs::read_dir("/proc")
            .ok()?
            .flatten()
            .find_map(|entry| {
                let pid = entry.file_name().to_str()?.parse().ok()?;
                let line = std::fs::read(entry.path().join("cmdline")).ok()?;
                let words: Vec<String> = line
                    .split(|&byte| byte == 0)
                    .map(|word| String::from_utf8_lossy(word).into_owned())
                    .collect();
                let words = words[..words.len().saturating_sub(1)].to_vec();
                let is_it = Path::new(words.first()?).file_name()?.to_str()? == name;
                is_it.then_some((pid, words))
            })
    }

    impl Services for Stock {
        fn stop(&mut self) -> io::Result<()> {
            let there = |name: &str| {
                running(name).ok_or_else(|| io::Error::other(format!("{name} does not run")))
            };
            let chip = there("brcm_patchram_plus")?;
            let bluez = there("bluetoothd")?;
            let sound = there("bluealsa")?;
            let agent = there("bt-agent")?;
            let pids = [agent.0, sound.0, bluez.0, chip.0];
            (self.chip, self.bluez) = (chip.1, bluez.1);
            (self.sound, self.agent) = (sound.1, agent.1);
            std::fs::write(RESTS, "")?;
            let _ = std::fs::remove_file(READY);
            let _ = shell("hciconfig hci0 down");
            for pid in pids {
                // SAFETY: plain numbers go in.
                unsafe { libc::kill(pid, libc::SIGTERM) };
            }
            let began = Instant::now();
            while pids
                .iter()
                .any(|pid| Path::new(&format!("/proc/{pid}")).exists())
            {
                if began.elapsed() > END {
                    self.leave();
                    return Err(io::Error::other("they did not end"));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            std::fs::write(POWER, "0")
        }

        fn start(&mut self) -> io::Result<()> {
            Command::new("sh")
                .args(["-c", &format!("({}) &", starting(&self.chip, &self.bluez))])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|_| ())
        }

        fn ready(&mut self) -> io::Result<()> {
            shell(&(apart(&self.agent) + &apart(&self.sound)))?;
            std::fs::write(READY, "")?;
            std::fs::remove_file(RESTS)
        }

        fn leave(&mut self) {
            let _ = std::fs::remove_file(RESTS);
            let _ = shell(AFRESH);
        }
    }

    impl Stock {
        /// For a DACOS that starts: the one before it stopped the programs
        /// and ended without starting them again.
        pub fn mend() {
            if Path::new(RESTS).exists() {
                println!("bluetooth was left stopped: it is started again");
                Stock::default().leave();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(|word| word.to_string()).collect()
    }

    #[test]
    fn a_program_is_started_again_with_the_same_words() {
        let said = quoted(&words(&["dmrd", "-f", "TempoTec V1", "it's"]));
        let out = std::process::Command::new("sh")
            .args(["-c", &format!("printf '%s|' {said}")])
            .output()
            .unwrap();
        assert_eq!(out.stdout, b"dmrd|-f|TempoTec V1|it's|");
    }

    #[test]
    fn the_chip_is_started_before_bluez() {
        let script = starting(&words(&["chip", "--fast"]), &words(&["bluez"]));
        let at = |what: &str| {
            script
                .find(what)
                .unwrap_or_else(|| panic!("{what}: {script}"))
        };
        assert!(at("echo 1 >") < at("'chip' '--fast'"));
        assert!(at("'chip'") < at("hci0 ]"));
        assert!(at("hci0 up") < at("'bluez'"));
        let read = std::process::Command::new("sh")
            .args(["-n", "-c", &format!("({script}) &")])
            .status();
        assert!(read.unwrap().success(), "a shell can read it");
    }
}
