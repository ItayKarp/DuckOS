//! The Bluetooth sound output against a stand-in for the bus and BlueALSA.
//!
//! The stand-in speaks real D-Bus on a socket, hands over a real pipe and a
//! real command socket as BlueALSA does (as file descriptors beside the
//! answer), and keeps what is written to them. What it cannot show is that
//! the player's BlueALSA agrees, or that anything is heard.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_audio::{Output, Samples, volume};
use dacos_bt::bus::send_with_fds;
use dacos_bt::sound::S16_LE;
use dacos_bt::wire::Framer;
use dacos_bt::{BluealsaOutput, Message, SoundConfig, Value};

/// What the owner's AirPods and JBL Charge 5 say of themselves.
const TAKES_VOLUME: &str = "35870900000A4F49110C090001350319110C0900020A000000000900043510350619010009001735061900170901040900053503191002090006352409656E09006A09010009667209006A09011009646509006A090120096A6109006A09013009000808FF0900093508350619110E090105090100250C415652435020546172676574090311090002";
const SAYS_IT_PLAYS_TOO: &str = "35610900000A00010006090001350319110C0900043510350619010009001735061900170901040900053503191002090006350909656E09006A09010009000808FF0900093508350619110E0901060901002509415652435020544700090311090003";

const PCM_PATH: &str = "/org/bluealsa/hci0/dev_AA_00_00_00_00_0A/a2dpsrc/sink";

#[derive(Default)]
struct Fake {
    /// Headphones are connected, taking this rate.
    rate: Option<u32>,
    format: u16,
    /// Every byte written to the pipe.
    heard: Vec<u8>,
    commands: Vec<String>,
    opens: u32,
    /// The device disconnects: the pipe's far end closes.
    cut: bool,
    /// How long opening takes, as when the headphones have to start
    /// their side first.
    slow_open: Duration,
    /// What BlueZ keeps of the device's records: its remote control target.
    record: Option<&'static str>,
    /// The remote control's channel is not up yet.
    no_control: bool,
    /// Every volume the headphones were given.
    volumes: Vec<u16>,
    /// How many were set while nothing could bring them to the headphones:
    /// BlueZ answers those with success and loses them.
    lost: u32,
    /// Setting the volume is refused.
    refuses_volume: bool,
    /// How long setting it takes.
    slow_volume: Duration,
    /// This side's copies of what was handed over, kept open. On macOS a
    /// socket that its sender closes before the receiver has taken it out
    /// of the message arrives dead; Linux has no such trouble.
    handed: Vec<(File, UnixDatagram)>,
}

fn objects(fake: &Fake) -> Value {
    let mut entries = Vec::new();
    if let Some(rate) = fake.rate {
        let line = |mode: &str, path: &str| {
            let pcm = Value::properties(vec![
                (
                    "Device",
                    Value::Path("/org/bluez/hci0/dev_AA_00_00_00_00_0A".into()),
                ),
                ("Transport", Value::Str("A2DP-source".into())),
                ("Mode", Value::Str(mode.into())),
                ("Format", Value::U16(fake.format)),
                ("Channels", Value::U8(2)),
                ("Sampling", Value::U32(rate)),
                ("Codec", Value::Str("SBC".into())),
                ("Volume", Value::U16(0x7f7f)),
            ]);
            Value::Entry(
                Box::new(Value::Path(path.into())),
                Box::new(Value::Array(
                    "{sa{sv}}".into(),
                    vec![Value::Entry(
                        Box::new(Value::Str("org.bluealsa.PCM1".into())),
                        Box::new(pcm),
                    )],
                )),
            )
        };
        // A direction that cannot be played to comes first, to be passed over.
        entries.push(line(
            "source",
            "/org/bluealsa/hci0/dev_AA_00_00_00_00_0A/a2dpsnk/source",
        ));
        entries.push(line("sink", PCM_PATH));
    }
    Value::Array("{oa{sa{sv}}}".into(), entries)
}

