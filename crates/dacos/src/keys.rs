//! The player's six buttons, read from the Linux input devices.
//!
//! On the Variations V1 (read from the unit, 2026-12-18) they come from two
//! devices: `md-gpio-keys` (Power and one skip key) and `jz adc keyboard`
//! (the other skip key, Play and the two volume keys). The headset's remote
//! (`earpods_adc`) and the touch panel (`hyn_ts`) are separate devices and
//! are not read here.
//!
//! **Bluetooth headphones' buttons** are read here too. While headphones or
//! a speaker are connected, BlueZ makes an input device for their remote
//! control (AVRCP), named after them: "airpods pro 3 (AVRCP)". It comes and
//! goes with the connection, so the devices are looked for again whenever
//! the kernel says that one came, and every few seconds besides. Their keys
//! are not the player's buttons: they are always the transport, on every
//! screen ([`remote_for`]).
//!
//! The kernel reports plain key-down and key-up edges with no repeats; short
//! and long presses are worked out by `dacos_ui_model::PressDetector`.

use dacos_ui_model::Button;

/// Linux key codes (`linux/input-event-codes.h`).
pub const KEY_VOLUMEDOWN: u16 = 114;
pub const KEY_VOLUMEUP: u16 = 115;
pub const KEY_POWER: u16 = 116;
pub const KEY_NEXTSONG: u16 = 163;
pub const KEY_PLAYPAUSE: u16 = 164;
pub const KEY_PREVIOUSSONG: u16 = 165;
pub const KEY_STOPCD: u16 = 166;
pub const KEY_PLAYCD: u16 = 200;
pub const KEY_PAUSECD: u16 = 201;

/// One key going down or coming up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub code: u16,
    pub down: bool,
    /// When the kernel saw it: milliseconds of the wall clock.
    pub at_ms: f64,
    /// From the remote control of Bluetooth headphones, not the player.
    pub remote: bool,
}

/// What a press on headphones asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remote {
    /// Play, or pause. Headphones send "play" or "pause" by what they
    /// believe is going on, and they cannot know: DACOS does not tell them.
    /// AirPods hear sound while the music is paused (the line is kept full
    /// of silence for 20 s), so they would say "pause" to a paused song.
    /// Either word, then, turns it over.
    Toggle,
    /// Stop: a pause, and nothing if nothing plays.
    Stop,
    Next,
    Previous,
}

/// The headphones' keys, as BlueZ names them. Unlike the player's own two,
/// Next is next. Their volume is left alone: headphones that have one say
/// their level another way, and the keys would change it twice.
pub fn remote_for(code: u16) -> Option<Remote> {
    Some(match code {
        KEY_PLAYCD | KEY_PAUSECD | KEY_PLAYPAUSE => Remote::Toggle,
        KEY_STOPCD => Remote::Stop,
        KEY_NEXTSONG => Remote::Next,
        KEY_PREVIOUSSONG => Remote::Previous,
        _ => return None,
    })
}

/// Whether an input device is the remote control of Bluetooth headphones.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn is_remote(name: &str) -> bool {
    name.ends_with(" (AVRCP)")
}

/// Which button a key code is.
///
/// The two skip keys are named the wrong way round by the stock kernel:
/// the upper of the two on the player's side, which the stock system treats
/// as Previous, reports `KEY_NEXTSONG`, and the lower reports
/// `KEY_PREVIOUSSONG`. Other owners' notes say so, and the owner confirmed it
/// on their unit on 2026-12-18: with this mapping Next moved the highlight
/// down and Previous up.
pub fn button_for(code: u16) -> Option<Button> {
    Some(match code {
        KEY_VOLUMEUP => Button::VolumeUp,
        KEY_VOLUMEDOWN => Button::VolumeDown,
        KEY_POWER => Button::Power,
        KEY_PLAYPAUSE => Button::Play,
        KEY_NEXTSONG => Button::Previous,
        KEY_PREVIOUSSONG => Button::Next,
        _ => return None,
    })
}

/// Where key edges come from. The input devices on the player; a script in tests.
pub trait KeySource {
    /// Every edge that has arrived since the last call, oldest first.
    fn edges(&mut self) -> Vec<Edge>;

    /// How often the wire of the Power button has changed since the player
    /// was turned on, if that is known. It counts what the kernel took for no
    /// press as well.
    fn power_signals(&mut self) -> Option<u64> {
        None
    }
}

