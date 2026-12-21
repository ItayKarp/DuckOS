//! A connection to a D-Bus message bus over a Unix socket: the handshake,
//! sending calls, and reading what comes back with a time limit.
//!
//! File descriptors can come back with an answer (BlueALSA hands over the
//! pipe that sound is written into that way). They travel beside the bytes,
//! as the socket's ancillary data, so reading is done with `recvmsg`.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::wire::{ERROR, Error, Framer, Message, Result};

/// How long the handshake and any write may take.
const HANDSHAKE: Duration = Duration::from_secs(5);
/// Answers kept for later while waiting for another one.
const HELD: usize = 64;

pub struct Bus {
    stream: UnixStream,
    framer: Framer,
    serial: u32,
    /// Messages read while waiting for the answer to something else.
    held: VecDeque<Message>,
    /// The name the bus gave this connection.
    name: String,
    /// Whether the bus agreed to carry file descriptors.
    passes_fds: bool,
    /// Descriptors received and not yet matched to their message.
    fds: VecDeque<OwnedFd>,
}

/// For waiting on it beside something else. Messages read already are not
/// seen that way: take them all with [`Bus::next`] first.
impl AsRawFd for Bus {
    fn as_raw_fd(&self) -> RawFd {
        self.stream.as_raw_fd()
    }
}

/// Reads one line of the handshake.
fn line(stream: &mut UnixStream) -> Result<Vec<u8>> {
    let mut line = Vec::new();
    let mut byte = [0u8];
    while !line.ends_with(b"\r\n") {
        if stream.read(&mut byte)? == 0 || line.len() > 256 {
            return Err(Error::Protocol(
                "the bus closed during the handshake".into(),
            ));
        }
        line.push(byte[0]);
    }
    Ok(line)
}

/// Reads bytes, and with them any file descriptors the other side sent.
fn receive(
    stream: &UnixStream,
    chunk: &mut [u8],
    fds: &mut VecDeque<OwnedFd>,
) -> std::io::Result<usize> {
    // Room for a handful of descriptors; BlueALSA sends two.
    let mut control = [0u64; 16];
    let mut part = libc::iovec {
        iov_base: chunk.as_mut_ptr().cast(),
        iov_len: chunk.len(),
    };
    // SAFETY: a zeroed msghdr is a valid empty one; it is then pointed at
    // buffers that outlive the call, with their true lengths.
    let got = unsafe {
        let mut header: libc::msghdr = std::mem::zeroed();
        header.msg_iov = &mut part;
        header.msg_iovlen = 1;
        header.msg_control = control.as_mut_ptr().cast();
        header.msg_controllen = std::mem::size_of_val(&control) as _;
        let got = libc::recvmsg(stream.as_raw_fd(), &mut header, 0);
        if got < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // The kernel wrote these headers; the macros walk them.
        let mut at = libc::CMSG_FIRSTHDR(&header);
        while !at.is_null() {
            if (*at).cmsg_level == libc::SOL_SOCKET && (*at).cmsg_type == libc::SCM_RIGHTS {
                let data = libc::CMSG_DATA(at);
                let bytes = (*at).cmsg_len as usize - (data as usize - at as usize);
                for n in 0..bytes / std::mem::size_of::<RawFd>() {
                    let fd = std::ptr::read_unaligned(data.cast::<RawFd>().add(n));
                    libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                    // Ours from here on: the kernel made it for this process.
                    fds.push_back(OwnedFd::from_raw_fd(fd));
                }
            }
            at = libc::CMSG_NXTHDR(&header, at);
        }
        got
    };
    Ok(got as usize)
}

/// Writes `bytes` with file descriptors beside them. DACOS never sends any;
/// this is for a daemon that does, which in this repository is the tests'.
pub fn send_with_fds(stream: &UnixStream, bytes: &[u8], fds: &[RawFd]) -> std::io::Result<()> {
    let payload = std::mem::size_of_val(fds);
    // SAFETY: the control buffer is sized by CMSG_SPACE for the payload and
    // aligned for a header; everything pointed at outlives the call.
    let sent = unsafe {
        let space = libc::CMSG_SPACE(payload as u32) as usize;
        let mut control = vec![0u64; space.div_ceil(8)];
        let mut part = libc::iovec {
            iov_base: bytes.as_ptr() as *mut _,
            iov_len: bytes.len(),
        };
        let mut header: libc::msghdr = std::mem::zeroed();
        header.msg_iov = &mut part;
        header.msg_iovlen = 1;
        header.msg_control = control.as_mut_ptr().cast();
        header.msg_controllen = space as _;
        let at = libc::CMSG_FIRSTHDR(&header);
        (*at).cmsg_level = libc::SOL_SOCKET;
        (*at).cmsg_type = libc::SCM_RIGHTS;
        (*at).cmsg_len = libc::CMSG_LEN(payload as u32) as _;
        std::ptr::copy_nonoverlapping(fds.as_ptr().cast::<u8>(), libc::CMSG_DATA(at), payload);
        libc::sendmsg(stream.as_raw_fd(), &header, 0)
    };
    if sent < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut stream = stream;
    stream.write_all(&bytes[sent as usize..])
}