/// Opens the line as BlueALSA does: a pipe and a pair of sockets, one end
/// of each kept here and read on threads of their own.
fn open(fake: &Arc<Mutex<Fake>>) -> (File, UnixDatagram) {
    let mut ends = [0; 2];
    // SAFETY: pipe fills the two descriptors it is given room for.
    assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
    // SAFETY: both are new and owned by nobody else.
    let (mut read, write) = unsafe { (File::from_raw_fd(ends[0]), File::from_raw_fd(ends[1])) };
    // SAFETY: fcntl on a descriptor this owns.
    unsafe { libc::fcntl(read.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) };
    let (ours, theirs) = UnixDatagram::pair().unwrap();
    ours.set_read_timeout(Some(Duration::from_millis(5)))
        .unwrap();

    let model = fake.clone();
    std::thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        loop {
            if model.lock().unwrap().cut {
                return;
            }
            match read.read(&mut chunk) {
                Ok(0) => return,
                Ok(n) => model.lock().unwrap().heard.extend(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => return,
            }
        }
    });
    let model = fake.clone();
    std::thread::spawn(move || {
        let mut command = [0u8; 32];
        loop {
            if model.lock().unwrap().cut {
                return;
            }
            match ours.recv(&mut command) {
                Ok(0) => return,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&command[..n]).into_owned();
                    model.lock().unwrap().commands.push(text);
                    if ours.send(b"OK").is_err() {
                        return;
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => return,
            }
        }
    });
    (write, theirs)
}

fn serve(mut stream: UnixStream, fake: Arc<Mutex<Fake>>) {
    let mut line = Vec::new();
    let mut byte = [0u8];
    loop {
        if stream.read(&mut byte).unwrap_or(0) == 0 {
            return;
        }
        line.push(byte[0]);
        if line.ends_with(b"\r\n") {
            if line.ends_with(b"BEGIN\r\n") {
                break;
            }
            if line.starts_with(b"NEGOTIATE_UNIX_FD") {
                stream.write_all(b"AGREE_UNIX_FD\r\n").unwrap();
            } else {
                stream
                    .write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")
                    .unwrap();
            }
            line.clear();
        }
    }
    let mut framer = Framer::default();
    let mut serial = 0;
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => framer.push(&chunk[..n]),
        }
        while let Some(mut call) = framer.pop().unwrap() {
            call.sender = Some(":1.5".into());
            let mut reply = match call.member.as_deref().unwrap_or("") {
                "Hello" => Message::reply(&call).arg(Value::Str(":1.5".into())),
                "Get" => {
                    // BlueZ: whether the remote control's channel is up.
                    assert_eq!(
                        call.path.as_deref(),
                        Some("/org/bluez/hci0/dev_AA_00_00_00_00_0A")
                    );
                    assert_eq!(call.body[0].as_str(), Some("org.bluez.MediaControl1"));
                    assert_eq!(call.body[1].as_str(), Some("Connected"));
                    let up = !fake.lock().unwrap().no_control;
                    Message::reply(&call).arg(Value::Variant(Box::new(Value::Bool(up))))
                }
                "GetManagedObjects" => {
                    assert_eq!(call.path.as_deref(), Some("/org/bluealsa"));
                    Message::reply(&call).arg(objects(&fake.lock().unwrap()))
                }
                "Set" => {
                    assert_eq!(call.path.as_deref(), Some(PCM_PATH));
                    assert_eq!(call.body[0].as_str(), Some("org.bluealsa.PCM1"));
                    assert_eq!(call.body[1].as_str(), Some("Volume"));
                    let takes = fake.lock().unwrap().slow_volume;
                    std::thread::sleep(takes);
                    let mut fake = fake.lock().unwrap();
                    match call.body[2].plain() {
                        Value::U16(volume) if !fake.refuses_volume => {
                            if fake.no_control {
                                fake.lost += 1;
                            } else {
                                fake.volumes.push(*volume);
                            }
                            Message::reply(&call)
                        }
                        _ => Message::error_reply(&call, "org.test.Refused", "no"),
                    }
                }
                "Open" => {
                    assert_eq!(call.path.as_deref(), Some(PCM_PATH));
                    fake.lock().unwrap().opens += 1;
                    let wait = fake.lock().unwrap().slow_open;
                    std::thread::sleep(wait);
                    let (pipe, socket) = open(&fake);
                    let mut reply = Message::reply(&call).arg(Value::Fd(0)).arg(Value::Fd(1));
                    reply.fds = 2;
                    serial += 1;
                    reply.serial = serial;
                    send_with_fds(
                        &stream,
                        &reply.encode(),
                        &[pipe.as_raw_fd(), socket.as_raw_fd()],
                    )
                    .unwrap();
                    fake.lock().unwrap().handed.push((pipe, socket));
                    continue;
                }
                other => Message::error_reply(&call, "org.test.Unknown", other),
            };
            serial += 1;
            reply.serial = serial;
            if stream.write_all(&reply.encode()).is_err() {
                return;
            }
        }
    }
}

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A bus with BlueALSA on it, and an output pointed at it.
fn output(fake: Fake) -> (BluealsaOutput, Arc<Mutex<Fake>>) {
    // No silence of the output's own, so that what is heard is what was
    // sent; the tests of the silence ask for it.
    output_that(fake, Duration::ZERO, Duration::from_secs(20))
}

