//! The player's clock: the system's, kept by the battery-backed one while the
//! player is off, and the time zone, which is remembered on the card.
//!
//! The vendor's system is left as it is: its own zone (`/etc/localtime`) is
//! used until one is chosen here, and is never changed.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};

use dacos_ui_model::clock::{Clock, Local, Rule, State};

type Now = Box<dyn Fn() -> u32>;
type Set = Box<dyn Fn(u32) -> Result<(), String>>;

pub struct SystemClock {
    now: Now,
    set: Set,
    zone: Option<(String, Rule)>,
    file: PathBuf,
    state: State,
    /// How far local time is ahead of UTC now, for whoever writes the time
    /// of day down (the listening log).
    ahead: Arc<AtomicI32>,
}

impl SystemClock {
    /// The real clock, with the zone kept in `file`.
    pub fn open(file: PathBuf) -> SystemClock {
        SystemClock::over(file, Box::new(crate::run::now_s), Box::new(set_system))
    }

    fn over(file: PathBuf, now: Now, set: Set) -> SystemClock {
        let zone = std::fs::read_to_string(&file).ok().and_then(|name| {
            let name = name.trim();
            Some((name.to_string(), Rule::of(name)?))
        });
        let mut clock = SystemClock {
            now,
            set,
            file,
            state: State {
                utc: 0,
                offset_s: 0,
                zone: zone.as_ref().map(|(name, _)| name.clone()),
            },
            zone,
            ahead: Arc::default(),
        };
        clock.look();
        clock
    }

    /// Follows the offset, which changes with the zone and with summer time.
    pub fn ahead(&self) -> Arc<AtomicI32> {
        self.ahead.clone()
    }

    fn offset_at(&self, utc: u32) -> i32 {
        match &self.zone {
            Some((_, rule)) => rule.offset_s(utc),
            None => crate::run::utc_offset_s(utc),
        }
    }

    /// Reads the clock. The offset is worked out once a minute.
    fn look(&mut self) {
        let minute = (self.now)() / 60 * 60;
        if minute != self.state.utc {
            self.state.utc = minute;
            self.state.offset_s = self.offset_at(minute);
            self.ahead.store(self.state.offset_s, Ordering::Relaxed);
        }
    }
}

impl Clock for SystemClock {
    fn state(&self) -> State {
        self.state.clone()
    }

    fn tick(&mut self, _elapsed_ms: u32) {
        self.look();
    }

    fn set(&mut self, to: Local) {
        let utc = to.to_utc(|utc| self.offset_at(utc));
        match (self.set)(utc) {
            Ok(()) => println!("  clock set to {utc}"),
            Err(why) => println!("  the clock was not set: {why}"),
        }
        self.look();
    }

    fn set_zone(&mut self, zone: &str) {
        let Some(rule) = Rule::of(zone) else {
            return;
        };
        if let Err(why) = std::fs::write(&self.file, zone) {
            println!("  the time zone was not kept: {why}");
        }
        self.zone = Some((zone.to_string(), rule));
        self.state.zone = Some(zone.to_string());
        self.state.utc = 0;
        self.look();
    }
}

/// Sets the system's clock, and the battery-backed one from it, so that the
/// time is still right after the player has been off. Both keep UTC.
#[cfg(target_os = "linux")]
fn set_system(utc: u32) -> Result<(), String> {
    use std::os::fd::AsRawFd;

    let failed = |what: &str| format!("{what}: {}", std::io::Error::last_os_error());
    // SAFETY: the structs are plain numbers, filled in before they are
    // passed, and outlive the calls.
    unsafe {
        let mut time: libc::timespec = std::mem::zeroed();
        time.tv_sec = utc as libc::time_t;
        if libc::clock_settime(libc::CLOCK_REALTIME, &time) != 0 {
            return Err(failed("the system's clock"));
        }
        let rtc = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/rtc0")
            .map_err(|e| format!("/dev/rtc0: {e}"))?;
        let mut parts: libc::tm = std::mem::zeroed();
        libc::gmtime_r(&time.tv_sec, &mut parts);
        // The kernel's `struct rtc_time`.
        let parts: [libc::c_int; 9] = [
            parts.tm_sec,
            parts.tm_min,
            parts.tm_hour,
            parts.tm_mday,
            parts.tm_mon,
            parts.tm_year,
            parts.tm_wday,
            parts.tm_yday,
            0,
        ];
        // `_IOW('p', 0x0a, struct rtc_time)`, which MIPS numbers its own way.
        const WRITE: u32 = if cfg!(target_arch = "mips") {
            4 << 29
        } else {
            1 << 30
        };
        const RTC_SET_TIME: u32 =
            WRITE | (size_of::<[libc::c_int; 9]>() as u32) << 16 | (b'p' as u32) << 8 | 0x0a;
        if libc::ioctl(rtc.as_raw_fd(), RTC_SET_TIME as _, parts.as_ptr()) != 0 {
            return Err(failed("the battery-backed clock"));
        }
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn set_system(_utc: u32) -> Result<(), String> {
    Err("only the player's clock is set".into())
}

/// Sets the clock from the network, once one has been joined. A name server
/// may take a moment to be there, so it is asked more than once.
#[cfg(target_os = "linux")]
pub fn set_from_network() {
    use dacos_net::time::{RESOLV_CONF, SERVER, from_network};
    use std::time::Duration;

    let mut last = String::new();
    for _ in 0..4 {
        match from_network(SERVER, RESOLV_CONF.as_ref()) {
            Ok(utc) => {
                match set_system(utc) {
                    Ok(()) => println!("  clock set over Wi-Fi to {utc}"),
                    Err(why) => println!("  the clock was not set: {why}"),
                }
                return;
            }
            Err(why) => last = why.to_string(),
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    println!("  no time from the network: {last}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn the_clock_is_set_by_the_zone_which_is_remembered() {
        let file = std::env::temp_dir().join(format!("dacos-zone-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        // What the player's clock read on 2026-12-19.
        let system = Rc::new(Cell::new(1_583_178_083));
        let open = || {
            let (read, write) = (system.clone(), system.clone());
            SystemClock::over(
                file.clone(),
                Box::new(move || read.get()),
                Box::new(move |utc| {
                    write.set(utc);
                    Ok(())
                }),
            )
        };
        let mut clock = open();
        assert_eq!(clock.state().zone, None);
        assert!(!clock.state().is_set());

        clock.set_zone("Asia/Jerusalem");
        clock.set(Local {
            year: 2026,
            month: 12,
            day: 19,
            hour: 20,
            minute: 15,
            second: 0,
        });
        assert_eq!(system.get(), 1_797_704_100, "18:15 UTC");
        assert_eq!(clock.state().text().as_deref(), Some("20:15"));

        // Found again at the next start; the summer comes by itself, and
        // whoever follows the offset hears of it.
        let mut clock = open();
        let ahead = clock.ahead();
        assert_eq!(clock.state().zone.as_deref(), Some("Asia/Jerusalem"));
        assert_eq!(ahead.load(Ordering::Relaxed), 2 * 3600);
        system.set(1_814_000_000);
        clock.tick(16);
        assert_eq!(ahead.load(Ordering::Relaxed), 3 * 3600);
        let _ = std::fs::remove_file(&file);
    }
}
