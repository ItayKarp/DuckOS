//! The player's six buttons, read from the Linux input devices.
//!
//! On the Variations V1 (read from the unit, 2026-12-18) they come from two
//! devices: `md-gpio-keys` (Power and one skip key) and `jz adc keyboard`
//! (the other skip key, Play and the two volume keys). The headset's remote
//! (`earpods_adc`) and the touch panel (`hyn_ts`) are separate devices and
//! are not read here.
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

/// One key going down or coming up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    pub code: u16,
    pub down: bool,
    /// When the kernel saw it: milliseconds of the wall clock.
    pub at_ms: f64,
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
}

#[cfg(target_os = "linux")]
pub use device::Keys;

#[cfg(target_os = "linux")]
mod device {
    use std::fs::{File, OpenOptions};
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    use super::{Edge, KeySource};

    /// The input devices that carry the six buttons.
    const DEVICES: [&str; 2] = ["md-gpio-keys", "jz adc keyboard"];
    const EV_KEY: u16 = 1;

    /// `EVIOCGRAB`, which is `_IOW('E', 0x90, int)`. The direction bits of an
    /// ioctl number are laid out differently on MIPS.
    #[cfg(any(target_arch = "mips", target_arch = "mips64"))]
    const EVIOCGRAB: u32 = 0x8004_4590;
    #[cfg(not(any(target_arch = "mips", target_arch = "mips64")))]
    const EVIOCGRAB: u32 = 0x4004_4590;

    pub struct Keys {
        files: Vec<(String, File)>,
    }

    impl Keys {
        /// Opens the button devices and takes them for this program alone,
        /// so that nothing else acts on the same presses.
        pub fn open() -> Result<Keys, String> {
            let mut files = Vec::new();
            let mut seen = Vec::new();
            let entries = std::fs::read_dir("/sys/class/input")
                .map_err(|e| format!("/sys/class/input: {e}"))?;
            let mut events: Vec<String> = entries
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.starts_with("event"))
                .collect();
            events.sort();
            for event in events {
                let name = std::fs::read_to_string(format!("/sys/class/input/{event}/device/name"))
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                seen.push(name.clone());
                if !DEVICES.contains(&name.as_str()) {
                    continue;
                }
                let path = format!("/dev/input/{event}");
                let file = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NONBLOCK)
                    .open(&path)
                    .map_err(|e| format!("{path}: {e}"))?;
                // SAFETY: EVIOCGRAB takes an int by value; the descriptor is open.
                let result =
                    unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGRAB as _, 1 as libc::c_int) };
                if result < 0 {
                    return Err(format!(
                        "taking {path} ({name}): {}",
                        std::io::Error::last_os_error()
                    ));
                }
                files.push((name, file));
            }
            if files.len() != DEVICES.len() {
                return Err(format!(
                    "expected the input devices {DEVICES:?}; this system has {seen:?}"
                ));
            }
            Ok(Keys { files })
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
            let mut edges = Vec::new();
            for (_, file) in &mut self.files {
                let mut buffer = [0u8; SIZE * 16];
                // Non-blocking: an empty queue is an error we stop at.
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
                        if event.type_ == EV_KEY && event.value != 2 {
                            edges.push(Edge {
                                code: event.code,
                                down: event.value == 1,
                                at_ms: event.time.tv_sec as f64 * 1000.0
                                    + event.time.tv_usec as f64 / 1000.0,
                            });
                        }
                    }
                }
            }
            edges.sort_by(|a, b| a.at_ms.total_cmp(&b.at_ms));
            edges
        }
    }

    impl Drop for Keys {
        fn drop(&mut self) {
            for (_, file) in &self.files {
                // SAFETY: as in `open`; zero gives the device back.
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
}
