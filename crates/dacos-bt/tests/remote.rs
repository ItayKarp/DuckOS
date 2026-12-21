//! What headphones are told, against a scripted stand-in for the bus.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use dacos_bt::remote::{Announcer, PLAYER_PATH, Playing};
use dacos_bt::wire::{Framer, SIGNAL};
use dacos_bt::{Message, Value};

const WAIT: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_millis(50);

struct Rig {
    listener: UnixListener,
    socket: PathBuf,
}

/// One connection, as the bus has it.
struct Line {
    stream: UnixStream,
    framer: Framer,
    serial: u32,
}

impl Rig {
    fn new(name: &str) -> Rig {
        let socket = std::env::temp_dir().join(format!("dacos-{name}-{}", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        Rig {
            listener: UnixListener::bind(&socket).unwrap(),
            socket,
        }
    }

    /// Takes a connection through the handshake and up to the match rule.
    fn accept(&self) -> Line {
        let (mut stream, _) = self.listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let (mut line, mut byte) = (Vec::new(), [0u8]);
        loop {
            stream.read_exact(&mut byte).unwrap();
            line.push(byte[0]);
            if !line.ends_with(b"\r\n") {
                continue;
            }
            if line.ends_with(b"BEGIN\r\n") {
                break;
            }
            let answer: &[u8] = if line.starts_with(b"NEGOTIATE") {
                b"AGREE_UNIX_FD\r\n"
            } else {
                b"OK 0123456789abcdef0123456789abcdef\r\n"
            };
            stream.write_all(answer).unwrap();
            line.clear();
        }
        let mut line = Line {
            stream,
            framer: Framer::default(),
            serial: 100,
        };
        let hello = line.next("Hello");
        line.send(Message::reply(&hello).arg(Value::Str(":1.9".into())));
        let rule = line.next("AddMatch");
        assert!(rule.text().contains("arg0='org.bluez'"));
        line.send(Message::reply(&rule));
        line
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

impl Line {
    fn read(&mut self) -> Option<Message> {
        let mut chunk = [0u8; 4096];
        loop {
            if let Some(message) = self.framer.pop().unwrap() {
                return Some(message);
            }
            match self.stream.read(&mut chunk) {
                Ok(0) => return None,
                Ok(n) => self.framer.push(&chunk[..n]),
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    return None;
                }
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn next(&mut self, member: &str) -> Message {
        let message = self.read().unwrap_or_else(|| panic!("no {member} came"));
        assert_eq!(message.member.as_deref(), Some(member));
        message
    }

    fn send(&mut self, mut message: Message) {
        self.serial += 1;
        message.serial = self.serial;
        self.stream.write_all(&message.encode()).unwrap();
    }

    /// Takes a registering, and says what status came with it.
    fn registered(&mut self) -> String {
        let call = self.next("RegisterPlayer");
        assert_eq!(call.path.as_deref(), Some("/org/bluez/hci0"));
        assert_eq!(call.body[0], Value::Path(PLAYER_PATH.into()));
        assert_eq!(call.body[1].signature(), "a{sv}");
        assert!(
            call.body[1].get("CanControl").is_none(),
            "with it BlueZ would keep the presses from the input device"
        );
        let status = status(&call.body[1]);
        self.send(Message::reply(&call));
        status
    }

    fn told(&mut self) -> String {
        let signal = self.next("PropertiesChanged");
        assert_eq!(signal.kind, SIGNAL);
        assert_eq!(signal.path.as_deref(), Some(PLAYER_PATH));
        assert_eq!(signal.text(), "org.mpris.MediaPlayer2.Player");
        assert_eq!(signal.body[2].signature(), "as");
        status(&signal.body[1])
    }
}

fn status(properties: &Value) -> String {
    let status = properties.get("PlaybackStatus").unwrap().plain();
    status.as_str().unwrap().to_owned()
}

fn announcer(rig: &Rig) -> Announcer {
    Announcer::start(&rig.socket, "/org/bluez/hci0", AGAIN).unwrap()
}

#[test]
fn headphones_are_told_that_music_plays_and_that_it_does_not() {
    let rig = Rig::new("remote-told");
    let announcer = announcer(&rig);
    let mut line = rig.accept();
    assert_eq!(line.registered(), "Stopped");
    announcer.say(Playing::Playing);
    assert_eq!(line.told(), "Playing");
    // Said on every frame; told once.
    for _ in 0..100 {
        announcer.say(Playing::Playing);
    }
    announcer.say(Playing::Paused);
    assert_eq!(line.told(), "Paused");
    drop(announcer);
    assert!(line.read().is_none(), "and nothing more");
}

#[test]
fn a_bluez_that_is_not_there_yet_is_asked_again() {
    let rig = Rig::new("remote-later");
    let announcer = announcer(&rig);
    let mut line = rig.accept();
    let early = line.next("RegisterPlayer");
    line.send(Message::error_reply(
        &early,
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "",
    ));
    // What plays by then is what it hears.
    announcer.say(Playing::Playing);
    assert_eq!(line.registered(), "Playing");
}

#[test]
fn let_go_or_started_again_bluez_is_told_afresh() {
    let rig = Rig::new("remote-again");
    let announcer = announcer(&rig);
    announcer.say(Playing::Playing);
    let mut line = rig.accept();
    line.registered();
    let mut release = Message::call(
        ":1.9",
        PLAYER_PATH,
        "org.mpris.MediaPlayer2.Player",
        "Release",
    );
    release.sender = Some(":1.2".into());
    line.send(release);
    let answer = line.read().unwrap();
    assert!(answer.reply_to.is_some() && answer.error.is_none());
    assert_eq!(line.registered(), "Playing");
    line.send(
        Message {
            kind: SIGNAL,
            path: Some("/org/freedesktop/DBus".into()),
            interface: Some("org.freedesktop.DBus".into()),
            member: Some("NameOwnerChanged".into()),
            ..Message::default()
        }
        .arg(Value::Str("org.bluez".into()))
        .arg(Value::Str(String::new()))
        .arg(Value::Str(":1.30".into())),
    );
    assert_eq!(line.registered(), "Playing");
    // The whole bus gone: another connection.
    drop(line);
    assert_eq!(rig.accept().registered(), "Playing");
}

#[test]
fn a_bluez_that_does_not_answer_holds_up_nobody() {
    let rig = Rig::new("remote-dumb");
    let announcer = announcer(&rig);
    let mut line = rig.accept();
    line.next("RegisterPlayer");
    let (done, finished): (_, Receiver<()>) = channel();
    std::thread::spawn(move || {
        announcer.say(Playing::Playing);
        drop(announcer);
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(Duration::from_secs(1))
        .expect("saying and stopping do not wait");
}
