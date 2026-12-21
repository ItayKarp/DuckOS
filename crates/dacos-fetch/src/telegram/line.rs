//! A connection to one of Telegram's data centres, on the caller's thread.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use grammers_mtproto::MsgId;
use grammers_mtproto::authentication as auth;
use grammers_mtproto::connection::State;
use grammers_mtproto::mtp::{Deserialization, DeserializeError, Encrypted, Mtp, Plain};
use grammers_mtproto::transport::{self, Intermediate, Transport};
use grammers_tl_types::{Deserializable, RemoteCall};

/// The secret both ends of a connection have. The one of the account's own
/// data centre is the account.
pub type AuthKey = [u8; 256];

/// The player's glibc (2.22) does not have this yet; its kernel does.
#[cfg(target_arch = "mips")]
#[unsafe(no_mangle)]
extern "C" fn getrandom(
    to: *mut libc::c_void,
    len: libc::size_t,
    flags: libc::c_uint,
) -> libc::ssize_t {
    // SAFETY: the same arguments as the function of that name has.
    unsafe { libc::syscall(libc::SYS_getrandom, to, len, flags) as libc::ssize_t }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The network, or an answer that makes no sense.
    Net(String),
    /// Telegram does not know the key any more, or not for the moment.
    NoKey,
    /// Telegram's own word, such as FLOOD_WAIT_12.
    Said(String),
    SignedOut,
}

impl Error {
    pub fn net(why: impl ToString) -> Error {
        Error::Net(why.to_string())
    }

    /// The seconds Telegram asks to be left alone for.
    pub fn wait_s(&self) -> Option<u32> {
        let Error::Said(word) = self else {
            return None;
        };
        let asked = ["FLOOD_WAIT_", "FLOOD_PREMIUM_WAIT_", "SLOWMODE_WAIT_"];
        let mut asked = asked.iter().filter_map(|start| word.strip_prefix(start));
        asked.next()?.parse().ok()
    }

    /// The other data centre Telegram sends this to: "PHONE_MIGRATE_4".
    pub fn elsewhere(&self) -> Option<i32> {
        let Error::Said(word) = self else {
            return None;
        };
        word.split_once("_MIGRATE_")?.1.parse().ok()
    }

    pub fn is(&self, start: &str) -> bool {
        matches!(self, Error::Said(word) if word.starts_with(start))
    }
}

/// One connection, once there is a key.
pub trait Line: Send {
    /// Sends a request and does not wait. The number is for `wait`.
    fn send(&mut self, body: Vec<u8>) -> Result<u64, Error>;
    /// The answer to a request.
    fn wait(&mut self, ticket: u64) -> Result<Vec<u8>, Error>;
    /// Takes in what has come, for half a second at most.
    fn listen(&mut self) -> Result<(), Error>;
    /// What Telegram said by itself since the last time.
    fn news(&mut self) -> Vec<Vec<u8>>;
    fn key(&self) -> AuthKey;
}

/// Whatever makes connections: the network, or a test.
pub trait Dial: Send + Sync {
    /// With a key from before, or a new one is agreed on.
    fn open(&self, to: SocketAddr, key: Option<AuthKey>) -> Result<Box<dyn Line>, Error>;
}

/// The real network.
pub struct Network;

/// No byte for so long, and the connection counts as dead: with the Wi-Fi
/// gone nothing else says so.
const SILENCE: Duration = Duration::from_secs(20);
/// An answer takes no longer than this, whatever else comes.
const PATIENCE: Duration = Duration::from_secs(60);

fn flush<T: Transport, M: Mtp>(state: &mut State<T, M>, net: &mut TcpStream) -> Result<(), Error> {
    state.pack_outgoing_buffer();
    loop {
        let (_, out) = state.io_buffers();
        if out.is_empty() {
            return Ok(());
        }
        match net.write(out) {
            Ok(0) => return Err(Error::net("the connection was closed")),
            Ok(n) => drop(state.handle_net_write(n)),
            Err(why) if why.kind() == ErrorKind::Interrupted => {}
            Err(why) => return Err(Error::net(why)),
        }
    }
}

/// Reads once. `false` if nothing came in time.
fn fill<T: Transport, M: Mtp>(state: &mut State<T, M>, net: &mut TcpStream) -> Result<bool, Error> {
    let (into, _) = state.io_buffers();
    match net.read(into) {
        Ok(n) => state.handle_net_read(n).map(|()| true).map_err(Error::net),
        Err(why) => match why.kind() {
            ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted => Ok(false),
            _ => Err(Error::net(why)),
        },
    }
}

/// Asks before there is a key, to come to one.
fn plain<R: RemoteCall>(
    state: &mut State<Intermediate, Plain>,
    net: &mut TcpStream,
    request: &R,
) -> Result<R::Return, Error> {
    let sent = state.buffer_request(&request.to_bytes());
    sent.ok_or_else(|| Error::net("not sent"))?;
    flush(state, net)?;
    let until = Instant::now() + SILENCE;
    loop {
        while let Some(got) = state.unpack_next() {
            for part in got.map_err(Error::net)? {
                if let Deserialization::RpcResult(answer) = part {
                    return R::Return::from_bytes(&answer.body).map_err(Error::net);
                }
            }
        }
        fill(state, net)?;
        if Instant::now() > until {
            return Err(Error::net("no answer"));
        }
    }
}

