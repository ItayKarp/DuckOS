//! `wpa_supplicant`'s control interface: a datagram socket that takes a line
//! of text and answers with another, and tells those who ask to be told when
//! something happens.

use std::io::{self, ErrorKind};
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use dacos_ui_model::wifi::Lock;

/// The longest answer it gives.
const ANSWER: usize = 4096;
const WAIT: Duration = Duration::from_secs(3);
const SHORT_WAIT: Duration = Duration::from_millis(150);

/// One connection: either for asking, or for being told.
pub struct Control {
    socket: UnixDatagram,
    own: PathBuf,
}

impl Control {
    /// Connects to the socket at `path`. `folder` is where this end's own
    /// socket can be, which it needs for the answers.
    pub fn connect(path: &Path, folder: &Path) -> io::Result<Control> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let own = folder.join(format!("dacos-wpa-{}-{count}", std::process::id()));
        let _ = std::fs::remove_file(&own);
        let socket = UnixDatagram::bind(&own)?;
        // From here on it is taken away again however this ends.
        let control = Control { socket, own };
        control.socket.connect(path)?;
        control.socket.set_read_timeout(Some(WAIT))?;
        control.socket.set_write_timeout(Some(WAIT))?;
        Ok(control)
    }

    /// Whether anybody is at the other end. One that is on its way out may
    /// take the question and not answer it any more: it is there as long as
    /// its socket is, so this waits only shortly and says yes.
    pub fn answers(path: &Path, folder: &Path) -> bool {
        let asked = Control::connect(path, folder).and_then(|control| {
            control.socket.set_read_timeout(Some(SHORT_WAIT))?;
            control.ask("PING")
        });
        match asked {
            Ok(_) => true,
            Err(why) => matches!(why.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut),
        }
    }

    /// Asks for something and gives the answer.
    pub fn ask(&self, command: &str) -> io::Result<String> {
        self.socket.send(command.as_bytes())?;
        let mut answer = [0; ANSWER];
        loop {
            let length = self.socket.recv(&mut answer)?;
            // Something that happened, not an answer.
            if answer[0] != b'<' {
                return Ok(String::from_utf8_lossy(&answer[..length]).into_owned());
            }
        }
    }

    /// Asks for something that is either done or not. The error does not say
    /// what was asked: it could be a password.
    pub fn order(&self, command: &str) -> io::Result<()> {
        match self.ask(command)?.trim() {
            "OK" => Ok(()),
            _ => Err(io::Error::other("wpa_supplicant refused")),
        }
    }

    /// Asks to be told from now on: this connection is then for
    /// [`told`](Self::told) alone.
    pub fn listen(self) -> io::Result<Control> {
        self.order("ATTACH")?;
        self.socket.set_nonblocking(true)?;
        Ok(self)
    }

    /// What has happened since the last time, oldest first.
    pub fn told(&self) -> Vec<Event> {
        let mut events = Vec::new();
        let mut text = [0; ANSWER];
        while let Ok(length) = self.socket.recv(&mut text) {
            events.extend(Event::parse(&String::from_utf8_lossy(&text[..length])));
        }
        events
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.own);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A search has ended.
    Searched,
    /// Joining a network (by its number) did not work, and whether it was
    /// the password.
    Refused { network: u32, password: bool },
}

impl Event {
    fn parse(line: &str) -> Option<Event> {
        let line = line.split_once('>')?.1;
        if line.starts_with("CTRL-EVENT-SCAN-RESULTS") || line.starts_with("CTRL-EVENT-SCAN-FAILED")
        {
            return Some(Event::Searched);
        }
        let refused = line.strip_prefix("CTRL-EVENT-SSID-TEMP-DISABLED ")?;
        // `id=0 ssid="name" auth_failures=1 duration=10 reason=WRONG_KEY`:
        // the name can hold anything, so it is read from both ends.
        let network = refused.strip_prefix("id=")?.split(' ').next()?;
        Some(Event::Refused {
            network: network.parse().ok()?,
            password: refused.trim_end().ends_with("reason=WRONG_KEY"),
        })
    }
}

/// A network in reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    pub ssid: Vec<u8>,
    pub lock: Lock,
    pub dbm: i32,
}

/// The answer to `SCAN_RESULTS`: every network once, by its strongest
/// station, the strongest network first. Those that hide their names are
/// left out.
pub fn heard(answer: &str) -> Vec<Heard> {
    let mut all: Vec<Heard> = Vec::new();
    // A full answer may break off in the middle of a line.
    let whole = if answer.ends_with('\n') || answer.len() < ANSWER - 64 {
        answer
    } else {
        answer.rsplit_once('\n').map_or("", |(whole, _)| whole)
    };
    for line in whole.lines().skip(1) {
        let mut parts = line.splitn(5, '\t').skip(2);
        let (Some(dbm), Some(flags), Some(name)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(dbm), ssid) = (dbm.parse(), unescape(name)) else {
            continue;
        };
        if ssid.iter().all(|&b| b == 0) {
            continue;
        }
        let lock = lock_of(flags);
        match all.iter_mut().find(|h| h.ssid == ssid) {
            Some(known) if known.dbm >= dbm => {}
            Some(known) => (known.dbm, known.lock) = (dbm, lock),
            None => all.push(Heard { ssid, lock, dbm }),
        }
    }
    all.sort_by_key(|h| -h.dbm);
    all
}

