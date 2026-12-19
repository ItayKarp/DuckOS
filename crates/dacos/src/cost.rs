//! What a stretch of work cost this thread, beside the time on the clock.
//!
//! A frame can be late because it was much work, because other threads had
//! the processor, or because part of the program had been dropped from
//! memory and was read from the card again. The clock alone cannot tell.

/// Counted from the start of the thread.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Cost {
    /// Time the processor spent on this thread.
    pub cpu_ms: f64,
    /// Times it waited for a page of memory to be read from storage.
    pub reads: u64,
}

impl Cost {
    /// What it was since `before`.
    pub fn since(self, before: Cost) -> Cost {
        Cost {
            cpu_ms: self.cpu_ms - before.cpu_ms,
            reads: self.reads - before.reads,
        }
    }
}

/// This thread's cost so far. All zero where the system is not asked.
#[cfg(target_os = "linux")]
pub fn so_far() -> Cost {
    // SAFETY: both calls only fill in the plain structs they are given.
    unsafe {
        let mut time: libc::timespec = std::mem::zeroed();
        let mut usage: libc::rusage = std::mem::zeroed();
        if libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) != 0
            || libc::getrusage(libc::RUSAGE_THREAD, &mut usage) != 0
        {
            return Cost::default();
        }
        Cost {
            cpu_ms: time.tv_sec as f64 * 1e3 + time.tv_nsec as f64 / 1e6,
            reads: usage.ru_majflt as u64,
        }
    }
}

#[cfg(not(target_os = "linux"))]
pub fn so_far() -> Cost {
    Cost::default()
}
