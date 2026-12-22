//! Tracks follow each other with nothing between them.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_audio::{Decoder, End, Output, Played, Request, Samples, Service, Volume};
use dacos_ui_model::PlayMode;

/// A mono WAV whose samples count up from 0, so that what was written can
/// be told apart and put in order.
fn wav(name: &str, rate: u32, seconds: f64) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dacos-gapless-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let frames = (f64::from(rate) * seconds) as u32;
    let mut file: Vec<u8> = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + frames * 2).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend((rate * 2).to_le_bytes());
    file.extend(2u16.to_le_bytes());
    file.extend(16u16.to_le_bytes());
    file.extend(b"data");
    file.extend((frames * 2).to_le_bytes());
    file.extend((0..frames).flat_map(|i| (i as i16).to_le_bytes()));
    std::fs::write(&path, file).unwrap();
    path
}

fn ramp(frames: usize) -> Vec<i16> {
    (0..frames).map(|i| i as i16).collect()
}

#[derive(Debug, Clone, PartialEq)]
enum Did {
    Start(u32),
    Write,
    Pause,
    Finish,
}

#[derive(Default)]
struct Heard {
    did: Vec<Did>,
    samples: Vec<i16>,
}

/// Records what it is told. With `real_time`, takes as long to take a block
/// as it would take to play.
struct Recorder {
    heard: Arc<Mutex<Heard>>,
    real_time: bool,
    rate: u32,
}

impl Output for Recorder {
    fn start(&mut self, rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        self.rate = rate;
        self.heard.lock().unwrap().did.push(Did::Start(rate));
        Ok(())
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        let Samples::S16(samples) = samples else {
            return Err("only 16 bits here".into());
        };
        if self.real_time {
            let s = samples.len() as f64 / f64::from(self.rate.max(1));
            std::thread::sleep(Duration::from_secs_f64(s));
        }
        let mut heard = self.heard.lock().unwrap();
        if heard.did.last() != Some(&Did::Write) {
            heard.did.push(Did::Write);
        }
        heard.samples.extend_from_slice(samples);
        Ok(())
    }

    fn set_attenuation(&mut self, _attenuation: u8) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.heard.lock().unwrap().did.push(Did::Pause);
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        self.heard.lock().unwrap().did.push(Did::Finish);
        Ok(())
    }
}

fn service(real_time: bool) -> (Service, Arc<Mutex<Heard>>) {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let for_output = heard.clone();
    let service = Service::spawn(
        move || {
            Ok(Box::new(Recorder {
                heard: for_output.clone(),
                real_time,
                rate: 0,
            }) as Box<dyn Output>)
        },
        Volume::new(10, 20),
    );
    (service, heard)
}

/// Waits for `n` tracks to have been played.
fn played(service: &Service, n: usize) -> Vec<Played> {
    let start = Instant::now();
    let mut played = Vec::new();
    while played.len() < n {
        played.extend(service.take_played());
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "waited too long: {played:?}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    played
}

fn ends(played: &[Played]) -> Vec<(usize, End)> {
    played.iter().map(|p| (p.index, p.end.clone())).collect()
}

#[test]
fn tracks_of_one_kind_follow_each_other_with_nothing_between() {
    let queue = vec![
        wav("one.wav", 8_000, 0.2),
        wav("two.wav", 8_000, 0.15),
        wav("three.wav", 8_000, 0.1),
    ];
    let (service, heard) = service(false);
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    let played = played(&service, 3);
    assert_eq!(
        ends(&played),
        [(0, End::Finished), (1, End::Finished), (2, End::Finished)]
    );
    let heard = heard.lock().unwrap();
    assert_eq!(
        heard.did,
        [Did::Start(8_000), Did::Write, Did::Finish],
        "one start, and the sound let play out only at the very end"
    );
    let all: Vec<i16> = [ramp(1_600), ramp(1_200), ramp(800)].concat();
    assert!(heard.samples == all, "every sample of each, in order");
}

#[test]
fn a_track_of_another_rate_starts_the_output_again() {
    let queue = vec![
        wav("slow.wav", 8_000, 0.1),
        wav("fast.wav", 16_000, 0.1),
        wav("fast-too.wav", 16_000, 0.1),
    ];
    let (service, heard) = service(false);
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    played(&service, 3);
    let heard = heard.lock().unwrap();
    assert_eq!(
        heard.did,
        [
            Did::Start(8_000),
            Did::Write,
            Did::Start(16_000),
            Did::Write,
            Did::Finish
        ]
    );
    let all: Vec<i16> = [ramp(800), ramp(1_600), ramp(1_600)].concat();
    assert!(heard.samples == all);
}

#[test]
fn the_next_track_is_opened_before_the_one_on_ends() {
    let first = wav("before.wav", 8_000, 0.6);
    let second = wav("after.wav", 8_000, 0.2);
    let (service, heard) = service(true);
    service.send(Request::Play {
        queue: vec![first, second.clone()],
        start: 0,
        up: 0,
    });
    let start = Instant::now();
    while service.status().position_ms == 0 {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(2));
    }
    // The first is shorter than the time ahead, so the second was opened
    // as it began. Gone from the disk now, it plays all the same.
    std::thread::sleep(Duration::from_millis(150));
    std::fs::remove_file(&second).unwrap();
    let played = played(&service, 2);
    assert_eq!(ends(&played), [(0, End::Finished), (1, End::Finished)]);
    assert_eq!(played[1].played_ms, 200);
    let heard = heard.lock().unwrap();
    assert_eq!(heard.did, [Did::Start(8_000), Did::Write, Did::Finish]);
}

