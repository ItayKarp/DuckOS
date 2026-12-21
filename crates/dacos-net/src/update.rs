//! Newer versions of DACOS: looked for, fetched and checked.
//!
//! A release has three files (docs/update-plan.md §3): a short text that
//! says what the new version is, the signature of that text, and the
//! program. The text holds the program's SHA-256, so the one signature
//! covers both, and it does not matter who the files come from.
//!
//! The program is fetched beside the one in use, which is never touched
//! here. Changing over is `os/card/start.sh`'s, once DACOS has left it a
//! word that the listener wants that.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ring::digest;
use ring::signature::{ED25519, UnparsedPublicKey};
use ureq::config::Config;
use ureq::http::{StatusCode, Uri, header};
use ureq::unversioned::resolver::{ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

use crate::time;

/// Where GitHub has the newest release's files.
pub const ADDRESS: &str = "https://github.com/ItayKarp/DuckOS/releases/latest/download/";
/// The public halves of the owner's keys: the one in use, and the spare.
/// **There are none yet**, and without one every version is refused.
pub const KEYS: &[[u8; 32]] = &[];

const ABOUT: &str = "dacos-update.txt";
const SIGNATURE: &str = "dacos-update.sig";
const PROGRAM: &str = "dacos-tempotec-v1";

/// The text is a page at most, and a program of this size would be a mistake.
const ABOUT_MAX: u64 = 64 * 1024;
const PROGRAM_MAX: u64 = 64 * 1024 * 1024;
/// What has to stay free on the card beside the new version.
const SPARE: u64 = 32 * 1024 * 1024;

/// What is fetched is brought onto the card this often.
const SYNC_EVERY: u64 = 1024 * 1024;

/// So long without a byte is no answer.
const SILENCE: Duration = Duration::from_secs(20);

/// `0.4.0`. What stands after a `+` says which build after that release it
/// is, and does not count: a release is newer than another, not a build.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u32; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let number = text.split(['+', ' ']).next()?;
        let mut parts = number.split('.').map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse().ok()).flatten()
        });
        let version = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Version(version))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [milestone, feature, fix] = self.0;
        write!(f, "{milestone}.{feature}.{fix}")
    }
}

/// What a signed text says of a version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub size: u64,
    pub sha256: [u8; 32],
    /// What is new, a line each.
    pub notes: Vec<String>,
}

/// A release, and what it was read from: to be kept, and checked again.
pub struct Signed {
    pub text: Vec<u8>,
    pub signature: Vec<u8>,
    pub release: Release,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// Nobody answered, or not to the end.
    NoAnswer(String),
    /// There is no release, or not one that can be seen.
    NotThere,
    /// Not signed with one of [`KEYS`], or not a text of this kind.
    NotGenuine,
    /// What came, or what the card gave back, is not what was signed.
    Damaged,
    /// So many more bytes are needed on the card.
    NoRoom(u64),
    Card(String),
    Stopped,
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Trouble::NoAnswer(why) => write!(f, "no answer: {why}"),
            Trouble::NotThere => write!(f, "there is no release to be seen"),
            Trouble::NotGenuine => write!(f, "it is not signed by the owner"),
            Trouble::Damaged => write!(f, "it is damaged"),
            Trouble::NoRoom(bytes) => write!(f, "{bytes} bytes too few on the card"),
            Trouble::Card(why) => write!(f, "the card: {why}"),
            Trouble::Stopped => write!(f, "stopped"),
        }
    }
}

fn card(why: io::Error) -> Trouble {
    Trouble::Card(why.to_string())
}

fn network(why: ureq::Error) -> Trouble {
    match why {
        ureq::Error::StatusCode(404) => Trouble::NotThere,
        why => Trouble::NoAnswer(why.to_string()),
    }
}

/// Reads a text whose signature is right, and no other.
pub fn genuine(text: &[u8], signature: &[u8], keys: &[[u8; 32]]) -> Result<Release, Trouble> {
    let signed = |key: &[u8; 32]| {
        let key = UnparsedPublicKey::new(&ED25519, key);
        key.verify(text, signature).is_ok()
    };
    if !keys.iter().any(signed) {
        return Err(Trouble::NotGenuine);
    }
    read_about(text).ok_or(Trouble::NotGenuine)
}

fn read_about(text: &[u8]) -> Option<Release> {
    let text = std::str::from_utf8(text).ok()?;
    let mut lines = text.lines();
    if lines.next()? != "dacos-update 1" {
        return None;
    }
    let (mut version, mut size, mut sha256) = (None, None, None);
    for line in lines.by_ref() {
        // Lines that a later DACOS knows are passed over.
        match line.split_once(' ') {
            Some(("version", v)) => version = Version::parse(v),
            Some(("size", n)) => size = n.parse().ok(),
            Some(("sha256", hex)) => sha256 = from_hex(hex),
            _ if line == "notes" => break,
            _ => {}
        }
    }
    Some(Release {
        version: version?,
        size: size.filter(|size| (1..=PROGRAM_MAX).contains(size))?,
        sha256: sha256?,
        notes: lines.map(str::to_string).collect(),
    })
}

