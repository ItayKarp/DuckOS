//! Writing to the card so that music that plays is not kept waiting and
//! nothing is lost when the power goes.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

/// How many bytes are free where `folder` is.
pub fn free_on(folder: &Path) -> io::Result<u64> {
    Ok(space_on(folder)?.0)
}

/// How many bytes are free where `folder` is, and how many there are in all.
pub fn space_on(folder: &Path) -> io::Result<(u64, u64)> {
    use std::os::unix::ffi::OsStrExt;
    let path = std::ffi::CString::new(folder.as_os_str().as_bytes())?;
    // SAFETY: zeroes are a valid `statvfs`, which is plain numbers, and the
    // call fills it; `path` ends with a nought.
    let (done, says) = unsafe {
        let mut says: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &mut says), says)
    };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    #[allow(clippy::unnecessary_cast)] // Their sizes differ between systems.
    let bytes = |blocks: u64| blocks * says.f_frsize as u64;
    #[allow(clippy::unnecessary_cast)]
    Ok((bytes(says.f_bavail as u64), bytes(says.f_blocks as u64)))
}

/// Has the system forget what it remembers of a file: there is little memory,
/// and the interface needs it more.
pub fn forget(file: &File) {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor is open; the call is advice and changes
        // nothing in the file.
        unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
    }
    #[cfg(not(target_os = "linux"))]
    let _ = file;
}

/// A moment at which the power may go. The tests have it go at each of them.
#[cfg(not(test))]
pub fn moment() {}

#[cfg(test)]
pub use test::moment;

/// Writes `bytes` to `path` and has them on the card when it returns.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    moment();
    file.write_all(bytes)?;
    moment();
    file.sync_all()
}

/// Gives a file its name, where there is nothing yet.
pub fn name(from: &Path, to: &Path) -> io::Result<()> {
    moment();
    std::fs::rename(from, to)?;
    moment();
    settle(to);
    Ok(())
}

/// Replaces the file at `path`: the old one or the new one is there, whole.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".tmp");
    write(beside.as_ref(), bytes)?;
    name(beside.as_ref(), path)
}

/// Has a file's new name on the card. Not every kind of card can be asked,
/// and then it is there a little later.
fn settle(path: &Path) {
    if let Some(folder) = path.parent()
        && let Ok(folder) = File::open(folder)
    {
        let _ = folder.sync_all();
    }
}

/// The two files are the same to the byte.
pub fn same(a: &Path, b: &Path) -> io::Result<bool> {
    let (a, b) = (File::open(a)?, File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let mut files = [&a, &b];
    let mut pieces = [vec![0; 64 * 1024], vec![0; 64 * 1024]];
    let mut left = a.metadata()?.len();
    let mut same = true;
    while left > 0 && same {
        let most = left.min(64 * 1024) as usize;
        for (reader, piece) in files.iter_mut().zip(&mut pieces) {
            reader.read_exact(&mut piece[..most])?;
        }
        same = pieces[0][..most] == pieces[1][..most];
        left -= most as u64;
    }
    forget(&a);
    forget(&b);
    Ok(same)
}

#[cfg(test)]
pub mod test {
    use std::cell::Cell;

    thread_local!(static LEFT: Cell<Option<u32>> = const { Cell::new(None) });

    /// Runs `work` until the `nth` moment, from 0 on, and ends it there as a
    /// power cut would: nothing after it is done. `None` if it was cut off.
    /// What had not been brought onto the card yet is still there, which
    /// with a real one it might not be.
    pub fn cut_at<T>(nth: u32, work: impl FnOnce() -> T) -> Option<T> {
        LEFT.set(Some(nth));
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
        LEFT.set(None);
        match done {
            Ok(done) => Some(done),
            Err(why) if why.is::<Cut>() => None,
            Err(why) => std::panic::resume_unwind(why),
        }
    }

    struct Cut;

    pub fn moment() {
        match LEFT.get() {
            Some(0) => std::panic::resume_unwind(Box::new(Cut)),
            left => LEFT.set(left.map(|n| n - 1)),
        }
    }
}