#[test]
fn a_skip_or_a_new_queue_is_not_played_from_what_was_opened_ahead() {
    let queue = vec![
        wav("a.wav", 8_000, 0.6),
        wav("b.wav", 8_000, 0.3),
        wav("c.wav", 8_000, 0.3),
    ];
    let (service, heard) = service(true);
    service.send(Request::Play {
        queue: queue.clone(),
        start: 0,
        up: 0,
    });
    std::thread::sleep(Duration::from_millis(100));
    // Next takes the track opened ahead; it starts the output again, as
    // after any skip.
    service.send(Request::Next);
    std::thread::sleep(Duration::from_millis(100));
    // Another queue, from its second: what was opened ahead was for the
    // old one, and is let go.
    service.send(Request::Play {
        queue: vec![queue[2].clone(), queue[0].clone()],
        start: 1,
        up: 0,
    });
    let played = played(&service, 3);
    assert_eq!(
        ends(&played),
        [(0, End::Skipped), (1, End::Replaced), (1, End::Finished)]
    );
    assert_eq!(played[2].path, queue[0]);
    assert_eq!(played[2].played_ms, 600);
    let heard = heard.lock().unwrap();
    assert_eq!(
        heard
            .did
            .iter()
            .filter(|d| matches!(d, Did::Start(_)))
            .count(),
        3
    );
}

#[test]
fn one_track_looped_goes_round_with_no_break() {
    let (service, heard) = service(false);
    service.send(Request::Mode(PlayMode::LoopOne));
    service.send(Request::Play {
        queue: vec![wav("round.wav", 8_000, 0.1)],
        start: 0,
        up: 0,
    });
    let played = played(&service, 3);
    service.send(Request::Toggle);
    assert!(played.iter().take(3).all(|p| p.end == End::Finished));
    let heard = heard.lock().unwrap();
    assert_eq!(heard.did[..2], [Did::Start(8_000), Did::Write]);
    assert!(heard.samples[..2_400] == [ramp(800), ramp(800), ramp(800)].concat());
}

#[test]
fn an_mp3_is_as_long_as_what_was_put_into_it() {
    // A quarter of a second of a tone at 44.1 kHz, made with LAME, which
    // adds silence at both ends and notes how much in the file.
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/tone.mp3");
    let mut decoder = Decoder::open(&path).unwrap();
    assert_eq!(decoder.format().frames, Some(11_025));
    let mut frames = 0;
    let mut first = None;
    while let Some(block) = decoder.next_block().unwrap() {
        let Samples::S16(block) = block else {
            panic!("an MP3 is 16 bits here");
        };
        first.get_or_insert_with(|| block.iter().take(40).map(|s| s.unsigned_abs()).max());
        frames += block.len();
    }
    assert_eq!(frames, 11_025, "the encoder's silence is left out");
    // A sine from 0 at 440 Hz is well above silence within 40 samples.
    assert!(first.flatten().unwrap() > 1_000, "{first:?}");
}