/// `[WPA2-PSK-CCMP][ESS]` and the like.
fn lock_of(flags: &str) -> Lock {
    if flags.contains("PSK") {
        Lock::Password
    } else if ["WPA", "RSN", "WEP", "OWE"]
        .iter()
        .any(|f| flags.contains(f))
    {
        Lock::Unsupported
    } else {
        Lock::Open
    }
}

/// The answer to `LIST_NETWORKS`: the number and the name of each network
/// that is remembered.
pub fn remembered(answer: &str) -> Vec<(u32, Vec<u8>)> {
    let line = |line: &str| {
        let mut parts = line.split('\t');
        Some((parts.next()?.parse().ok()?, unescape(parts.next()?)))
    };
    answer.lines().skip(1).filter_map(line).collect()
}

/// One value of the answer to `STATUS`.
pub fn value<'a>(status: &'a str, name: &str) -> Option<&'a str> {
    status
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
}

/// A name as it is written there, with everything but plain characters as
/// `\xd7`, back to its bytes.
fn unescape(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        match bytes.next() {
            Some(b'x') => {
                let digits = [bytes.next(), bytes.next()].map(|d| d.unwrap_or(b'0') as char);
                let value = digits.map(|d| d.to_digit(16).unwrap_or(0) as u8);
                out.push(value[0] << 4 | value[1]);
            }
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(b't') => out.push(b'\t'),
            Some(b'e') => out.push(0x1b),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn networks_are_read_from_a_search() {
        let answer = "bssid / frequency / signal level / flags / ssid\n\
            02:00:00:00:00:01\t2412\t-71\t[WPA2-PSK-CCMP][WPS][ESS]\tOlive Tree\n\
            02:00:00:00:00:02\t2437\t-48\t[WPA2-PSK-CCMP][ESS]\tOlive Tree\n\
            02:00:00:00:00:03\t2437\t-60\t[ESS]\tCorner\\tCafe \\\\ \\\"1\\\"\n\
            02:00:00:00:00:04\t2437\t-55\t[WPA2-EAP-CCMP][ESS]\tUniversity\n\
            02:00:00:00:00:05\t2437\t-80\t[WPA2-PSK+SAE-CCMP][ESS]\t\\xd7\\xa0\\xd7\\x95\\xd7\\xa2\\xd7\\x94\n\
            02:00:00:00:00:06\t2437\t-40\t[WPA2-PSK-CCMP][ESS]\t\n\
            02:00:00:00:00:07\t2437\t-41\t[WPA2-PSK-CCMP][ESS]\t\\x00\\x00\n";
        let found: Vec<_> = heard(answer)
            .into_iter()
            .map(|h| (String::from_utf8(h.ssid).unwrap(), h.lock, h.dbm))
            .collect();
        assert_eq!(
            found,
            [
                ("Olive Tree".to_string(), Lock::Password, -48),
                ("University".to_string(), Lock::Unsupported, -55),
                ("Corner\tCafe \\ \"1\"".to_string(), Lock::Open, -60),
                ("נועה".to_string(), Lock::Password, -80),
            ]
        );
        for (flags, lock) in [
            ("[WPA2-SAE-CCMP][ESS]", Lock::Unsupported),
            ("[RSN-OWE-CCMP][ESS]", Lock::Unsupported),
            ("[WEP][ESS]", Lock::Unsupported),
            ("[WPA-PSK-TKIP][ESS]", Lock::Password),
        ] {
            assert_eq!(lock_of(flags), lock, "{flags}");
        }
    }

    #[test]
    fn what_happens_is_read() {
        let wrong = "<3>CTRL-EVENT-SSID-TEMP-DISABLED id=2 ssid=\"a reason=x\" auth_failures=1 duration=10 reason=WRONG_KEY";
        assert_eq!(
            Event::parse(wrong),
            Some(Event::Refused {
                network: 2,
                password: true
            })
        );
        assert_eq!(
            Event::parse(&wrong.replace("WRONG_KEY", "CONN_FAILED")),
            Some(Event::Refused {
                network: 2,
                password: false
            })
        );
        assert_eq!(
            Event::parse("<3>CTRL-EVENT-SCAN-RESULTS "),
            Some(Event::Searched)
        );
        assert_eq!(Event::parse("<3>CTRL-EVENT-BSS-ADDED 1 02:00"), None);
        assert_eq!(
            remembered("network id / ssid / bssid / flags\n0\tOlive Tree\tany\t[CURRENT]\n"),
            [(0, b"Olive Tree".to_vec())]
        );
    }
}