/// An output that keeps its line `keep_fed` ahead with silence and closes
/// it after `idle` of nothing else.
fn output_that(
    fake: Fake,
    keep_fed: Duration,
    idle: Duration,
) -> (BluealsaOutput, Arc<Mutex<Fake>>) {
    let name = std::env::temp_dir().join(format!(
        "dacos-bt-sound-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let socket: PathBuf = name.with_extension("sock");
    let _ = std::fs::remove_file(&socket);
    let records = name.with_extension("records");
    let _ = std::fs::remove_dir_all(&records);
    if let Some(record) = fake.record {
        let kept = records.join("00:11:22:33:44:55/cache");
        std::fs::create_dir_all(&kept).unwrap();
        let text = format!("[General]\nName=x\n\n[ServiceRecords]\n0x00010006={record}\n");
        std::fs::write(kept.join("AA:00:00:00:00:0A"), text).unwrap();
    }
    let listener = UnixListener::bind(&socket).unwrap();
    let fake = Arc::new(Mutex::new(fake));
    let model = fake.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let model = model.clone();
            std::thread::spawn(move || serve(stream, model));
        }
    });
    let config = SoundConfig {
        socket,
        call: Duration::from_millis(500),
        records,
        control: Duration::from_millis(800),
        volume_every: Duration::from_millis(20),
        open: Duration::from_secs(3),
        patience: Duration::from_millis(300),
        drain: Duration::from_millis(500),
        keep_fed,
        idle,
    };
    (BluealsaOutput::new(config), fake)
}

fn headphones(rate: u32) -> Fake {
    Fake {
        rate: Some(rate),
        format: S16_LE,
        ..Fake::default()
    }
}