fn from_hex(text: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    for (byte, at) in bytes.iter_mut().zip((0..64).step_by(2)) {
        *byte = u8::from_str_radix(&text[at..at + 2], 16).ok()?;
    }
    Some(bytes)
}

/// Asks the network's name server itself, for the reason given in
/// [`time`](crate::time).
#[derive(Debug)]
struct Names(PathBuf);

impl Resolver for Names {
    fn resolve(
        &self,
        uri: &Uri,
        _: &Config,
        _: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let host = uri.host().ok_or(ureq::Error::HostNotFound)?;
        let secure = uri.scheme_str() == Some("https");
        let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
        let mut found = self.empty();
        if let Ok(address) = host.parse::<IpAddr>() {
            found.push(SocketAddr::new(address, port));
            return Ok(found);
        }
        let servers = std::fs::read_to_string(&self.0)?;
        for server in time::name_servers(&servers) {
            if let Ok(at) = time::look_up(host, SocketAddr::new(server, 53)) {
                found.push(SocketAddr::new(at.into(), port));
                return Ok(found);
            }
        }
        Err(ureq::Error::HostNotFound)
    }
}

/// Where releases are, and whose they must be.
pub struct Source {
    address: String,
    keys: Vec<[u8; 32]>,
    agent: ureq::Agent,
}

impl Source {
    /// `address` ends with a `/`. One that begins with `https` is never
    /// left for one that does not.
    pub fn new(address: &str, keys: &[[u8; 32]], resolv_conf: &Path) -> Source {
        let config = ureq::Agent::config_builder()
            .https_only(address.starts_with("https://"))
            // It says what asks, and neither which version nor whose.
            .user_agent("DACOS")
            .timeout_connect(Some(SILENCE))
            .timeout_recv_response(Some(SILENCE))
            .timeout_per_read(Some(SILENCE))
            .build();
        let names = Names(resolv_conf.to_path_buf());
        Source {
            address: address.to_string(),
            keys: keys.to_vec(),
            agent: ureq::Agent::with_parts(config, DefaultConnector::new(), names),
        }
    }

    fn small(&self, name: &str) -> Result<Vec<u8>, Trouble> {
        let address = format!("{}{name}", self.address);
        let mut answer = self.agent.get(address).call().map_err(network)?;
        let body = answer.body_mut().with_config().limit(ABOUT_MAX);
        body.read_to_vec().map_err(network)
    }

    /// Fetches a file from anywhere and throws it away: how many bytes it
    /// had. For trying the connection on the player.
    pub fn try_out(&self, address: &str) -> Result<u64, Trouble> {
        let mut answer = self.agent.get(address).call().map_err(network)?;
        let mut body = answer.body_mut().as_reader();
        io::copy(&mut body, &mut io::sink()).map_err(|why| Trouble::NoAnswer(why.to_string()))
    }

    /// The newest release, whether or not it is newer than this version.
    pub fn newest(&self) -> Result<Signed, Trouble> {
        let text = self.small(ABOUT)?;
        let signature = self.small(SIGNATURE)?;
        let release = genuine(&text, &signature, &self.keys)?;
        Ok(Signed {
            text,
            signature,
            release,
        })
    }

    /// The newest release, if it is newer than `running`.
    pub fn look(&self, running: Version) -> Result<Option<Release>, Trouble> {
        let release = self.newest()?.release;
        Ok((release.version > running).then_some(release))
    }

    /// Fetches a version into `folder`, whole and checked, as `dacos-new`.
    /// What an earlier try had fetched of it is not fetched again.
    ///
    /// `so_far` is called with the bytes there are; `stop` ends it.
    pub fn fetch(
        &self,
        release: &Release,
        folder: &Path,
        so_far: &mut dyn FnMut(u64),
        stop: &AtomicBool,
    ) -> Result<(), Trouble> {
        let part = folder.join("dacos-new.part");
        let there = |part: &Path| std::fs::metadata(part).map_or(0, |m| m.len());
        if there(&part) > release.size {
            std::fs::remove_file(&part).map_err(card)?;
        }
        let began_with = there(&part);
        let wanted = release.size - began_with + SPARE;
        let free = free_on(folder).map_err(card)?;
        if free < wanted {
            return Err(Trouble::NoRoom(wanted - free));
        }
        self.fetch_rest(release, &part, so_far, stop)?;
        if sha256(&part).map_err(card)? != release.sha256 {
            // What was there before may have been of another version.
            std::fs::remove_file(&part).map_err(card)?;
            if began_with == 0 {
                return Err(Trouble::Damaged);
            }
            self.fetch_rest(release, &part, so_far, stop)?;
            if sha256(&part).map_err(card)? != release.sha256 {
                let _ = std::fs::remove_file(&part);
                return Err(Trouble::Damaged);
            }
        }
        std::fs::rename(&part, folder.join("dacos-new")).map_err(card)
    }

