//! The player's touch panel, read from its Linux input device.
//!
//! On the Variations V1 it is `hyn_ts`: a multi-touch panel that reports a
//! tracking number, a position and a "touching" key, then a sync mark. Only
//! the first finger is followed; the interface has no use for a second.
//!
//! Positions arrive in the panel's own units and are scaled to the screen's
//! 240×320 pixels. The range the input device states for each axis is wrong
//! on this player (it says 720×1280 while the positions are screen pixels),
//! so the range is taken from the driver's own settings where they can be
//! read, and from the input device only otherwise.
//!
//! When the screen comes on again the panel reports a finger at its corner,
//! 0,0, that is not there, and says nothing of it leaving: the next real
//! touch goes on from it (17 times in the logs up to 2026-12-20, after
//! nearly every wake). So a touch does not begin there.

// Off the player only the tests use most of this: there is no panel to read.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use dacos_ui::{HEIGHT, Touch, WIDTH};

/// One step of a touch, in screen pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    pub kind: Touch,
    pub x: f32,
    pub y: f32,
    /// When the kernel saw it: milliseconds of the wall clock.
    pub at_ms: f64,
}

/// Where touches come from. The panel on the player; a script in tests.
pub trait TouchSource {
    /// Every step that has arrived since the last call, oldest first.
    fn contacts(&mut self) -> Vec<Contact>;
}

/// No touch panel: buttons only.
pub struct NoTouch;

impl TouchSource for NoTouch {
    fn contacts(&mut self) -> Vec<Contact> {
        Vec::new()
    }
}

/// The range of one axis, as the driver states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axis {
    pub min: i32,
    pub max: i32,
}

impl Axis {
    /// A raw reading as a position along `pixels` screen pixels.
    pub fn to_pixels(self, raw: i32, pixels: usize) -> f32 {
        let span = (self.max - self.min).max(1) as f32;
        // Multiplied before dividing, so a panel that already counts in
        // pixels comes through exactly.
        let last = pixels as f32 - 1.0;
        ((raw - self.min) as f32 * last / span).clamp(0.0, last)
    }
}

/// Turns the panel's raw records into [`Contact`]s.
///
/// The panel sends the parts of a report one by one (position, touching or
/// not) and then a sync mark; nothing is known until the mark.
#[derive(Debug, Clone)]
pub struct Assembler {
    x_axis: Axis,
    y_axis: Axis,
    x: i32,
    y: i32,
    /// What the report being assembled says, and what the last one said.
    touching: bool,
    was_touching: bool,
    /// Which finger slot the records being read belong to.
    slot: i32,
}

pub const EV_SYN: u16 = 0;
pub const EV_KEY: u16 = 1;
pub const EV_ABS: u16 = 3;
pub const SYN_REPORT: u16 = 0;
pub const BTN_TOUCH: u16 = 0x14a;
pub const ABS_MT_SLOT: u16 = 0x2f;
pub const ABS_MT_POSITION_X: u16 = 0x35;
pub const ABS_MT_POSITION_Y: u16 = 0x36;
pub const ABS_MT_TRACKING_ID: u16 = 0x39;

impl Assembler {
    pub fn new(x_axis: Axis, y_axis: Axis) -> Assembler {
        Assembler {
            x_axis,
            y_axis,
            x: 0,
            y: 0,
            touching: false,
            was_touching: false,
            slot: 0,
        }
    }

    /// Where the last touch before this was, in the panel's units.
    pub fn starting_at(mut self, x: i32, y: i32) -> Assembler {
        self.x = x;
        self.y = y;
        self
    }

    /// Takes one raw record. Returns a contact when a report is complete and
    /// says something new.
    pub fn feed(&mut self, kind: u16, code: u16, value: i32, at_ms: f64) -> Option<Contact> {
        match (kind, code) {
            (EV_ABS, ABS_MT_SLOT) => self.slot = value,
            // Everything else about a second finger is ignored.
            (EV_ABS, _) if self.slot != 0 => {}
            (EV_ABS, ABS_MT_POSITION_X) => self.x = value,
            (EV_ABS, ABS_MT_POSITION_Y) => self.y = value,
            // A tracking number means a finger is down; -1 means it left.
            (EV_ABS, ABS_MT_TRACKING_ID) => self.touching = value >= 0,
            (EV_KEY, BTN_TOUCH) => self.touching = value != 0,
            (EV_SYN, SYN_REPORT) => {
                if !self.was_touching && self.touching && (self.x, self.y) == (0, 0) {
                    // It begins where the finger is first seen elsewhere.
                    return None;
                }
                let kind = match (self.was_touching, self.touching) {
                    (false, true) => Touch::Down,
                    (true, true) => Touch::Move,
                    (true, false) => Touch::Up,
                    (false, false) => return None,
                };
                self.was_touching = self.touching;
                return Some(Contact {
                    kind,
                    x: self.x_axis.to_pixels(self.x, WIDTH),
                    y: self.y_axis.to_pixels(self.y, HEIGHT),
                    at_ms,
                });
            }
            _ => {}
        }
        None
    }
}