impl Dial for Network {
    fn open(&self, to: SocketAddr, key: Option<AuthKey>) -> Result<Box<dyn Line>, Error> {
        let mut net =
            TcpStream::connect_timeout(&to, Duration::from_secs(10)).map_err(Error::net)?;
        net.set_nodelay(true)
            .and_then(|()| net.set_read_timeout(Some(Duration::from_millis(500))))
            .and_then(|()| net.set_write_timeout(Some(SILENCE)))
            .map_err(Error::net)?;
        let state = match key {
            Some(key) => State::new(Intermediate::new(), Encrypted::build().finish(key)),
            None => {
                let mut state = State::new(Intermediate::new(), Plain::new());
                let (request, data) = auth::step1().map_err(Error::net)?;
                let answer = plain(&mut state, &mut net, &request)?;
                let (request, data) = auth::step2(data, answer).map_err(Error::net)?;
                let answer = plain(&mut state, &mut net, &request)?;
                let (request, data) = auth::step3(data, answer).map_err(Error::net)?;
                let answer = plain(&mut state, &mut net, &request)?;
                state.into_encrypted(auth::create_key(data, answer).map_err(Error::net)?)
            }
        };
        Ok(Box::new(Wire {
            net,
            state,
            done: HashMap::new(),
            sent: HashMap::new(),
            ids: HashMap::new(),
            next: 0,
            news: Vec::new(),
            heard: Instant::now(),
        }))
    }
}

struct Wire {
    net: TcpStream,
    state: State<Intermediate, Encrypted>,
    done: HashMap<MsgId, Result<Vec<u8>, Error>>,
    /// Requests without an answer yet, to be sent again if Telegram says so.
    sent: HashMap<MsgId, (u64, Vec<u8>)>,
    ids: HashMap<u64, MsgId>,
    next: u64,
    news: Vec<Vec<u8>>,
    /// When the last byte came.
    heard: Instant,
}

fn unread(why: DeserializeError) -> Error {
    match why {
        DeserializeError::Transport(transport::Error::BadStatus { status: 404 }) => Error::NoKey,
        why => Error::net(why),
    }
}

impl Wire {
    fn put(&mut self, ticket: u64, body: Vec<u8>) -> Result<(), Error> {
        let until = Instant::now() + SILENCE;
        // The library may have something to ask first (new salts). Then this
        // waits for the answer to that.
        let id = loop {
            if let Some(id) = self.state.buffer_request(&body) {
                break id;
            }
            if Instant::now() > until {
                return Err(Error::net("could not be sent"));
            }
            flush(&mut self.state, &mut self.net)?;
            self.take_in()?;
        };
        flush(&mut self.state, &mut self.net)?;
        self.sent.insert(id, (ticket, body));
        self.ids.insert(ticket, id);
        Ok(())
    }

    fn take_in(&mut self) -> Result<(), Error> {
        if fill(&mut self.state, &mut self.net)? {
            self.heard = Instant::now();
        }
        let mut again = Vec::new();
        while let Some(got) = self.state.unpack_next() {
            for part in got.map_err(unread)? {
                match part {
                    Deserialization::RpcResult(answer) => {
                        self.sent.remove(&answer.msg_id);
                        self.done.insert(answer.msg_id, Ok(answer.body));
                    }
                    Deserialization::RpcError(answer) => {
                        self.sent.remove(&answer.msg_id);
                        let word = Error::Said(answer.error.error_message);
                        self.done.insert(answer.msg_id, Err(word));
                    }
                    Deserialization::BadMessage(bad) => match self.sent.remove(&bad.msg_id) {
                        Some(request) if bad.retryable() => again.push(request),
                        Some(_) => {
                            let why = Error::net(bad.description());
                            self.done.insert(bad.msg_id, Err(why));
                        }
                        None => {}
                    },
                    Deserialization::Failure(failure) => {
                        self.sent.remove(&failure.msg_id);
                        let why = Error::net(failure.error);
                        self.done.insert(failure.msg_id, Err(why));
                    }
                    // Only the last few are of use to anybody.
                    Deserialization::Update(news) => {
                        if self.news.len() >= 16 {
                            self.news.remove(0);
                        }
                        self.news.push(news);
                    }
                    Deserialization::OwnUpdate { .. } => {}
                }
            }
        }
        for (ticket, body) in again {
            self.put(ticket, body)?;
        }
        // What has come has to be confirmed.
        flush(&mut self.state, &mut self.net)
    }
}

impl Line for Wire {
    fn send(&mut self, body: Vec<u8>) -> Result<u64, Error> {
        if self.sent.is_empty() {
            // Nothing had to be heard until now.
            self.heard = Instant::now();
        }
        self.next += 1;
        self.put(self.next, body)?;
        Ok(self.next)
    }

    fn wait(&mut self, ticket: u64) -> Result<Vec<u8>, Error> {
        let until = Instant::now() + PATIENCE;
        loop {
            // Looked up each time: sent again, it has another name.
            let id = self.ids.get(&ticket);
            if let Some(answer) = id.and_then(|id| self.done.remove(id)) {
                self.ids.remove(&ticket);
                return answer;
            }
            if Instant::now() > until || self.heard.elapsed() > SILENCE {
                return Err(Error::net("no answer"));
            }
            self.take_in()?;
        }
    }

    fn listen(&mut self) -> Result<(), Error> {
        self.take_in()
    }

    fn news(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.news)
    }

    fn key(&self) -> AuthKey {
        self.state.mtp.auth_key()
    }
}
