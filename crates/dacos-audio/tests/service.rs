//! The playback thread, on WAV files made here and an output that records.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_audio::{End, Output, Request, Samples, Service, Status, Volume};

fn wav(name: &str, seconds: f64) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dacos-service-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let rate = 8_000u32;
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

#[derive(Default)]
struct Seen {
    starts: u32,
    samples: u64,
    levels: Vec<u8>,
    pauses: u32,
    finishes: u32,
}

/// Takes `delay` to accept each block, as a card that is playing does.
struct Slow(Arc<Mutex<Seen>>, Duration);

impl Output for Slow {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        self.0.lock().unwrap().starts += 1;
        Ok(())
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        std::thread::sleep(self.1);
        self.0.lock().unwrap().samples += samples.len() as u64;
        Ok(())
    }

    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
        self.0.lock().unwrap().levels.push(attenuation);
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.0.lock().unwrap().pauses += 1;
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        self.0.lock().unwrap().finishes += 1;
        Ok(())
    }
}

fn service(delay_ms: u64, volume: Volume) -> (Service, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let for_output = seen.clone();
    let service = Service::spawn(
        move || Ok(Box::new(Slow(for_output, Duration::from_millis(delay_ms))) as Box<dyn Output>),
        volume,
    );
    (service, seen)
}