/// What the stand-in has been sent, as samples, once `bytes` have arrived.
fn heard(fake: &Arc<Mutex<Fake>>, bytes: usize) -> Vec<i16> {
    let start = Instant::now();
    loop {
        let got = fake.lock().unwrap().heard.clone();
        if got.len() >= bytes {
            return got
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| i16::from_le_bytes(*b))
                .collect();
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{} of {bytes} bytes arrived",
            got.len()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn ramp(frames: usize) -> Vec<i16> {
    (0..frames * 2)
        .map(|n| (n as i16).wrapping_mul(37))
        .collect()
}

#[test]
fn music_reaches_the_pipe_bluealsa_hands_over() {
    let (mut output, fake) = output(headphones(44_100));
    output.set_attenuation(0).unwrap();
    output.start(44_100, 2, false).unwrap();
    let info = output.info().unwrap().clone();
    assert_eq!(
        (info.path.as_str(), info.rate, info.channels),
        (PCM_PATH, 44_100, 2)
    );
    assert_eq!((info.codec.as_str(), info.volume), ("SBC", Some(0x7f7f)));

    // More than a pipe holds, so the writes have to wait their turn.
    let music = ramp(60_000);
    for block in music.chunks(8192) {
        output.write(Samples::S16(block)).unwrap();
    }
    output.finish().unwrap();
    assert_eq!(
        heard(&fake, music.len() * 2),
        music,
        "every sample, in order"
    );
    // BlueALSA is not asked to drain: that is a wait for the line to run
    // dry, and on the player a line that runs dry loses its sound.
    assert!(fake.lock().unwrap().commands.is_empty());
    assert_eq!(fake.lock().unwrap().opens, 1);
}

#[test]
fn a_line_that_is_slow_to_open_is_waited_for() {
    // Longer than any other answer is waited for: on the player the first
    // build gave up after 1.5 s, again and again, and never got a line.
    let mut fake = headphones(44_100);
    fake.slow_open = Duration::from_millis(900);
    let (mut output, fake) = output(fake);
    output.set_attenuation(0).unwrap();
    output.start(44_100, 2, false).unwrap();
    output.write(Samples::S16(&[5, -5])).unwrap();
    assert_eq!(heard(&fake, 4), [5, -5]);
    assert_eq!(fake.lock().unwrap().opens, 1);
}

#[test]
fn the_next_track_plays_down_the_same_line() {
    let (mut output, fake) = output(headphones(44_100));
    output.set_attenuation(0).unwrap();
    output.start(44_100, 2, false).unwrap();
    output.write(Samples::S16(&ramp(100))).unwrap();
    output.start(44_100, 1, false).unwrap();
    output.write(Samples::S16(&[9, -9])).unwrap();
    let got = heard(&fake, 400 + 8);
    assert_eq!(got[..200], ramp(100));
    assert_eq!(got[200..], [9, 9, -9, -9], "one channel on both sides");
    assert_eq!(fake.lock().unwrap().opens, 1);
}

#[test]
fn the_level_is_set_by_scaling_and_starts_at_silence() {
    let (mut output, fake) = output(headphones(44_100));
    // No level set yet: nothing is let through.
    output.start(44_100, 2, false).unwrap();
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    assert!(heard(&fake, 400).iter().all(|s| s.abs() <= 1));
    // 12 units of attenuation are 6 dB: half.
    output.set_attenuation(12).unwrap();
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    let got = heard(&fake, 800);
    assert!(
        got[200..]
            .iter()
            .all(|s| (i32::from(*s) - 10_024).abs() <= 2),
        "{:?}",
        &got[200..204]
    );
}

#[test]
fn headphones_that_take_a_volume_have_it_set_and_get_the_sound_whole() {
    let mut fake = headphones(44_100);
    fake.record = Some(TAKES_VOLUME);
    let (mut output, fake) = output(fake);
    // Step 28 of 100 is 36 of 127, on both sides.
    output.set_attenuation(volume::attenuation(28)).unwrap();
    output.start(44_100, 2, false).unwrap();
    assert_eq!(fake.lock().unwrap().volumes, [0x2424]);
    let music = ramp(500);
    output.write(Samples::S16(&music)).unwrap();
    assert_eq!(
        heard(&fake, 2_000),
        music,
        "not scaled: every sample as it was"
    );

    // The same level again says nothing; another one does; so does silence.
    output.set_attenuation(volume::attenuation(28)).unwrap();
    output.set_attenuation(volume::attenuation(100)).unwrap();
    given(&fake, 0x7f7f);
    output.set_attenuation(volume::SILENT).unwrap();
    given(&fake, 0);
    assert_eq!(fake.lock().unwrap().volumes, [0x2424, 0x7f7f, 0]);

    // The next track on the same line does not set it again.
    output.start(44_100, 2, false).unwrap();
    assert_eq!(fake.lock().unwrap().volumes.len(), 3);
}

/// Every sample at this level, give or take the dither.
fn all_at(got: &[i16], level: i32) {
    assert!(
        got.iter().all(|s| (i32::from(*s) - level).abs() <= 2),
        "not at {level}: {:?}",
        &got[..4]
    );
}

#[test]
fn a_speaker_that_would_sit_on_its_volume_has_the_sound_scaled_at_once() {
    // The owner's JBL: volumes sent to it arrived 40 s later, all in one go.
    let mut fake = headphones(44_100);
    fake.record = Some(SAYS_IT_PLAYS_TOO);
    let (mut output, fake) = output(fake);
    output.set_attenuation(volume::attenuation(88)).unwrap();
    output.start(44_100, 2, false).unwrap();
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    all_at(&heard(&fake, 400), 10_024);
    // Each step is heard in the very next sound, up and down, at 0.5 dB a
    // step also where the DAC's scale goes faster.
    let mut bytes = 400;
    for step in [94, 100, 40, 20, 0, 88] {
        output.set_attenuation(volume::attenuation(step)).unwrap();
        output.write(Samples::S16(&[20_000; 200])).unwrap();
        bytes += 400;
        let got = heard(&fake, bytes);
        let level = match step {
            0 => 0.0,
            step => 20_000.0 * 10f64.powf(-0.5 * f64::from(100 - step) / 20.0),
        };
        all_at(&got[got.len() - 200..], level as i32);
    }
    // And the speaker's own volume is never touched.
    std::thread::sleep(Duration::from_millis(50));
    assert!(fake.lock().unwrap().volumes.is_empty());
}

#[test]
fn a_volume_waits_for_the_remote_controls_channel_and_the_sound_does_not() {
    let mut fake = headphones(44_100);
    fake.record = Some(TAKES_VOLUME);
    fake.no_control = true;
    let (mut output, fake) = output(fake);
    output.set_attenuation(volume::attenuation(88)).unwrap();
    let asked = Instant::now();
    output.start(44_100, 2, false).unwrap();
    for step in [70, 60, 88] {
        output.set_attenuation(volume::attenuation(step)).unwrap();
    }
    assert!(
        asked.elapsed() < Duration::from_millis(400),
        "nobody waits: {:?}",
        asked.elapsed()
    );
    // Scaled meanwhile, and nothing given to a BlueZ that would lose it.
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    all_at(&heard(&fake, 400), 10_024);
    fake.lock().unwrap().no_control = false;
    // 88 of 100 is 112 of 127. Only the newest level is set, and from there
    // the sound goes whole.
    given(&fake, 0x7070);
    std::thread::sleep(Duration::from_millis(50));
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    all_at(&heard(&fake, 800)[200..], 20_000);
    let fake = fake.lock().unwrap();
    assert_eq!((fake.volumes.as_slice(), fake.lost), (&[0x7070][..], 0));
}

#[test]
fn headphones_with_no_remote_control_at_all_have_the_sound_scaled() {
    let mut fake = headphones(44_100);
    fake.record = Some(TAKES_VOLUME);
    fake.no_control = true;
    let (mut output, fake) = output(fake);
    output.set_attenuation(12).unwrap();
    output.start(44_100, 2, false).unwrap();
    // Longer than the channel is waited for.
    std::thread::sleep(Duration::from_millis(1_200));
    fake.lock().unwrap().no_control = false;
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    all_at(&heard(&fake, 400), 10_024);
    assert!(fake.lock().unwrap().volumes.is_empty());
}

/// Waits until the headphones have been given `volume`.
fn given(fake: &Arc<Mutex<Fake>>, volume: u16) {
    let start = Instant::now();
    while fake.lock().unwrap().volumes.last() != Some(&volume) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{volume:#06x} never came: {:?}",
            fake.lock().unwrap().volumes
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_held_volume_key_does_not_hold_up_the_music() {
    // Headphones that take 100 ms over each change of volume, and a key that
    // asks for a step with every block of music.
    let mut fake = headphones(48_000);
    fake.record = Some(TAKES_VOLUME);
    fake.slow_volume = Duration::from_millis(100);
    let (mut output, fake) = output(fake);
    output.set_attenuation(volume::attenuation(20)).unwrap();
    output.start(48_000, 2, false).unwrap();
    assert_eq!(
        fake.lock().unwrap().volumes.len(),
        1,
        "the first level is there before any sound"
    );
    let block = [1_000i16; 2 * 480];
    let mut slowest = Duration::ZERO;
    for step in 21..=80 {
        let asked = Instant::now();
        output.set_attenuation(volume::attenuation(step)).unwrap();
        slowest = slowest.max(asked.elapsed());
        output.write(Samples::S16(&block)).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        slowest < Duration::from_millis(50),
        "the music waited {slowest:?} for a change of volume"
    );
    // The last level arrives, and most of those between are passed over.
    given(&fake, 0x6666);
    let volumes = fake.lock().unwrap().volumes.clone();
    assert!((3..=15).contains(&volumes.len()), "{volumes:04x?}");
    assert!(volumes.is_sorted(), "{volumes:04x?}");
}

#[test]
fn a_volume_refused_in_the_middle_of_a_track_scales_the_sound_from_there() {
    let mut fake = headphones(44_100);
    fake.record = Some(TAKES_VOLUME);
    let (mut output, fake) = output(fake);
    output.set_attenuation(0).unwrap();
    output.start(44_100, 2, false).unwrap();
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    heard_at(&fake, 20_000, 200);
    fake.lock().unwrap().refuses_volume = true;
    output.set_attenuation(12).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    let got = heard(&fake, 800);
    assert!(
        got[200..].iter().all(|s| (9_900..=20_000).contains(s)) && got[399] < 10_100,
        "{:?}",
        &got[200..]
    );
}

#[test]
fn a_volume_that_cannot_be_set_falls_back_to_scaling_the_sound() {
    let mut fake = headphones(44_100);
    fake.record = Some(TAKES_VOLUME);
    fake.refuses_volume = true;
    let (mut output, fake) = output(fake);
    // 12 units of attenuation are 6 dB: half.
    output.set_attenuation(12).unwrap();
    output.start(44_100, 2, false).unwrap();
    output.write(Samples::S16(&[20_000; 200])).unwrap();
    let got = heard(&fake, 400);
    assert!(
        got.iter().all(|s| (i32::from(*s) - 10_024).abs() <= 2),
        "{:?}",
        &got[..4]
    );
    assert!(fake.lock().unwrap().volumes.is_empty());
}

#[test]
fn a_file_at_another_rate_or_width_is_brought_to_the_links() {
    let (mut output, fake) = output(headphones(44_100));
    output.set_attenuation(0).unwrap();
    output.start(96_000, 2, true).unwrap();
    // Half a second of a steady level, 24 bits wide.
    let wide = vec![2_000_000i32; 96_000];
    for block in wide.chunks(8192) {
        output.write(Samples::S24(block)).unwrap();
    }
    output.finish().unwrap();
    let wanted = 22_050 * 2;
    let got = heard(&fake, (wanted - 8) * 2);
    assert!(got.len().abs_diff(wanted) <= 8, "{} samples", got.len());
    let middle = &got[got.len() / 4..got.len() * 3 / 4];
    let level = 2_000_000 / 256;
    assert!(
        middle.iter().all(|s| (i32::from(*s) - level).abs() <= 8),
        "{:?}",
        &middle[..4]
    );
}

#[test]
fn a_pause_is_nothing_sent_and_bluealsa_is_told_nothing() {
    let (mut output, fake) = output(headphones(48_000));
    output.set_attenuation(0).unwrap();
    output.start(48_000, 2, false).unwrap();
    output.write(Samples::S16(&ramp(10))).unwrap();
    output.pause().unwrap();
    output.resume().unwrap();
    output.write(Samples::S16(&[5, -5])).unwrap();
    // The ten frames, then the two after the pause.
    heard(&fake, 44);
    output.pause().unwrap();
    // A new track while paused plays: the pause does not outlive it.
    output.start(48_000, 2, false).unwrap();
    output.write(Samples::S16(&[9, -9])).unwrap();
    let got = heard(&fake, 48);
    assert_eq!(got[20..], [5, -5, 9, -9]);
    // On the player, a line told to pause, drop and resume went silent.
    assert!(fake.lock().unwrap().commands.is_empty());
    assert_eq!(fake.lock().unwrap().opens, 1);
    // The shell's check can still say those words.
    output.tell("Pause").unwrap();
    output.tell("Resume").unwrap();
    assert_eq!(fake.lock().unwrap().commands, ["Pause", "Resume"]);
}

#[test]
fn a_track_cut_short_is_dropped_and_not_played_out() {
    // A file at another rate than the link's, so that the rate change is
    // holding a last fraction of a second when the track is cut.
    let (mut output, fake) = output(headphones(48_000));
    output.set_attenuation(0).unwrap();
    output.start(44_100, 2, false).unwrap();
    let old = ramp(4_410);
    output.write(Samples::S16(&old)).unwrap();
    // What that much gives before the end of the track is played out.
    let mut same = dacos_audio::Converter::new(44_100, 2, 48_000, 2);
    same.set_gain(1.0);
    let mut before_the_end = Vec::new();
    same.convert(Samples::S16(&old), &mut before_the_end);
    let mut with_the_end = before_the_end.clone();
    same.flush(&mut with_the_end);
    assert!(with_the_end.len() > before_the_end.len());

    // A skip, once all of that has gone down the line: the playback
    // thread pauses, then starts the next track.
    heard(&fake, before_the_end.len() * 2);
    output.pause().unwrap();
    let asked = Instant::now();
    output.start(48_000, 2, false).unwrap();
    assert!(asked.elapsed() < Duration::from_millis(250), "no waiting");
    output.write(Samples::S16(&[7, -7])).unwrap();
    let wanted = before_the_end.len() + 2;
    let got = heard(&fake, wanted * 2);
    std::thread::sleep(Duration::from_millis(50));
    let got_later = fake.lock().unwrap().heard.len() / 2;
    assert_eq!(
        (got.len(), got_later),
        (wanted, wanted),
        "nothing of the old track's end"
    );
    assert_eq!(got[wanted - 2..], [7, -7]);
    // BlueALSA is told nothing: see the pause test.
    assert!(fake.lock().unwrap().commands.is_empty());
    assert_eq!(fake.lock().unwrap().opens, 1, "the line is kept");
}

#[test]
fn with_no_device_there_is_nothing_to_start() {
    let (mut output, _fake) = output(Fake::default());
    let why = output.start(44_100, 2, false).unwrap_err();
    assert_eq!(why, "no Bluetooth device is taking sound");
    assert!(output.write(Samples::S16(&[1, 2])).is_err());
    assert!(output.info().is_none());
}

#[test]
fn a_link_in_a_shape_not_handled_is_refused_not_played_wrong() {
    let mut fake = headphones(96_000);
    // 32-bit samples, as LDAC takes.
    fake.format = 0x8420;
    let (mut output, fake) = output(fake);
    let why = output.start(44_100, 2, false).unwrap_err();
    assert!(why.contains("not handled yet"), "{why}");
    assert_eq!(fake.lock().unwrap().opens, 0);
}

#[test]
fn a_device_that_goes_away_is_an_error_and_the_next_start_looks_again() {
    let (mut output, fake) = output(headphones(44_100));
    output.set_attenuation(0).unwrap();
    output.start(44_100, 2, false).unwrap();
    output.write(Samples::S16(&ramp(100))).unwrap();
    heard(&fake, 400);
    fake.lock().unwrap().cut = true;
    // Writing fails once the far end has closed (at once, or when the pipe
    // is full and nothing takes from it).
    let block = ramp(8192);
    let start = Instant::now();
    let why = loop {
        if let Err(why) = output.write(Samples::S16(&block)) {
            break why;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "it never failed");
    };
    assert!(
        why == "the Bluetooth device is gone" || why == "the Bluetooth device stopped taking sound",
        "{why}"
    );
    assert!(output.info().is_none(), "the line is given up");

    // Gone for good: nothing to start.
    fake.lock().unwrap().rate = None;
    assert!(output.start(44_100, 2, false).is_err());

    // Connected again: a new line is opened.
    {
        let mut fake = fake.lock().unwrap();
        fake.rate = Some(48_000);
        fake.cut = false;
        fake.heard.clear();
    }
    output.start(44_100, 2, false).unwrap();
    assert_eq!(output.info().unwrap().rate, 48_000);
    assert_eq!(fake.lock().unwrap().opens, 2);
}

#[test]
fn a_pause_that_ends_at_another_rate_goes_on_at_the_right_speed() {
    // With silence in the pause, by which the line is found to have gone.
    let (mut output, fake) = output_that(
        headphones(44_100),
        Duration::from_millis(5),
        Duration::from_secs(20),
    );
    output.set_attenuation(0).unwrap();
    output.start(44_100, 2, false).unwrap();
    output.write(Samples::S16(&ramp(100))).unwrap();
    heard(&fake, 400);
    output.pause().unwrap();
    // The device goes, and comes back at another rate, as the owner's
    // speaker does.
    fake.lock().unwrap().cut = true;
    std::thread::sleep(Duration::from_millis(50));
    {
        let mut fake = fake.lock().unwrap();
        fake.handed.clear();
        fake.rate = Some(22_050);
        fake.cut = false;
        fake.heard.clear();
    }
    output.resume().unwrap();
    assert_eq!(output.info().unwrap().rate, 22_050);
    // A tenth of a second of music, which is not silence.
    output.write(Samples::S16(&[1_000; 2 * 4_410])).unwrap();
    output.finish().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let heard = fake.lock().unwrap().heard.clone();
    let samples = heard.as_chunks::<2>().0.iter();
    let music = samples.filter(|b| i16::from_le_bytes(**b) > 500).count();
    assert!((music / 2).abs_diff(2_205) < 60, "{} frames", music / 2);
}

#[test]
fn a_line_let_go_of_is_opened_afresh() {
    let (mut output, fake) = output(headphones(44_100));
    output.set_attenuation(0).unwrap();
    output.start(44_100, 2, false).unwrap();
    output.release();
    assert!(output.info().is_none());
    output.start(44_100, 2, false).unwrap();
    assert_eq!(fake.lock().unwrap().opens, 2);
}

/// Waits until `count` samples at `level` have gone down the line.
fn heard_at(fake: &Arc<Mutex<Fake>>, level: i16, count: usize) {
    let start = Instant::now();
    loop {
        let got = fake.lock().unwrap().heard.clone();
        let at_level = got
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|b| i16::from_le_bytes(**b) == level)
            .count();
        if at_level >= count {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "{at_level} of {count} samples at {level} arrived"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// How many samples of silence lie between the two stretches of `level`
/// in what was heard, and how many came before the first.
fn silences(got: &[i16], level: i16) -> (usize, usize) {
    let first = got.iter().position(|s| *s == level).unwrap();
    let last = got.iter().rposition(|s| *s == level).unwrap();
    let between = got[first..last].iter().filter(|s| **s == 0).count();
    (first, between)
}

#[test]
fn a_pause_is_filled_with_silence_so_the_line_never_runs_dry() {
    // On the player a second of nothing sent lost the sound in the owner's
    // AirPods until they were connected again.
    let (mut output, fake) = output_that(
        headphones(48_000),
        Duration::from_millis(40),
        Duration::from_secs(20),
    );
    output.set_attenuation(0).unwrap();
    output.start(48_000, 2, false).unwrap();
    // Music that is there before the feeding has begun rightly goes first;
    // here the silence is let in ahead of it, to be counted.
    heard_at(&fake, 0, 20 * 96);
    let music = vec![1_000i16; 2 * 480];
    output.write(Samples::S16(&music)).unwrap();
    heard_at(&fake, 1_000, 2 * 480);
    output.pause().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    output.resume().unwrap();
    output.write(Samples::S16(&music)).unwrap();
    output.finish().unwrap();
    std::thread::sleep(Duration::from_millis(100));

    let got = heard(&fake, 4 * 480 * 2);
    let (before, between) = silences(&got, 1_000);
    // The line is brought 40 ms ahead before any music, and kept there
    // through the 300 ms: silence at the pace of time, a sample pair for
    // each 48,000th of a second.
    let ms = |samples: usize| samples / 96;
    assert!((20..=80).contains(&ms(before)), "{} ms before", ms(before));
    assert!(
        (200..=420).contains(&ms(between)),
        "{} ms of silence in a 300 ms pause",
        ms(between)
    );
    assert_eq!(got.iter().filter(|s| **s == 1_000).count(), 4 * 480);
    // And still after the track has ended.
    let then = fake.lock().unwrap().heard.len();
    std::thread::sleep(Duration::from_millis(100));
    assert!(fake.lock().unwrap().heard.len() > then, "silence goes on");
    assert!(fake.lock().unwrap().commands.is_empty());
    assert_eq!(fake.lock().unwrap().opens, 1);
}

#[test]
fn a_line_with_nothing_but_silence_for_long_is_closed_and_opened_again_for_sound() {
    let (mut output, fake) = output_that(
        headphones(48_000),
        Duration::from_millis(20),
        Duration::from_millis(150),
    );
    output.set_attenuation(0).unwrap();
    output.start(48_000, 2, false).unwrap();
    let music = vec![1_000i16; 2 * 480];
    output.write(Samples::S16(&music)).unwrap();
    heard_at(&fake, 1_000, 2 * 480);
    // A long pause: the line is closed, and the radio can rest.
    output.pause().unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let closed = fake.lock().unwrap().heard.len();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(fake.lock().unwrap().heard.len(), closed, "nothing more");
    // Playing on opens it again, by itself.
    output.resume().unwrap();
    output.write(Samples::S16(&music)).unwrap();
    output.finish().unwrap();
    assert_eq!(fake.lock().unwrap().opens, 2);
    // So does a new track after the end of the last and a long nothing.
    std::thread::sleep(Duration::from_millis(400));
    output.start(48_000, 2, false).unwrap();
    output.write(Samples::S16(&music)).unwrap();
    output.finish().unwrap();
    assert_eq!(fake.lock().unwrap().opens, 3);
    std::thread::sleep(Duration::from_millis(50));
    let heard = fake.lock().unwrap().heard.clone();
    let music_heard = heard
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|b| i16::from_le_bytes(**b) == 1_000)
        .count();
    assert_eq!(music_heard, 3 * 2 * 480);
}
