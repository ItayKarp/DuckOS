//! The time from the network: one question to a time server (SNTP), and
//! before it one to the network's name server for where that is.
//!
//! The name is not looked up through the C library: the player's is of a
//! version that reads the name server's address once, when the program
//! starts, which is before there is a network.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The public pool of time servers.
pub const SERVER: &str = "pool.ntp.org";
/// Where the network's name servers are written when it is joined.
pub const RESOLV_CONF: &str = "/etc/resolv.conf";

const WAIT: Duration = Duration::from_secs(3);
/// From 1900, where the servers count from, to 1970.
const EPOCH: u32 = 2_208_988_800;

/// Seconds since 1970, from `server`.
pub fn from_network(server: &str, resolv_conf: &Path) -> io::Result<u32> {
    let names = std::fs::read_to_string(resolv_conf)?;
    let mut last = io::Error::other("no name server");
    for name_server in name_servers(&names) {
        match look_up(server, SocketAddr::new(name_server, 53)) {
            Ok(at) => return ask(SocketAddr::new(at.into(), 123)),
            Err(why) => last = why,
        }
    }
    Err(last)
}

pub(crate) fn name_servers(text: &str) -> Vec<IpAddr> {
    text.lines()
        .filter_map(|line| line.strip_prefix("nameserver ")?.split_whitespace().next())
        .filter_map(|address| address.parse().ok())
        .collect()
}

/// Sends a question and gives the answer, if it is from who was asked.
fn exchange(to: SocketAddr, question: &[u8], answer: &mut [u8]) -> io::Result<usize> {
    let any: SocketAddr = match to {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(any)?;
    socket.connect(to)?;
    socket.set_read_timeout(Some(WAIT))?;
    socket.send(question)?;
    socket.recv(answer)
}

/// Something that differs from one question to the next, so that an answer
/// can be told to be to this one.
fn token() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    hasher.finish()
}

pub(crate) fn look_up(name: &str, server: SocketAddr) -> io::Result<Ipv4Addr> {
    let id = (token() as u16).to_be_bytes();
    let mut question = vec![id[0], id[1], 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in name.split('.') {
        question.push(part.len() as u8);
        question.extend(part.bytes());
    }
    question.extend([0, 0, 1, 0, 1]);
    let mut answer = [0; 512];
    let length = exchange(server, &question, &mut answer)?;
    first_address(&answer[..length], id)
        .ok_or_else(|| io::Error::other("the name server does not know that name"))
}

/// The first IPv4 address in a name server's answer.
fn first_address(answer: &[u8], id: [u8; 2]) -> Option<Ipv4Addr> {
    let number = |at: usize| Some(u16::from_be_bytes([*answer.get(at)?, *answer.get(at + 1)?]));
    // After a name, which ends with nothing or with a pointer to the rest.
    let skip_name = |mut at: usize| loop {
        match *answer.get(at)? {
            0 => return Some(at + 1),
            long if long >= 0xc0 => return Some(at + 2),
            length => at += 1 + usize::from(length),
        }
    };
    if answer.get(..2)? != id || answer.get(2)? & 0x80 == 0 || answer.get(3)? & 0x0f != 0 {
        return None;
    }
    let mut at = 12;
    for _ in 0..number(4)? {
        at = skip_name(at)? + 4;
    }
    for _ in 0..number(6)? {
        at = skip_name(at)?;
        let (kind, length) = (number(at)?, usize::from(number(at + 8)?));
        at += 10;
        let data = answer.get(at..at + length)?;
        if let (1, &[a, b, c, d]) = (kind, data) {
            return Some(Ipv4Addr::new(a, b, c, d));
        }
        at += length;
    }
    None
}

/// Asks a time server.
pub fn ask(server: SocketAddr) -> io::Result<u32> {
    let token = token().to_be_bytes();
    let mut question = [0; 48];
    question[0] = 0x23;
    // What the server sends back as "when you asked": no need to tell it
    // what time the player thinks it is.
    question[40..].copy_from_slice(&token);
    let mut answer = [0; 48];
    let length = exchange(server, &question, &mut answer)?;
    read_time(&answer[..length], token)
        .ok_or_else(|| io::Error::other("the time server's answer is not one"))
}

fn read_time(answer: &[u8], token: [u8; 8]) -> Option<u32> {
    let answer: &[u8; 48] = answer.try_into().ok()?;
    let is_server = answer[0] & 0x07 == 4;
    let knows = answer[0] >> 6 != 3 && (1..=15).contains(&answer[1]);
    if !is_server || !knows || answer[24..32] != token {
        return None;
    }
    let since_1900 = u32::from_be_bytes(answer[40..44].try_into().ok()?);
    // The count begins again in 2036, and this comes out right all the same.
    let utc = since_1900.wrapping_sub(EPOCH);
    (utc >= dacos_ui_model::clock::FLOOR).then_some(utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u32 = 1_797_704_100;

    #[test]
    fn the_time_is_asked_for_and_checked() {
        let server = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let at = server.local_addr().unwrap();
        let answering = std::thread::spawn(move || {
            for wrong in [false, true] {
                let mut asked = [0; 48];
                let (_, from) = server.recv_from(&mut asked).unwrap();
                let mut answer = [0; 48];
                (answer[0], answer[1]) = (0x24, 2);
                answer[24..32].copy_from_slice(&asked[40..]);
                answer[24] ^= u8::from(wrong);
                answer[40..44].copy_from_slice(&NOW.wrapping_add(EPOCH).to_be_bytes());
                server.send_to(&answer, from).unwrap();
            }
        });
        assert_eq!(ask(at).unwrap(), NOW);
        assert!(ask(at).is_err(), "an answer to another question");
        answering.join().unwrap();
    }

    #[test]
    fn a_name_servers_answer_is_read() {
        assert_eq!(
            name_servers("search home # wlan0\nnameserver 192.0.2.1 # wlan0\n"),
            [IpAddr::from([192, 0, 2, 1])]
        );
        // pool.example: an alias first, then its address.
        let mut answer = vec![7, 9, 0x81, 0x80, 0, 1, 0, 2, 0, 0, 0, 0];
        answer.extend(b"\x04pool\x07example\x00\x00\x01\x00\x01");
        answer.extend(b"\xc0\x0c\x00\x05\x00\x01\x00\x00\x00\x3c\x00\x04\x01a\xc0\x11");
        answer.extend(b"\xc0\x2a\x00\x01\x00\x01\x00\x00\x00\x3c\x00\x04\xc0\x00\x02\x07");
        let address = Some(Ipv4Addr::new(192, 0, 2, 7));
        assert_eq!(first_address(&answer, [7, 9]), address);
        assert_eq!(first_address(&answer, [7, 8]), None, "another question's");
        // Broken off anywhere, it is refused and nothing worse.
        for length in 0..answer.len() {
            assert_eq!(first_address(&answer[..length], [7, 9]), None);
        }
    }
}