fn wait(service: &Service, what: &str, mut done: impl FnMut(&Status) -> bool) -> Status {
    let start = Instant::now();
    loop {
        let status = service.status();
        if done(&status) {
            return status;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "waited too long for {what}: {status:?}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_queue_plays_through_and_stops_at_its_end() {
    let queue = vec![wav("q1.wav", 0.3), wav("q2.wav", 0.2), wav("q3.wav", 0.1)];
    let (service, seen) = service(0, Volume::new(10, 20));
    assert!(!service.status().loaded, "nothing plays until asked");
    service.send(Request::Play {
        queue: queue.clone(),
        start: 0,
    });
    let mut played = Vec::new();
    wait(&service, "the queue to finish", |_| {
        played.extend(service.take_played());
        played.len() == 3
    });
    let status = wait(&service, "it to stop", |s| !s.loaded);
    assert!(!status.playing);
    assert_eq!(
        (status.index, status.queue_len),
        (2, 3),
        "it rests on the last track"
    );
    assert_eq!(
        played
            .iter()
            .map(|p| (p.index, p.end.clone()))
            .collect::<Vec<_>>(),
        [(0, End::Finished), (1, End::Finished), (2, End::Finished)]
    );
    assert_eq!(
        played
            .iter()
            .map(|p| (p.played_ms, p.length_ms))
            .collect::<Vec<_>>(),
        [(300, 300), (200, 200), (100, 100)]
    );
    assert_eq!(played[1].path, queue[1]);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.starts, 3);
    assert_eq!(
        seen.samples,
        2_400 + 1_600 + 800,
        "every sample of all three"
    );
    assert_eq!(
        seen.finishes, 1,
        "the card is let play out once, at the end"
    );
    assert_eq!(
        seen.levels,
        [120, 120, 120],
        "the level is set before every start"
    );
}

#[test]
fn pause_next_previous_and_volume() {
    let queue = vec![wav("s1.wav", 30.0), wav("s2.wav", 30.0)];
    // 1,152 samples a block at 8 kHz is 144 ms of sound, accepted in 5 ms.
    let (service, seen) = service(5, Volume::new(19, 20));
    service.send(Request::Play { queue, start: 0 });
    wait(&service, "it to start", |s| s.playing && s.position_ms > 0);

    service.send(Request::Toggle);
    let paused = wait(&service, "the pause", |s| s.loaded && !s.playing);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(
        service.status().position_ms,
        paused.position_ms,
        "nothing moves while paused"
    );
    service.send(Request::Toggle);
    wait(&service, "it to carry on", |s| {
        s.playing && s.position_ms > paused.position_ms
    });

    // Volume: three up under a ceiling of 20, then four down.
    service.send(Request::Volume(3));
    assert_eq!(
        wait(&service, "louder", |s| s.volume_step == 20).volume_ceiling,
        20
    );
    service.send(Request::Volume(-4));
    wait(&service, "quieter", |s| s.volume_step == 16);

    service.send(Request::Next);
    let second = wait(&service, "the second track", |s| s.index == 1 && s.playing);
    assert_eq!(second.length_ms, 30_000);
    // Next on the last track ends playing.
    // Previous early in a track goes back one; later in, it restarts.
    service.send(Request::Previous);
    wait(&service, "the first track again", |s| {
        s.index == 0 && s.playing
    });
    wait(&service, "it to get going", |s| s.position_ms > 3_500);
    service.send(Request::Previous);
    let restarted = wait(&service, "the restart", |s| {
        s.index == 0 && s.position_ms < 3_000
    });
    assert!(restarted.playing);

    drop(service);
    let seen = seen.lock().unwrap();
    assert!(
        seen.levels.iter().all(|&l| l >= 100),
        "never past the ceiling: {:?}",
        seen.levels
    );
    assert!(seen.levels.contains(&100) && seen.levels.contains(&108));
    assert_eq!(seen.finishes, 0);
}

#[test]
fn every_play_is_reported_with_how_it_ended() {
    let queue = vec![wav("r1.wav", 30.0), wav("r2.wav", 30.0)];
    let before = std::time::SystemTime::now();
    let (mut service, _seen) = service(5, Volume::new(5, 10));
    service.send(Request::Play {
        queue: queue.clone(),
        start: 0,
    });
    wait(&service, "it to get going", |s| s.position_ms > 3_500);

    // Previous, well into a track, starts it again. That is not an ending:
    // nothing is reported, and what was heard so far is kept.
    service.send(Request::Previous);
    wait(&service, "the restart", |s| {
        s.index == 0 && s.playing && s.position_ms < 3_000
    });
    wait(&service, "it to play on", |s| s.position_ms > 1_000);
    assert!(service.take_played().is_empty(), "a restart ends nothing");

    service.send(Request::Next);
    wait(&service, "the second track", |s| {
        s.index == 1 && s.playing && s.position_ms > 0
    });
    let played = service.take_played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!(
        (played[0].play, played[0].index, played[0].end.clone()),
        (1, 0, End::Skipped)
    );
    assert_eq!(played[0].path, queue[0]);
    assert!(
        played[0].played_ms >= 3_500 + 1_000,
        "both times through count: {} ms",
        played[0].played_ms
    );
    assert_eq!(played[0].length_ms, 30_000);
    assert!(played[0].started >= before && played[0].started <= std::time::SystemTime::now());

    // Something else is chosen: the track is replaced, not skipped, and it
    // is still counted to the queue it was played from.
    service.send(Request::Play {
        queue: vec![queue[0].clone()],
        start: 0,
    });
    wait(&service, "the new queue", |s| {
        s.plays == 2 && s.playing && s.position_ms > 0
    });
    let played = service.take_played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!(
        (played[0].play, played[0].index, played[0].end.clone()),
        (1, 1, End::Replaced)
    );
    assert!(played[0].started >= before);

    // Stopping reports what was playing.
    service.stop();
    let played = service.take_played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!(
        (played[0].play, played[0].index, played[0].end.clone()),
        (2, 0, End::Stopped)
    );
    assert!(played[0].played_ms > 0);
}

#[test]
fn unplayable_files_are_passed_over_and_reported() {
    let dir = std::env::temp_dir().join(format!("dacos-service-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let junk = dir.join("junk.flac");
    std::fs::write(&junk, b"not music").unwrap();
    let good = wav("after-junk.wav", 0.1);
    let (service, _seen) = service(0, Volume::new(5, 10));
    service.send(Request::Play {
        queue: vec![junk, good],
        start: 0,
    });
    let mut played = Vec::new();
    wait(&service, "both to be dealt with", |_| {
        played.extend(service.take_played());
        played.len() == 2
    });
    assert!(matches!(played[0].end, End::Failed(_)));
    assert_eq!((played[1].index, played[1].end.clone()), (1, End::Finished));
    assert!(
        service.status().error.is_some(),
        "the fault is there to show"
    );
}

#[test]
fn a_card_that_cannot_be_opened_is_an_error_not_a_hang() {
    let service = Service::spawn(
        || Err("the sound device is in use".into()),
        Volume::new(5, 10),
    );
    service.send(Request::Play {
        queue: vec![wav("no-card.wav", 0.1)],
        start: 0,
    });
    let status = wait(&service, "the error", |s| s.error.is_some());
    assert!(!status.loaded);
}