#[cfg(target_os = "linux")]
pub use device::Panel;

#[cfg(target_os = "linux")]
mod device {
    use std::fs::{File, OpenOptions};
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    use super::{ABS_MT_POSITION_X, ABS_MT_POSITION_Y, Assembler, Axis, Contact, TouchSource};

    /// The touch panel's name on the Variations V1.
    const DEVICE: &str = "hyn_ts";

    /// `EVIOCGRAB` and `EVIOCGABS(axis)`. The direction bits of an ioctl
    /// number are laid out differently on MIPS.
    #[cfg(any(target_arch = "mips", target_arch = "mips64"))]
    const EVIOCGRAB: u32 = 0x8004_4590;
    #[cfg(not(any(target_arch = "mips", target_arch = "mips64")))]
    const EVIOCGRAB: u32 = 0x4004_4590;
    #[cfg(any(target_arch = "mips", target_arch = "mips64"))]
    const EVIOCGABS: u32 = 0x4018_4540;
    #[cfg(not(any(target_arch = "mips", target_arch = "mips64")))]
    const EVIOCGABS: u32 = 0x8018_4540;

    pub struct Panel {
        file: File,
        assembler: Assembler,
        x: Axis,
        y: Axis,
    }

    /// An axis as the input device describes it: its stated range, and
    /// where the last touch was.
    fn axis(file: &File, code: u16) -> Result<(Axis, i32), String> {
        // SAFETY: zeroes are a valid `input_absinfo`, which is plain numbers.
        let mut info: libc::input_absinfo = unsafe { std::mem::zeroed() };
        // SAFETY: the request fills one `input_absinfo` through this pointer.
        let result = unsafe {
            libc::ioctl(
                file.as_raw_fd(),
                (EVIOCGABS + u32::from(code)) as _,
                &mut info as *mut libc::input_absinfo,
            )
        };
        if result < 0 {
            return Err(format!(
                "reading the touch panel's range: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok((
            Axis {
                min: info.minimum,
                max: info.maximum,
            },
            info.value,
        ))
    }

    /// The range the touch driver was set up with, from its parameters: on
    /// the Variations V1, `cst_x_coords_min` 0 and `cst_x_coords_max` 240.
    fn driver_axis(name: &str) -> Option<Axis> {
        let read = |end: &str| -> Option<i32> {
            let path = format!("/sys/module/cst8xx_touch/parameters/cst_{name}_coords_{end}");
            std::fs::read_to_string(path).ok()?.trim().parse().ok()
        };
        let (min, max) = (read("min")?, read("max")?);
        // The maximum is one past the last position, as a size is.
        (max > min).then_some(Axis { min, max: max - 1 })
    }

    impl Panel {
        /// Opens the touch panel and takes it for this program alone.
        pub fn open() -> Result<Panel, String> {
            let entries = std::fs::read_dir("/sys/class/input")
                .map_err(|e| format!("/sys/class/input: {e}"))?;
            let event = entries
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.starts_with("event"))
                .find(|event| {
                    std::fs::read_to_string(format!("/sys/class/input/{event}/device/name"))
                        .is_ok_and(|name| name.trim() == DEVICE)
                })
                .ok_or_else(|| format!("no input device named {DEVICE}"))?;
            let path = format!("/dev/input/{event}");
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&path)
                .map_err(|e| format!("{path}: {e}"))?;
            let (stated_x, last_x) = axis(&file, ABS_MT_POSITION_X)?;
            let (stated_y, last_y) = axis(&file, ABS_MT_POSITION_Y)?;
            let x = driver_axis("x").unwrap_or(stated_x);
            let y = driver_axis("y").unwrap_or(stated_y);
            // SAFETY: EVIOCGRAB takes an int by value; the descriptor is open.
            let result = unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGRAB as _, 1 as libc::c_int) };
            if result < 0 {
                return Err(format!(
                    "taking {path}: {}",
                    std::io::Error::last_os_error()
                ));
            }
            Ok(Panel {
                file,
                // The kernel only sends a position when it changes, so a
                // first touch at the spot of the last one before this
                // program started would otherwise seem to be at the corner.
                assembler: Assembler::new(x, y).starting_at(last_x, last_y),
                x,
                y,
            })
        }

        pub fn describe(&self) -> String {
            format!(
                "{DEVICE}, across {}..{}, down {}..{}",
                self.x.min, self.x.max, self.y.min, self.y.max
            )
        }
    }

    impl TouchSource for Panel {
        fn contacts(&mut self) -> Vec<Contact> {
            const SIZE: usize = std::mem::size_of::<libc::input_event>();
            let mut contacts = Vec::new();
            let mut buffer = [0u8; SIZE * 32];
            // Non-blocking: an empty queue is an error we stop at.
            while let Ok(read) = self.file.read(&mut buffer) {
                if read < SIZE {
                    break;
                }
                for record in buffer[..read].chunks_exact(SIZE) {
                    // SAFETY: `record` is SIZE bytes of a kernel `struct
                    // input_event`, plain data; read unaligned from bytes.
                    let event: libc::input_event =
                        unsafe { std::ptr::read_unaligned(record.as_ptr().cast()) };
                    let at_ms =
                        event.time.tv_sec as f64 * 1000.0 + event.time.tv_usec as f64 / 1000.0;
                    contacts.extend(self.assembler.feed(
                        event.type_,
                        event.code,
                        event.value,
                        at_ms,
                    ));
                }
            }
            contacts
        }
    }

    impl Drop for Panel {
        fn drop(&mut self) {
            // SAFETY: as in `open`; zero gives the device back.
            unsafe { libc::ioctl(self.file.as_raw_fd(), EVIOCGRAB as _, 0 as libc::c_int) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> Assembler {
        Assembler::new(Axis { min: 0, max: 239 }, Axis { min: 0, max: 319 })
    }

    #[test]
    fn a_tap_is_a_down_and_an_up_at_the_same_place() {
        let mut a = panel();
        assert_eq!(a.feed(EV_ABS, ABS_MT_TRACKING_ID, 7, 1.0), None);
        assert_eq!(a.feed(EV_ABS, ABS_MT_POSITION_X, 120, 1.0), None);
        assert_eq!(a.feed(EV_ABS, ABS_MT_POSITION_Y, 200, 1.0), None);
        assert_eq!(
            a.feed(EV_KEY, BTN_TOUCH, 1, 1.0),
            None,
            "nothing until the sync mark"
        );
        let down = a.feed(EV_SYN, SYN_REPORT, 0, 1.0).unwrap();
        assert_eq!((down.kind, down.x, down.y), (Touch::Down, 120.0, 200.0));
        assert_eq!(a.feed(EV_ABS, ABS_MT_TRACKING_ID, -1, 9.0), None);
        assert_eq!(a.feed(EV_KEY, BTN_TOUCH, 0, 9.0), None);
        let up = a.feed(EV_SYN, SYN_REPORT, 0, 9.0).unwrap();
        assert_eq!(
            (up.kind, up.x, up.y, up.at_ms),
            (Touch::Up, 120.0, 200.0, 9.0)
        );
        assert_eq!(
            a.feed(EV_SYN, SYN_REPORT, 0, 10.0),
            None,
            "an empty report says nothing"
        );
    }

    #[test]
    fn a_drag_is_moves_between_them_and_only_the_changed_axis_is_sent() {
        let mut a = panel();
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, 1, 0.0);
        a.feed(EV_ABS, ABS_MT_POSITION_X, 100, 0.0);
        a.feed(EV_ABS, ABS_MT_POSITION_Y, 300, 0.0);
        assert_eq!(
            a.feed(EV_SYN, SYN_REPORT, 0, 0.0).unwrap().kind,
            Touch::Down
        );
        // The panel only repeats what changed: here, the height.
        a.feed(EV_ABS, ABS_MT_POSITION_Y, 250, 16.0);
        let moved = a.feed(EV_SYN, SYN_REPORT, 0, 16.0).unwrap();
        assert_eq!((moved.kind, moved.x, moved.y), (Touch::Move, 100.0, 250.0));
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, -1, 32.0);
        assert_eq!(a.feed(EV_SYN, SYN_REPORT, 0, 32.0).unwrap().kind, Touch::Up);
    }

    #[test]
    fn a_first_touch_where_the_last_one_was_is_not_at_the_corner() {
        // The kernel sends no position for it: nothing changed.
        let mut a = panel().starting_at(150, 90);
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, 3, 0.0);
        a.feed(EV_KEY, BTN_TOUCH, 1, 0.0);
        let down = a.feed(EV_SYN, SYN_REPORT, 0, 0.0).unwrap();
        assert_eq!((down.kind, down.x, down.y), (Touch::Down, 150.0, 90.0));
    }

    #[test]
    fn the_finger_at_the_corner_after_the_screen_came_on_is_not_one() {
        let mut a = panel().starting_at(150, 90);
        // As the panel reports it on waking: down at 0,0, and then nothing.
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, 4, 0.0);
        a.feed(EV_ABS, ABS_MT_POSITION_X, 0, 0.0);
        a.feed(EV_ABS, ABS_MT_POSITION_Y, 0, 0.0);
        assert_eq!(a.feed(EV_SYN, SYN_REPORT, 0, 0.0), None);
        // A real finger, seconds later, is the same touch to the panel.
        a.feed(EV_ABS, ABS_MT_POSITION_X, 179, 4_000.0);
        a.feed(EV_ABS, ABS_MT_POSITION_Y, 71, 4_000.0);
        let down = a.feed(EV_SYN, SYN_REPORT, 0, 4_000.0).unwrap();
        assert_eq!((down.kind, down.x, down.y), (Touch::Down, 179.0, 71.0));
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, -1, 4_080.0);
        let up = a.feed(EV_SYN, SYN_REPORT, 0, 4_080.0).unwrap();
        assert_eq!((up.kind, up.x, up.y), (Touch::Up, 179.0, 71.0));
        // One that does leave by itself was nothing at all.
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, 5, 5_000.0);
        a.feed(EV_ABS, ABS_MT_POSITION_X, 0, 5_000.0);
        a.feed(EV_ABS, ABS_MT_POSITION_Y, 0, 5_000.0);
        assert_eq!(a.feed(EV_SYN, SYN_REPORT, 0, 5_000.0), None);
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, -1, 5_020.0);
        assert_eq!(a.feed(EV_SYN, SYN_REPORT, 0, 5_020.0), None);
    }

    #[test]
    fn a_second_finger_is_ignored() {
        let mut a = panel();
        a.feed(EV_ABS, ABS_MT_SLOT, 0, 0.0);
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, 1, 0.0);
        a.feed(EV_ABS, ABS_MT_POSITION_X, 10, 0.0);
        a.feed(EV_ABS, ABS_MT_POSITION_Y, 20, 0.0);
        a.feed(EV_SYN, SYN_REPORT, 0, 0.0);
        a.feed(EV_ABS, ABS_MT_SLOT, 1, 5.0);
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, 2, 5.0);
        a.feed(EV_ABS, ABS_MT_POSITION_X, 200, 5.0);
        a.feed(EV_ABS, ABS_MT_POSITION_Y, 300, 5.0);
        let still = a.feed(EV_SYN, SYN_REPORT, 0, 5.0).unwrap();
        assert_eq!((still.kind, still.x, still.y), (Touch::Move, 10.0, 20.0));
        // The second finger leaving does not lift the first.
        a.feed(EV_ABS, ABS_MT_TRACKING_ID, -1, 6.0);
        assert_eq!(
            a.feed(EV_SYN, SYN_REPORT, 0, 6.0).unwrap().kind,
            Touch::Move
        );
    }

    #[test]
    fn panel_units_are_scaled_to_screen_pixels() {
        // A panel that counts 0..4095 both ways.
        let axis = Axis { min: 0, max: 4095 };
        assert_eq!(axis.to_pixels(0, WIDTH), 0.0);
        assert_eq!(axis.to_pixels(4095, WIDTH), 239.0);
        assert!((axis.to_pixels(2048, HEIGHT) - 159.5).abs() < 0.1);
        assert_eq!(
            axis.to_pixels(9999, WIDTH),
            239.0,
            "out of range is the edge"
        );
        // A range that is not there at all does not divide by zero.
        assert_eq!(Axis { min: 0, max: 0 }.to_pixels(5, WIDTH), 239.0);
    }
}