    fn fetch_rest(
        &self,
        release: &Release,
        part: &Path,
        so_far: &mut dyn FnMut(u64),
        stop: &AtomicBool,
    ) -> Result<(), Trouble> {
        let file = OpenOptions::new().create(true).append(true).open(part);
        let mut file = file.map_err(card)?;
        let mut have = file.metadata().map_err(card)?.len();
        so_far(have);
        if have < release.size {
            let mut ask = self.agent.get(format!("{}{PROGRAM}", self.address));
            if have > 0 {
                ask = ask.header(header::RANGE, format!("bytes={have}-"));
            }
            let mut answer = ask.call().map_err(network)?;
            if have > 0 && !goes_on_at(&answer, have) {
                // It sends the whole of it again.
                file.set_len(0).map_err(card)?;
                have = 0;
            }
            let mut body = answer.body_mut().as_reader();
            let mut piece = vec![0; 32 * 1024];
            while have < release.size {
                if stop.load(Ordering::Relaxed) {
                    return Err(Trouble::Stopped);
                }
                let left = usize::try_from(release.size - have).unwrap_or(usize::MAX);
                let most = left.min(piece.len());
                let got = body.read(&mut piece[..most]);
                let got = got.map_err(|why| Trouble::NoAnswer(why.to_string()))?;
                if got == 0 {
                    return Err(Trouble::NoAnswer("it ended too soon".to_string()));
                }
                file.write_all(&piece[..got]).map_err(card)?;
                // Little by little: all of it at the end would keep the card
                // from the music for long.
                if have / SYNC_EVERY != (have + got as u64) / SYNC_EVERY {
                    file.sync_data().map_err(card)?;
                }
                have += got as u64;
                so_far(have);
            }
        }
        file.sync_all().map_err(card)?;
        forget(&file);
        Ok(())
    }
}

/// Whether an answer is the rest of a file from `at` on, as was asked for.
fn goes_on_at(answer: &ureq::http::Response<ureq::Body>, at: u64) -> bool {
    let range = answer.headers().get(header::CONTENT_RANGE);
    let from = range.and_then(|range| range.to_str().ok()?.strip_prefix("bytes "));
    answer.status() == StatusCode::PARTIAL_CONTENT
        && from.is_some_and(|from| from.starts_with(&format!("{at}-")))
}

/// Has the system forget what it remembers of a file, so that reading it
/// again reads the card.
fn forget(file: &File) {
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

/// A version is on the card already, whole.
pub fn is_there(folder: &Path, release: &Release) -> bool {
    let new = folder.join("dacos-new");
    std::fs::metadata(&new).is_ok_and(|m| m.len() == release.size)
        && sha256(&new).is_ok_and(|sum| sum == release.sha256)
}

fn sha256(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut sum = digest::Context::new(&digest::SHA256);
    let mut piece = vec![0; 32 * 1024];
    loop {
        match file.read(&mut piece)? {
            0 => break,
            got => sum.update(&piece[..got]),
        }
    }
    Ok(sum.finish().as_ref().try_into().expect("it has 32 bytes"))
}

fn free_on(folder: &Path) -> io::Result<u64> {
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
    Ok(says.f_bavail as u64 * says.f_frsize as u64)
}

/// Why a version is not in use any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Failed,
    Asked,
}

/// What is kept on the card that cannot be made again, or not easily.
const KEPT: &[&str] = &[
    "events.log",
    "library.tsv",
    "today.tsv",
    "last",
    "play-mode",
    "brightness",
    "screen-off-after",
    "song-stays",
    "song-light",
    "time-zone",
    "set-up",
    "updates",
    "added.tsv",
    "downloads",
];

/// Writes a word for `start.sh`: there whole or not at all.
pub(crate) fn leave_word(folder: &Path, name: &str, word: &str) -> io::Result<()> {
    let beside = folder.join(format!("{name}.tmp"));
    let mut file = File::create(&beside)?;
    file.write_all(word.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(beside, folder.join(name))
}

/// The listener wants the version that was fetched. DACOS is then to end
/// with the code that `start.sh` knows for that (`power.rs` in `dacos`).
pub fn ask_for(folder: &Path, version: Version) -> io::Result<()> {
    let before = folder.join("before");
    std::fs::create_dir_all(&before)?;
    for name in KEPT {
        match std::fs::copy(folder.join(name), before.join(name)) {
            Err(why) if why.kind() != io::ErrorKind::NotFound => return Err(why),
            _ => {}
        }
    }
    leave_word(folder, "install", &format!("{version}\n"))
}

/// The listener wants the version before this one.
pub fn ask_to_go_back(folder: &Path, running: Version) -> io::Result<()> {
    leave_word(folder, "go-back", &format!("{running}\n"))
}

/// The version in use works: it keeps its place.
pub fn works(folder: &Path) -> io::Result<()> {
    match std::fs::remove_file(folder.join("trial")) {
        Err(why) if why.kind() != io::ErrorKind::NotFound => Err(why),
        _ => Ok(()),
    }
}

/// A version that was taken back, and why.
pub fn taken_back(folder: &Path) -> Option<(Version, Why)> {
    let text = std::fs::read_to_string(folder.join("went-back")).ok()?;
    let (version, why) = text.trim().split_once(' ')?;
    let why = if why == "asked" {
        Why::Asked
    } else {
        Why::Failed
    };
    Some((Version::parse(version)?, why))
}