impl Bus {
    pub fn connect(socket: &Path) -> Result<Bus> {
        Bus::over(UnixStream::connect(socket)?)
    }

    /// Authenticates as the user the process runs as (the bus checks that
    /// against the socket's own credentials) and says hello.
    pub fn over(mut stream: UnixStream) -> Result<Bus> {
        stream.set_write_timeout(Some(HANDSHAKE))?;
        stream.set_read_timeout(Some(HANDSHAKE))?;
        // SAFETY: getuid has no failure and touches no memory.
        let uid = unsafe { libc::getuid() }.to_string();
        let hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        stream.write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())?;
        let answer = line(&mut stream)?;
        if !answer.starts_with(b"OK ") {
            let said = String::from_utf8_lossy(&answer).trim().to_owned();
            return Err(Error::Protocol(format!(
                "the bus refused the connection: {said}"
            )));
        }
        // Ask to be sent file descriptors. A bus that will not says ERROR,
        // and everything but sound works without.
        stream.write_all(b"NEGOTIATE_UNIX_FD\r\n")?;
        let passes_fds = line(&mut stream)?.starts_with(b"AGREE_UNIX_FD");
        stream.write_all(b"BEGIN\r\n")?;
        let mut bus = Bus {
            stream,
            framer: Framer::default(),
            serial: 0,
            held: VecDeque::new(),
            name: String::new(),
            passes_fds,
            fds: VecDeque::new(),
        };
        let hello = Message::call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
        );
        let reply = bus.call(hello, HANDSHAKE)?;
        bus.name = reply.text().to_owned();
        Ok(bus)
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether answers can bring file descriptors with them.
    pub fn passes_fds(&self) -> bool {
        self.passes_fds
    }

    /// Sends a message and returns the serial its answer will carry.
    pub fn send(&mut self, mut message: Message) -> Result<u32> {
        self.serial += 1;
        message.serial = self.serial;
        self.stream.write_all(&message.encode())?;
        Ok(self.serial)
    }

    /// Sends a call and waits for its answer. An error answer is
    /// [`Error::Remote`]. Other messages that arrive meanwhile are kept for
    /// [`next`](Self::next).
    pub fn call(&mut self, message: Message, wait: Duration) -> Result<Message> {
        // Descriptors nobody asked for are closed here, by being dropped.
        self.call_for_fds(message, wait).map(|(reply, _)| reply)
    }

    /// [`call`](Self::call), for an answer that brings file descriptors:
    /// they come back with it, in the order the answer numbers them.
    pub fn call_for_fds(
        &mut self,
        message: Message,
        wait: Duration,
    ) -> Result<(Message, Vec<OwnedFd>)> {
        let serial = self.send(message)?;
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some((reply, fds)) = self.read(left)? else {
                return Err(Error::Timeout);
            };
            if reply.reply_to != Some(serial) {
                if self.held.len() == HELD {
                    self.held.pop_front();
                }
                self.held.push_back(reply);
                continue;
            }
            if reply.kind == ERROR {
                return Err(Error::Remote {
                    name: reply.error.clone().unwrap_or_default(),
                    message: reply.text().to_owned(),
                });
            }
            return Ok((reply, fds));
        }
    }

    /// The next message not yet handed out, waiting up to `wait` for one.
    pub fn next(&mut self, wait: Duration) -> Result<Option<Message>> {
        match self.held.pop_front() {
            Some(message) => Ok(Some(message)),
            None => Ok(self.read(wait)?.map(|(message, _)| message)),
        }
    }

    fn read(&mut self, wait: Duration) -> Result<Option<(Message, Vec<OwnedFd>)>> {
        let deadline = Instant::now() + wait;
        let mut chunk = [0u8; 4096];
        loop {
            if let Some(message) = self.framer.pop()? {
                // Its descriptors arrived with its bytes, so are here by now.
                let wanted = message.fds as usize;
                if wanted > self.fds.len() {
                    return Err(Error::Protocol(format!(
                        "a message that says it brings {wanted} file descriptors, with {}",
                        self.fds.len()
                    )));
                }
                let fds = self.fds.drain(..wanted).collect();
                return Ok(Some((message, fds)));
            }
            // A timeout of zero means "for ever" to the socket.
            let left = deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1));
            self.stream.set_read_timeout(Some(left))?;
            match receive(&self.stream, &mut chunk, &mut self.fds) {
                Ok(0) => return Err(Error::Protocol("the bus closed the connection".into())),
                Ok(n) => self.framer.push(&chunk[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if Instant::now() >= deadline {
                        return Ok(None);
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
}