/// That number in the kernel's table of interrupts.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn power_signals_in(interrupts: &str) -> Option<u64> {
    let line = interrupts
        .lines()
        .find(|line| line.split_whitespace().last() == Some("KEY_POWER"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(target_os = "linux")]
pub use device::Keys;

#[cfg(target_os = "linux")]
mod device {
    use std::fs::{File, OpenOptions};
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use super::{Edge, KeySource, is_remote, power_signals_in};

    /// How often the headphones' devices are looked for when nobody says.
    const LOOK_EVERY: Duration = Duration::from_secs(5);

    /// The input devices that carry the six buttons.
    const DEVICES: [&str; 2] = ["md-gpio-keys", "jz adc keyboard"];
    const EV_KEY: u16 = 1;
    /// The kernel had no more room for what was not read, and let it go.
    const EV_SYN: u16 = 0;
    const SYN_DROPPED: u16 = 3;

    /// `EVIOCGRAB`, which is `_IOW('E', 0x90, int)`. The direction bits of an
    /// ioctl number are laid out differently on MIPS.
    #[cfg(any(target_arch = "mips", target_arch = "mips64"))]
    const EVIOCGRAB: u32 = 0x8004_4590;
    #[cfg(not(any(target_arch = "mips", target_arch = "mips64")))]
    const EVIOCGRAB: u32 = 0x4004_4590;

    pub struct Keys {
        files: Vec<(String, File)>,
        /// The headphones' remote controls, by the event device they are.
        remotes: Vec<(String, String, File)>,
        /// Rung when the kernel says that an input device came or went.
        bell: Arc<AtomicBool>,
        looked: Instant,
    }

    /// Opens an input device, and takes it for this program alone, so that
    /// nothing else acts on the same presses.
    fn take(event: &str, name: &str) -> Result<File, String> {
        let path = format!("/dev/input/{event}");
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
            .map_err(|e| format!("{path}: {e}"))?;
        // SAFETY: EVIOCGRAB takes an int by value; the descriptor is open.
        let result = unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGRAB as _, 1 as libc::c_int) };
        if result < 0 {
            return Err(format!(
                "taking {path} ({name}): {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(file)
    }

    /// The input devices there are, as (`eventN`, name), in order.
    fn devices() -> Result<Vec<(String, String)>, String> {
        let entries =
            std::fs::read_dir("/sys/class/input").map_err(|e| format!("/sys/class/input: {e}"))?;
        let mut events: Vec<String> = entries
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.starts_with("event"))
            .collect();
        events.sort();
        Ok(events
            .into_iter()
            .map(|event| {
                let name = std::fs::read_to_string(format!("/sys/class/input/{event}/device/name"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                (event, name)
            })
            .collect())
    }

    impl Keys {
        /// Opens the button devices and takes them for this program alone,
        /// so that nothing else acts on the same presses.
        pub fn open() -> Result<Keys, String> {
            let mut files = Vec::new();
            let all = devices()?;
            for (event, name) in &all {
                if DEVICES.contains(&name.as_str()) {
                    files.push((name.clone(), take(event, name)?));
                }
            }
            if files.len() != DEVICES.len() {
                let seen: Vec<&String> = all.iter().map(|(_, name)| name).collect();
                return Err(format!(
                    "expected the input devices {DEVICES:?}; this system has {seen:?}"
                ));
            }
            let bell = Arc::new(AtomicBool::new(false));
            if let Err(why) = crate::uevent::ring_for("input", bell.clone()) {
                println!("  headphones' buttons are only looked for every few seconds: {why}");
            }
            let mut keys = Keys {
                files,
                remotes: Vec::new(),
                bell,
                looked: Instant::now(),
            };
            keys.look_for_remotes();
            Ok(keys)
        }

        /// Opens the headphones' remote controls that have come.
        fn look_for_remotes(&mut self) {
            self.looked = Instant::now();
            let Ok(all) = devices() else { return };
            // Gone with their headphones.
            self.remotes
                .retain(|(event, name, _)| all.iter().any(|(e, n)| e == event && n == name));
            for (event, name) in all {
                if !is_remote(&name) || self.remotes.iter().any(|(e, _, _)| *e == event) {
                    continue;
                }
                match take(&event, &name) {
                    Ok(file) => {
                        println!("buttons: {name} too");
                        self.remotes.push((event, name, file));
                    }
                    Err(why) => println!("buttons: {why}"),
                }
            }
        }

        pub fn describe(&self) -> String {
            self.files
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>()
                .join(" + ")
        }
    }

    impl KeySource for Keys {
        fn edges(&mut self) -> Vec<Edge> {
            const SIZE: usize = std::mem::size_of::<libc::input_event>();
            if self.bell.swap(false, Ordering::SeqCst) || self.looked.elapsed() >= LOOK_EVERY {
                self.look_for_remotes();
            }
            let mut edges = Vec::new();
            let player = self.files.iter_mut().map(|(_, file)| (file, false));
            let remotes = self.remotes.iter_mut().map(|(_, _, file)| (file, true));
            for (file, remote) in player.chain(remotes) {
                let mut buffer = [0u8; SIZE * 16];
                // Non-blocking: an empty queue is an error we stop at, and
                // so is a device that has gone.
                while let Ok(read) = file.read(&mut buffer) {
                    if read < SIZE {
                        break;
                    }
                    for record in buffer[..read].chunks_exact(SIZE) {
                        // SAFETY: `record` is SIZE bytes of a kernel
                        // `struct input_event`, which is plain data;
                        // `read_unaligned` copes with the byte buffer.
                        let event: libc::input_event =
                            unsafe { std::ptr::read_unaligned(record.as_ptr().cast()) };
                        if (event.type_, event.code) == (EV_SYN, SYN_DROPPED) {
                            println!("  buttons: presses were lost");
                        }
                        if event.type_ == EV_KEY && event.value != 2 {
                            edges.push(Edge {
                                code: event.code,
                                down: event.value == 1,
                                at_ms: event.time.tv_sec as f64 * 1000.0
                                    + event.time.tv_usec as f64 / 1000.0,
                                remote,
                            });
                        }
                    }
                }
            }
            edges.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
            edges
        }

        fn power_signals(&mut self) -> Option<u64> {
            power_signals_in(&std::fs::read_to_string("/proc/interrupts").ok()?)
        }
    }

    impl Drop for Keys {
        fn drop(&mut self) {
            let remotes = self.remotes.iter().map(|(_, _, file)| file);
            for file in self.files.iter().map(|(_, file)| file).chain(remotes) {
                // SAFETY: as in `take`; zero gives the device back.
                unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGRAB as _, 0 as libc::c_int) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_buttons_and_nothing_else() {
        assert_eq!(button_for(KEY_POWER), Some(Button::Power));
        assert_eq!(button_for(KEY_VOLUMEUP), Some(Button::VolumeUp));
        assert_eq!(button_for(KEY_VOLUMEDOWN), Some(Button::VolumeDown));
        assert_eq!(button_for(KEY_PLAYPAUSE), Some(Button::Play));
        // Swapped on purpose: see `button_for`.
        assert_eq!(button_for(KEY_NEXTSONG), Some(Button::Previous));
        assert_eq!(button_for(KEY_PREVIOUSSONG), Some(Button::Next));
        // The headset remote's fast-forward, and a touch.
        assert_eq!(button_for(208), None);
        assert_eq!(button_for(330), None);
    }

    #[test]
    fn the_signals_of_power_are_found_among_the_interrupts() {
        // As on the player, 2026-12-22.
        let table = "           CPU0       \n \
             97:         58      GPIO  31  KEY_POWER\n \
             98:          0      GPIO  28  KEY_PREVIOUSSONG\n";
        assert_eq!(power_signals_in(table), Some(58));
        assert_eq!(power_signals_in("           CPU0       \n"), None);
    }

    #[test]
    fn headphones_buttons_are_the_transport_the_right_way_round() {
        assert_eq!(remote_for(KEY_PLAYCD), Some(Remote::Toggle));
        assert_eq!(remote_for(KEY_PAUSECD), Some(Remote::Toggle));
        assert_eq!(remote_for(KEY_PLAYPAUSE), Some(Remote::Toggle));
        assert_eq!(remote_for(KEY_STOPCD), Some(Remote::Stop));
        assert_eq!(remote_for(KEY_NEXTSONG), Some(Remote::Next));
        assert_eq!(remote_for(KEY_PREVIOUSSONG), Some(Remote::Previous));
        // Volume, and fast-forward held.
        assert_eq!(remote_for(KEY_VOLUMEUP), None);
        assert_eq!(remote_for(208), None);
    }

    #[test]
    fn the_headphones_remote_control_is_known_by_its_name() {
        // As BlueZ named them on the player, 2026-12-20.
        assert!(is_remote("airpods pro 3 (AVRCP)"));
        assert!(is_remote("JBL Charge 5 (AVRCP)"));
        assert!(!is_remote("jz adc keyboard"));
        assert!(!is_remote("earpods_adc"));
    }
}
