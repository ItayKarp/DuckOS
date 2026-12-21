//! What the kernel says when a device changes: a cable going in or out,
//! the battery beginning to charge.
//!
//! The kernel sends each such message to whoever listens on a socket of the
//! kind `NETLINK_KOBJECT_UEVENT` (the player's own program does too). So
//! nothing has to be looked at again and again: the thread here sleeps until
//! one comes, and then rings a bell that the main loop looks at.

// Off the player only the tests use this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

/// Whether a message is about devices of this kind.
///
/// It is a line of text ("change@/devices/…") and then `NAME=value` pairs,
/// with a zero byte after each.
fn is_about(message: &[u8], subsystem: &str) -> bool {
    message
        .split(|byte| *byte == 0)
        .filter_map(|part| part.strip_prefix(b"SUBSYSTEM="))
        .any(|named| named == subsystem.as_bytes())
}

/// Rings the bell at each message about devices of this kind, for as long as
/// the program runs.
#[cfg(target_os = "linux")]
pub fn ring_for(
    subsystem: &'static str,
    bell: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::sync::atomic::Ordering;

    /// Messages from the kernel itself. Others are those of a program that
    /// passes them on.
    const FROM_THE_KERNEL: u32 = 1;

    // SAFETY: plain calls with constants; the descriptor is checked and then
    // owned.
    let socket = unsafe {
        let fd = libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
            libc::NETLINK_KOBJECT_UEVENT,
        );
        if fd < 0 {
            return Err(Error::last_os_error());
        }
        OwnedFd::from_raw_fd(fd)
    };
    let length = size_of::<libc::sockaddr_nl>() as libc::socklen_t;
    // SAFETY: an address of nothing but numbers, for which zeros are valid.
    let mut address: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    address.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    address.nl_groups = FROM_THE_KERNEL;
    // SAFETY: a valid descriptor, and an address with its own length.
    if unsafe { libc::bind(socket.as_raw_fd(), (&raw const address).cast(), length) } < 0 {
        return Err(Error::last_os_error());
    }
    std::thread::Builder::new()
        .name("uevent".into())
        .stack_size(128 * 1024)
        .spawn(move || {
            let mut message = [0u8; 4096];
            loop {
                // SAFETY: as above.
                let mut sender: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
                let mut length = length;
                // SAFETY: a valid descriptor, and buffers with their lengths.
                let got = unsafe {
                    libc::recvfrom(
                        socket.as_raw_fd(),
                        message.as_mut_ptr().cast(),
                        message.len(),
                        0,
                        (&raw mut sender).cast(),
                        &raw mut length,
                    )
                };
                if let Ok(got) = usize::try_from(got) {
                    // The kernel's own number is 0.
                    if sender.nl_pid == 0 && is_about(&message[..got], subsystem) {
                        bell.store(true, Ordering::SeqCst);
                    }
                    continue;
                }
                let error = Error::last_os_error();
                if error.raw_os_error() == Some(libc::ENOBUFS) {
                    // More came than there was room for, and some are lost.
                    bell.store(true, Ordering::SeqCst);
                } else if error.kind() != ErrorKind::Interrupted {
                    println!("  the kernel's messages are not heard any more: {error}");
                    return;
                }
            }
        })
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_about_what_it_names() {
        let cable = b"change@/devices/platform/usb/power_supply/usb\0ACTION=change\0\
            DEVPATH=/devices/platform/usb/power_supply/usb\0SUBSYSTEM=power_supply\0\
            POWER_SUPPLY_NAME=usb\0POWER_SUPPLY_ONLINE=1\0SEQNUM=1234\0";
        assert!(is_about(cable, "power_supply"));
        assert!(!is_about(cable, "power"));
        // Its path is not what it is about.
        let other = b"add@/devices/x/power_supply\0ACTION=add\0SUBSYSTEM=block\0";
        assert!(!is_about(other, "power_supply"));
        assert!(!is_about(b"", "power_supply"));
        // Cut off in the middle.
        assert!(!is_about(b"change@/x\0SUBSYSTEM=power_su", "power_supply"));
    }
}
