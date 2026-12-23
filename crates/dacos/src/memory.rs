//! Memory that DACOS has no use for any more goes back to the system.
//!
//! The allocator keeps what was freed, for the next one who asks. After a
//! busy time (songs that came one after the other, a big cover) that was
//! megabytes on the player: it had held 18 MB and still held 11 (2026-12-23).
//! And it keeps a store of its own for nearly every thread, of which DACOS
//! has sixteen, most of them asleep.

/// The screen has to be off for so long before anything is given back.
const FIRST_MS: f64 = 1_000.0;
/// And after that it is done this often, for as long as it stays off: songs
/// may still be coming.
const EVERY_MS: f64 = 60_000.0;

/// When to give memory back: only with the screen off, because everybody who
/// asks for memory meanwhile has to wait a moment.
#[derive(Default)]
pub struct Quiet {
    next: Option<f64>,
}

impl Quiet {
    /// Whether to do it now.
    pub fn is_due(&mut self, screen_on: bool, now_ms: f64) -> bool {
        if screen_on {
            self.next = None;
            return false;
        }
        let due = *self.next.get_or_insert(now_ms + FIRST_MS) <= now_ms;
        if due {
            self.next = Some(now_ms + EVERY_MS);
        }
        due
    }
}

/// To be called before there is any other thread.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn set_up() {
    // SAFETY: plain numbers go in, and failing does no harm.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        // One store for the interface and one for everybody else.
        libc::mallopt(libc::M_ARENA_MAX, 2);
        // What is bigger than a picture of the screen (150 KB) goes back as
        // soon as it is freed. Said here, the size does not grow by itself.
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 256 * 1024);
    }
}

/// Gives back what is free. Returns how much that was, in KB, and how long
/// it took in ms, if it was enough to speak of.
pub fn give_back() -> Option<(usize, f64)> {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        let before = held_kb()?;
        let began = std::time::Instant::now();
        // SAFETY: it takes a number, and may be called at any time.
        unsafe { libc::malloc_trim(0) };
        let took = began.elapsed().as_secs_f64() * 1000.0;
        let back = before.saturating_sub(held_kb()?);
        (back >= 256).then_some((back, took))
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    None
}

/// What DACOS holds that is its own, without the program and the libraries.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn held_kb() -> Option<usize> {
    let pages = std::fs::read_to_string("/proc/self/statm").ok()?;
    let mut pages = pages.split(' ').skip(1).map(str::parse::<usize>);
    let (all, shared) = (pages.next()?.ok()?, pages.next()?.ok()?);
    Some(all.saturating_sub(shared) * 4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_given_back_only_while_the_screen_is_off() {
        let mut quiet = Quiet::default();
        assert!(!quiet.is_due(true, 0.0));
        assert!(!quiet.is_due(false, 5_000.0), "it has only just gone off");
        assert!(!quiet.is_due(false, 5_900.0));
        assert!(quiet.is_due(false, 6_000.0));
        assert!(!quiet.is_due(false, 6_033.0), "once");
        assert!(!quiet.is_due(false, 65_000.0));
        assert!(quiet.is_due(false, 66_000.0), "and again in a minute");
        assert!(!quiet.is_due(true, 200_000.0));
        assert!(!quiet.is_due(false, 200_100.0), "it begins anew");
        assert!(quiet.is_due(false, 201_100.0));
    }
}
