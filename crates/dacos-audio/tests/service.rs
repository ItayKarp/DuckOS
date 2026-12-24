//! The playback thread, on WAV files made here and an output that records.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_audio::{
    End, Goes, Output, Request, Routed, Samples, Service, Status, Switch, Volume, volume,
};
use dacos_ui_model::{Balance, Edit, Order, PlayMode};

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
        move || {
            Ok(
                Box::new(Slow(for_output.clone(), Duration::from_millis(delay_ms)))
                    as Box<dyn Output>,
            )
        },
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
        up: 0,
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
    assert_eq!(
        seen.starts, 1,
        "tracks of one kind follow with no new start"
    );
    assert_eq!(
        seen.samples,
        2_400 + 1_600 + 800,
        "every sample of all three"
    );
    assert_eq!(
        seen.finishes, 1,
        "the card is let play out once, at the end"
    );
    assert_eq!(seen.levels, [120], "the level is set before every start");
}

#[test]
fn pause_next_previous_and_volume() {
    let queue = vec![wav("s1.wav", 30.0), wav("s2.wav", 30.0)];
    // 1,152 samples a block at 8 kHz is 144 ms of sound, accepted in 5 ms.
    let (service, seen) = service(5, Volume::new(19, 20));
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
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

    // A limit put lower while it plays brings the level down, and holds for
    // the keys and for a bar. The ceiling it began with stays the highest.
    service.send(Request::VolumeLimit(12));
    wait(&service, "the limit", |s| {
        (s.volume_step, s.volume_ceiling) == (12, 12)
    });
    service.send(Request::Volume(9));
    service.send(Request::VolumeTo(90));
    service.send(Request::VolumeLimit(100));
    let lifted = wait(&service, "the limit to go", |s| s.volume_ceiling == 20);
    assert_eq!(lifted.volume_step, 12);
    assert!(lifted.playing, "the music went on");

    service.send(Request::Next);
    // Its length is known once it is open, which is after it is shown.
    let second = wait(&service, "the second track", |s| {
        s.index == 1 && s.playing && s.length_ms > 0
    });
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

/// Bluetooth headphones: `start` fails, and is counted, until they are ready.
struct Headphones {
    sound: Slow,
    ready: Arc<AtomicBool>,
    tries: Arc<AtomicU32>,
}

impl Output for Headphones {
    fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
        self.tries.fetch_add(1, Ordering::SeqCst);
        if !self.ready.load(Ordering::SeqCst) {
            return Err("not ready".into());
        }
        self.sound.start(rate, channels, wide)
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        self.sound.write(samples)
    }

    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
        self.sound.set_attenuation(attenuation)
    }

    fn pause(&mut self) -> Result<(), String> {
        self.sound.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.sound.resume()
    }

    fn finish(&mut self) -> Result<(), String> {
        self.sound.finish()
    }
}

#[test]
fn each_output_keeps_its_own_volume() {
    let sockets = Arc::new(Mutex::new(Seen::default()));
    let headphones = Arc::new(Mutex::new(Seen::default()));
    let (ready, tries) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicU32::new(0)),
    );
    let switch = Arc::new(Switch::default());
    let (main, other) = (sockets.clone(), Arc::clone(&headphones));
    let (is_ready, tried, way) = (ready.clone(), tries.clone(), switch.clone());
    let block = Duration::from_millis(60);
    let service = Service::spawn_routed(
        move || {
            Ok(Box::new(Routed::new(
                Box::new(Slow(main.clone(), block)),
                Box::new(Headphones {
                    sound: Slow(other.clone(), block),
                    ready: is_ready.clone(),
                    tries: tried.clone(),
                }),
                way.clone(),
            )) as Box<dyn Output>)
        },
        Volume::new(50, 100),
        Volume::new(20, 100),
        switch.clone(),
    );
    let step = |what: &str, step: u8| wait(&service, what, |s| s.volume_step == step);

    // With nothing playing, the one that would be heard.
    assert_eq!(service.status().volume_step, 50);
    switch.set(Goes::Other);
    step("the headphones'", 20);
    service.send(Request::Volume(4));
    assert_eq!(step("louder", 24).levels, (50, Some(24)));
    switch.set(Goes::Main);
    step("the sockets'", 50);

    // Connected during a song: the sockets go on at their own level, and
    // have the keys, until the headphones take the sound.
    service.send(Request::Play {
        queue: vec![wav("two.wav", 600.0)],
        start: 0,
        up: 0,
    });
    wait(&service, "it to start", |s| s.position_ms > 0);
    switch.set(Goes::Other);
    let start = Instant::now();
    while tries.load(Ordering::SeqCst) == 0 {
        assert!(start.elapsed() < Duration::from_secs(10), "they are tried");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(service.status().volume_step, 50);
    service.send(Request::Volume(1));
    step("the sockets' louder", 51);
    ready.store(true, Ordering::SeqCst);
    assert_eq!(step("the headphones to take it", 24).levels, (51, Some(24)));
    service.send(Request::VolumeTo(30));
    step("a bar", 30);

    // Gone: the song is paused, and what is shown is what it would go on at.
    switch.set(Goes::Main);
    let gone = step("the sockets' again", 51);
    assert_eq!(gone.levels, (51, Some(30)));
    // A limit is for both.
    service.send(Request::VolumeLimit(25));
    assert_eq!(step("the limit", 25).levels, (25, Some(25)));

    drop(service);
    let given = |seen: &Mutex<Seen>| {
        let mut levels = seen.lock().unwrap().levels.clone();
        levels.dedup();
        levels
    };
    let steps = |steps: &[u8]| {
        steps
            .iter()
            .map(|&s| volume::attenuation(s))
            .collect::<Vec<_>>()
    };
    assert_eq!(given(&sockets), steps(&[50, 51, 25]));
    assert_eq!(given(&headphones), steps(&[24, 30, 25]));
}

/// Notes the balance it has each time a level is set.
struct Sides(Arc<Mutex<Vec<(i8, u8)>>>, Balance);

impl Output for Sides {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        Ok(())
    }
    fn write(&mut self, _samples: Samples<'_>) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(5));
        Ok(())
    }
    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
        let mut seen = self.0.lock().unwrap();
        seen.push((self.1.at(), attenuation));
        Ok(())
    }
    fn set_balance(&mut self, balance: Balance) {
        self.1 = balance;
    }
    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn both_outputs_have_the_balance_from_the_first_sound_on() {
    let (sockets, bluetooth) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
    let (main, other) = (sockets.clone(), bluetooth.clone());
    let switch = Arc::new(Switch::default());
    let way = switch.clone();
    let service = Service::spawn_routed(
        move || {
            Ok(Box::new(Routed::new(
                Box::new(Sides(main.clone(), Balance::default())),
                Box::new(Sides(other.clone(), Balance::default())),
                way.clone(),
            )) as Box<dyn Output>)
        },
        Volume::new(100, 100),
        Volume::new(100, 100),
        switch,
    );
    service.send(Request::Balance(Balance::new(-4)));
    service.send(Request::Play {
        queue: vec![wav("balance.wav", 600.0)],
        start: 0,
        up: 0,
    });
    wait(&service, "it to start", |s| s.position_ms > 0);
    // Another while it plays: it plays on, and the volume is as it was.
    service.send(Request::Balance(Balance::new(2)));
    let has = |seen: &Mutex<Vec<(i8, u8)>>| seen.lock().unwrap().last() == Some(&(2, 0));
    let start = Instant::now();
    while !has(&sockets) || !has(&bluetooth) {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(service.status().playing);
    for seen in [sockets, bluetooth] {
        assert_eq!(*seen.lock().unwrap(), [(-4, 0), (2, 0)]);
    }
}

#[test]
fn every_play_is_reported_with_how_it_ended() {
    let queue = vec![wav("r1.wav", 30.0), wav("r2.wav", 30.0)];
    let before = std::time::SystemTime::now();
    let (mut service, _seen) = service(5, Volume::new(5, 10));
    service.send(Request::Play {
        queue: queue.clone(),
        start: 0,
        up: 0,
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
        up: 0,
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
        up: 0,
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

/// An output that takes nothing: the device is there but will not start.
struct Refuses;

impl Output for Refuses {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        Err("the sound device will not start".into())
    }

    fn write(&mut self, _samples: Samples<'_>) -> Result<(), String> {
        Err("not started".into())
    }

    fn set_attenuation(&mut self, _attenuation: u8) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn sound_that_will_not_start_fails_one_track_and_not_the_queue() {
    // On the player, 2026-12-19, a device that would not open failed every
    // track of the queue at once, 153 of them in a minute.
    let service = Service::spawn(
        || Ok(Box::new(Refuses) as Box<dyn Output>),
        Volume::new(5, 10),
    );
    let queue: Vec<PathBuf> = (0..4)
        .map(|n| wav(&format!("refused-{n}.wav"), 0.1))
        .collect();
    service.send(Request::Play {
        queue: queue.clone(),
        start: 1,
        up: 0,
    });
    let status = wait(&service, "the error", |s| s.error.is_some());
    assert!(!status.loaded);
    assert_eq!(status.index, 1, "it stays at the track that was asked for");
    std::thread::sleep(Duration::from_millis(50));
    let played = service.take_played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!(played[0].index, 1);
    assert_eq!(
        played[0].end,
        End::Failed("the sound device will not start".into())
    );
}

/// Takes sound until it has had `after` blocks, then fails.
struct Breaks {
    after: u32,
}

impl Output for Breaks {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        Ok(())
    }

    fn write(&mut self, _samples: Samples<'_>) -> Result<(), String> {
        if self.after == 0 {
            return Err("the headphones went away".into());
        }
        self.after -= 1;
        Ok(())
    }

    fn set_attenuation(&mut self, _attenuation: u8) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn sound_that_stops_being_taken_stops_playing_there() {
    let service = Service::spawn(
        || Ok(Box::new(Breaks { after: 1 }) as Box<dyn Output>),
        Volume::new(5, 10),
    );
    let queue: Vec<PathBuf> = (0..3)
        .map(|n| wav(&format!("breaks-{n}.wav"), 0.5))
        .collect();
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    let status = wait(&service, "the error", |s| s.error.is_some());
    assert!(!status.loaded, "nothing goes on playing");
    assert_eq!(status.index, 0, "and the next track is not started");
    std::thread::sleep(Duration::from_millis(50));
    let played = service.take_played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!(
        played[0].end,
        End::Failed("the headphones went away".into())
    );
}

#[test]
fn files_that_cannot_be_read_are_passed_over_only_so_far() {
    let dir = std::env::temp_dir().join(format!("dacos-service-junk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut queue = Vec::new();
    for n in 0..8 {
        let junk = dir.join(format!("junk-{n}.flac"));
        std::fs::write(&junk, b"not music").unwrap();
        queue.push(junk);
    }
    queue.push(wav("after-much-junk.wav", 0.1));
    let (service, seen) = service(0, Volume::new(5, 10));
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    wait(&service, "the error", |s| s.error.is_some());
    std::thread::sleep(Duration::from_millis(50));
    let played = service.take_played();
    assert_eq!(played.len(), 5, "{played:?}");
    assert!(played.iter().all(|p| matches!(p.end, End::Failed(_))));
    assert!(!service.status().loaded);
    assert_eq!(seen.lock().unwrap().starts, 0);
}

#[test]
fn a_card_that_would_not_open_is_tried_again_at_the_next_play() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let for_output = seen.clone();
    let mut tries = 0;
    let service = Service::spawn(
        move || {
            tries += 1;
            if tries == 1 {
                return Err("the sound device is in use".into());
            }
            Ok(Box::new(Slow(for_output.clone(), Duration::ZERO)) as Box<dyn Output>)
        },
        Volume::new(5, 10),
    );
    let track = wav("second-try.wav", 0.1);
    service.send(Request::Play {
        queue: vec![track.clone(), track.clone()],
        start: 0,
        up: 0,
    });
    wait(&service, "the error", |s| s.error.is_some());
    std::thread::sleep(Duration::from_millis(50));
    let played = service.take_played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!(
        played[0].end,
        End::Failed("the sound device is in use".into())
    );

    service.send(Request::Play {
        queue: vec![track],
        start: 0,
        up: 0,
    });
    let mut played = Vec::new();
    wait(&service, "the track to play", |_| {
        played.extend(service.take_played());
        !played.is_empty()
    });
    assert_eq!(played[0].end, End::Finished);
    assert_eq!(seen.lock().unwrap().starts, 1);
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
        up: 0,
    });
    let status = wait(&service, "the error", |s| s.error.is_some());
    assert!(!status.loaded);
}

#[test]
fn volume_steps_that_wait_are_taken_together_and_in_order() {
    // The card takes 150 ms over a block, so what is asked meanwhile waits.
    let (service, seen) = service(150, Volume::new(10, 100));
    service.send(Request::Play {
        queue: vec![wav("v1.wav", 30.0)],
        start: 0,
        up: 0,
    });
    wait(&service, "it to start", |s| s.playing && s.position_ms > 0);
    for _ in 0..30 {
        service.send(Request::Volume(1));
    }
    wait(&service, "thirty louder", |s| s.volume_step == 40);
    let set = seen.lock().unwrap().levels.len();
    assert!(set <= 4, "the start and a change or two, not thirty: {set}");

    // Up to the end and back is not the same as the difference: steps the
    // other way, and anything else asked between them, keep their place.
    for steps in [70, -5] {
        service.send(Request::Volume(steps));
    }
    service.send(Request::Toggle);
    service.send(Request::Volume(-5));
    let status = wait(&service, "a pause and the last steps", |s| {
        s.volume_step == 90
    });
    assert!(status.loaded && !status.playing);
}

#[test]
fn a_held_volume_key_leaves_the_playing_thread_its_time() {
    /// Takes 1 ms over a block and 20 ms over a change of level.
    struct SlowLevel(Arc<Mutex<Seen>>);
    impl Output for SlowLevel {
        fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
            Ok(())
        }
        fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
            std::thread::sleep(Duration::from_millis(1));
            self.0.lock().unwrap().samples += samples.len() as u64;
            Ok(())
        }
        fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
            std::thread::sleep(Duration::from_millis(20));
            self.0.lock().unwrap().levels.push(attenuation);
            Ok(())
        }
        fn pause(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn resume(&mut self) -> Result<(), String> {
            Ok(())
        }
        fn finish(&mut self) -> Result<(), String> {
            Ok(())
        }
    }
    let seen = Arc::new(Mutex::new(Seen::default()));
    let its = seen.clone();
    let service = Service::spawn(
        move || Ok(Box::new(SlowLevel(its.clone())) as Box<dyn Output>),
        Volume::new(10, 100),
    );
    service.send(Request::Play {
        queue: vec![wav("held.wav", 600.0)],
        start: 0,
        up: 0,
    });
    wait(&service, "it to start", |s| s.position_ms > 0);
    let before = seen.lock().unwrap().levels.len();
    // A second of holding, a step every 25 ms.
    for _ in 0..40 {
        service.send(Request::Volume(1));
        std::thread::sleep(Duration::from_millis(25));
    }
    let during = seen.lock().unwrap().levels.len() - before;
    assert!((2..=8).contains(&during), "{during} changes of forty");
    // The scale shows every step at once, and the last one is always heard.
    wait(&service, "the steps", |s| s.volume_step == 50);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(
        seen.lock().unwrap().levels.last(),
        Some(&Volume::new(50, 100).attenuation())
    );
    // Paused, there is no music to hold up.
    service.send(Request::Toggle);
    wait(&service, "the pause", |s| !s.playing);
    service.send(Request::Volume(-10));
    wait(&service, "quieter", |s| s.volume_step == 40);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        seen.lock().unwrap().levels.last(),
        Some(&Volume::new(40, 100).attenuation())
    );
}

#[test]
fn the_last_track_can_be_played_again_once_it_has_ended() {
    // An album of one song, and the last of two.
    let one = vec![wav("a1.wav", 0.3)];
    let two = vec![wav("a2.wav", 0.2), wav("a3.wav", 0.3)];
    for queue in [one, two] {
        for again in [Request::Toggle, Request::Previous] {
            let (service, seen) = service(0, Volume::new(10, 20));
            let last = queue.len() - 1;
            let mut played = Vec::new();
            service.send(Request::Play {
                queue: queue.clone(),
                start: last,
                up: 0,
            });
            for times in 1..=3 {
                wait(&service, "the end", |s| {
                    played.extend(service.take_played());
                    played.len() == times && !s.loaded
                });
                service.send(again.clone());
            }
            wait(&service, "the last end", |s| {
                played.extend(service.take_played());
                played.len() == 4 && !s.loaded
            });
            assert!(
                played
                    .iter()
                    .all(|p| p.index == last && p.played_ms == 300 && p.end == End::Finished),
                "each is a whole playing of its own: {played:?}"
            );
            assert_eq!(seen.lock().unwrap().samples, 4 * 2_400);
        }
    }
    // With nothing ever chosen there is nothing to play.
    let (service, seen) = service(0, Volume::new(10, 20));
    service.send(Request::Toggle);
    service.send(Request::Previous);
    service.send(Request::Volume(1));
    let status = wait(&service, "the volume", |s| s.volume_step == 11);
    assert!(!status.loaded && status.error.is_none());
    assert_eq!(seen.lock().unwrap().starts, 0);
}

#[test]
fn loop_shuffle_and_loop_one_go_on_at_the_end() {
    let queue = vec![wav("m1.wav", 0.2), wav("m2.wav", 0.2), wav("m3.wav", 0.2)];
    for mode in [PlayMode::Loop, PlayMode::Shuffle, PlayMode::LoopOne] {
        let (service, seen) = service(1, Volume::new(10, 20));
        service.send(Request::Mode(mode));
        service.send(Request::Play {
            queue: queue.clone(),
            start: 1,
            up: 0,
        });
        let mut played = Vec::new();
        wait(&service, "seven plays", |_| {
            played.extend(service.take_played());
            played.len() >= 7
        });
        assert!(played.iter().all(|p| p.end == End::Finished));
        assert!(
            played
                .iter()
                .all(|p| p.shuffled == (mode == PlayMode::Shuffle))
        );
        let order: Vec<usize> = played.iter().take(6).map(|p| p.index).collect();
        match mode {
            PlayMode::Loop => assert_eq!(order, [1, 2, 0, 1, 2, 0]),
            PlayMode::LoopOne => assert_eq!(order, [1; 6]),
            _ => {
                assert_eq!(order[0], 1);
                for round in [&order[..3], &order[3..]] {
                    let mut round = round.to_vec();
                    round.sort_unstable();
                    assert_eq!(round, [0, 1, 2]);
                }
            }
        }
        assert_eq!(seen.lock().unwrap().finishes, 0, "it never plays out");

        // Back in order, it stops at the end of the list.
        service.send(Request::Mode(PlayMode::InOrder));
        let rests = wait(&service, "the end", |s| !s.loaded);
        assert_eq!(rests.index, 2);
    }
}

#[test]
fn a_loop_of_files_that_cannot_be_played_ends() {
    use dacos_ui_model::PlayMode;
    let queue: Vec<PathBuf> = (0..2)
        .map(|i| {
            let path = wav(&format!("bad{i}.wav"), 0.1);
            std::fs::write(&path, b"not music").unwrap();
            path
        })
        .collect();
    for mode in [PlayMode::Loop, PlayMode::Shuffle, PlayMode::LoopOne] {
        let (service, _) = service(0, Volume::new(10, 20));
        service.send(Request::Mode(mode));
        service.send(Request::Play {
            queue: queue.clone(),
            start: 0,
            up: 0,
        });
        wait(&service, "it to give up", |s| {
            s.plays == 1 && !s.loaded && s.error.is_some()
        });
        std::thread::sleep(Duration::from_millis(50));
        let tries = service.take_played().len();
        assert!((1..=5).contains(&tries), "{tries} tries");
    }
}

/// Takes `starting` to start a track, as Bluetooth headphones that do not
/// answer do, and then plays like [`Slow`].
struct SlowToStart(Slow, Duration);

impl Output for SlowToStart {
    fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
        self.0.start(rate, channels, wide)?;
        std::thread::sleep(self.1);
        Ok(())
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        self.0.write(samples)
    }

    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
        self.0.set_attenuation(attenuation)
    }

    fn pause(&mut self) -> Result<(), String> {
        self.0.pause()
    }

    fn resume(&mut self) -> Result<(), String> {
        self.0.resume()
    }

    fn finish(&mut self) -> Result<(), String> {
        self.0.finish()
    }
}

fn slow_to_start(starting_ms: u64) -> (Service, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let for_output = seen.clone();
    let service = Service::spawn(
        move || {
            Ok(Box::new(SlowToStart(
                Slow(for_output.clone(), Duration::from_millis(5)),
                Duration::from_millis(starting_ms),
            )) as Box<dyn Output>)
        },
        Volume::new(5, 10),
    );
    (service, seen)
}

/// Asks for a queue of eight from its start, and returns once the output is
/// busy starting the first.
fn starting(service: &Service, seen: &Arc<Mutex<Seen>>) {
    let queue: Vec<PathBuf> = (0..8)
        .map(|n| wav(&format!("slow-{n}.wav"), 30.0))
        .collect();
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    let asked = Instant::now();
    while seen.lock().unwrap().starts == 0 {
        assert!(asked.elapsed() < Duration::from_secs(5), "never started");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn quitting_does_not_wait_for_what_was_asked_before_it() {
    // On the player, 2026-12-19, Bluetooth that did not answer held every
    // skip for ten seconds, and the end of the program behind them all.
    let (mut service, seen) = slow_to_start(250);
    starting(&service, &seen);
    for _ in 0..5 {
        service.send(Request::Next);
    }
    let asked = Instant::now();
    service.stop();
    let took = asked.elapsed();
    assert!(
        took < Duration::from_millis(600),
        "one start at most: {took:?}"
    );
    assert_eq!(seen.lock().unwrap().starts, 1);
}

#[test]
fn skips_that_wait_are_one_jump() {
    let (service, seen) = slow_to_start(150);
    starting(&service, &seen);
    for _ in 0..4 {
        service.send(Request::Next);
    }
    service.send(Request::Previous);
    // What is shown meanwhile is never a queue that has come to its end.
    let status = wait(&service, "the fourth track", |s| {
        assert!(s.loaded || s.plays == 0, "{s:?}");
        s.index == 3 && s.position_ms > 0
    });
    assert!(status.playing);
    assert_eq!(seen.lock().unwrap().starts, 2, "the first and the last");
    // Only what was begun is reported.
    let played = service.take_played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!((played[0].index, played[0].end.clone()), (0, End::Skipped));

    // A pause asked for after a skip is a pause of the track skipped to.
    service.send(Request::Next);
    service.send(Request::Toggle);
    let status = wait(&service, "the pause", |s| {
        s.index == 4 && s.loaded && !s.playing
    });
    assert!(status.position_ms < 1_000);
    // Past the end there is nothing left to play.
    for _ in 0..9 {
        service.send(Request::Next);
    }
    let status = wait(&service, "the end", |s| !s.loaded);
    assert_eq!(status.index, 7);
}

#[test]
fn a_step_goes_to_a_neighbour_from_anywhere_or_does_nothing() {
    let queue = vec![wav("step1.wav", 30.0), wav("step2.wav", 30.0)];
    let (service, _seen) = service(5, Volume::new(5, 10));
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    wait(&service, "it to get going", |s| s.position_ms > 0);
    service.send(Request::Step(true));
    // Well into it, a step back is still to the one before.
    let far = wait(&service, "the second", |s| {
        s.index == 1 && s.position_ms > 3_500
    });
    // There is none after it: it plays on.
    service.send(Request::Step(true));
    let on = wait(&service, "it to play on", |s| {
        s.position_ms > far.position_ms + 1_000
    });
    assert!(on.playing && on.index == 1);
    service.send(Request::Step(false));
    wait(&service, "the first", |s| {
        s.index == 0 && s.playing && s.position_ms > 0
    });
    let ends: Vec<_> = service
        .take_played()
        .into_iter()
        .map(|p| (p.index, p.end))
        .collect();
    assert_eq!(ends, [(0, End::Skipped), (1, End::Skipped)]);

    // At rest after the end of the queue it goes back too, and plays.
    service.send(Request::Next);
    service.send(Request::Next);
    wait(&service, "the end", |s| !s.loaded && s.index == 1);
    service.send(Request::Step(false));
    wait(&service, "the first again", |s| {
        s.index == 0 && s.playing && s.position_ms > 0
    });
}

#[test]
fn an_output_that_does_not_answer_is_left_behind_and_the_play_still_counts() {
    /// Plays a little, and then takes a block and never returns, as far as
    /// the test is concerned.
    struct Sticks(Slow, u32);

    impl Output for Sticks {
        fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
            self.0.start(rate, channels, wide)
        }
        fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
            if self.1 == 0 {
                std::thread::sleep(Duration::from_secs(60));
            }
            self.1 -= 1;
            self.0.write(samples)
        }
        fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
            self.0.set_attenuation(attenuation)
        }
        fn pause(&mut self) -> Result<(), String> {
            self.0.pause()
        }
        fn resume(&mut self) -> Result<(), String> {
            self.0.resume()
        }
        fn finish(&mut self) -> Result<(), String> {
            self.0.finish()
        }
    }

    let seen = Arc::new(Mutex::new(Seen::default()));
    let mut service = Service::spawn(
        move || {
            let slow = Slow(seen.clone(), Duration::from_millis(1));
            Ok(Box::new(Sticks(slow, 10)) as Box<dyn Output>)
        },
        Volume::new(5, 10),
    );
    let song = wav("sticks.wav", 30.0);
    service.send(Request::Play {
        queue: vec![song.clone()],
        start: 0,
        up: 0,
    });
    let mut heard = 0;
    wait(&service, "it to stick", |s| {
        let stuck = s.position_ms > 0 && s.position_ms == heard;
        heard = s.position_ms;
        std::thread::sleep(Duration::from_millis(50));
        stuck
    });
    let asked = Instant::now();
    service.stop();
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
    let played = service.take_played();
    assert_eq!(played.len(), 1, "{played:?}");
    assert_eq!(played[0].path, song);
    assert_eq!(
        (played[0].played_ms, played[0].end.clone()),
        (heard, End::Stopped)
    );
}

#[test]
fn a_queue_from_before_waits_where_it_was_and_goes_on_from_there() {
    let (service, seen) = service(1, Volume::new(20, 40));
    let queue: Vec<PathBuf> = (0..3)
        .map(|n| wav(&format!("before-{n}.wav"), 10.0))
        .collect();
    service.send(Request::Resume {
        queue: queue.clone(),
        start: 1,
        order: Vec::new(),
        position_ms: 7_000,
        next: 0,
        extra: false,
    });
    let status = wait(&service, "it to be taken up", |s| s.plays == 1);
    assert!(status.loaded && !status.playing);
    assert_eq!((status.index, status.position_ms), (1, 7_000));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(seen.lock().unwrap().starts, 0, "no sound device is opened");

    service.send(Request::Toggle);
    wait(&service, "the next song", |s| s.index == 2);
    let played = service.take_played();
    assert_eq!(played.len(), 1);
    assert_eq!((played[0].index, &played[0].end), (1, &End::Finished));
    // What was heard now: not the seven seconds before. The place is a
    // block's beginning, so it is a little before where it was.
    let heard = played[0].played_ms;
    assert!((2_900..3_400).contains(&heard), "{heard} ms");
    // The one after it plays from its own start.
    let status = wait(&service, "it to play", |s| s.position_ms > 0);
    assert!(status.position_ms < 3_000, "{status:?}");

    // A place the file does not have: from its start.
    service.send(Request::Resume {
        queue,
        start: 0,
        order: Vec::new(),
        position_ms: 60_000,
        next: 0,
        extra: false,
    });
    service.send(Request::Toggle);
    let status = wait(&service, "it to play", |s| s.plays == 2 && s.length_ms > 0);
    assert!(status.playing && status.position_ms < 9_000, "{status:?}");
}

/// With `DACOS_MUSIC` a folder of real songs: each is sought in, and what is
/// decoded there is compared with the same place of the song decoded from
/// its start. `cargo test -p dacos-audio --test service -- --ignored --nocapture real_songs`
#[test]
#[ignore = "needs music"]
fn real_songs_are_sought_in() {
    use dacos_audio::decode::Decoder;

    fn folder(at: &std::path::Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(at).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folder(&path, found);
            } else if path
                .extension()
                .is_some_and(|e| e == "flac" || e == "mp3" || e == "m4a")
                && !path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("._")
            {
                found.push(path);
            }
        }
    }
    let mut songs = Vec::new();
    folder(
        std::env::var("DACOS_MUSIC").expect("DACOS_MUSIC").as_ref(),
        &mut songs,
    );
    let mut worst = 0;
    for song in &songs {
        let mut decoder = Decoder::open(song).unwrap();
        let length = (decoder.format().seconds().unwrap() * 1000.0) as u32;
        for part in [1, 5, 9] {
            let asked = length / 10 * part;
            let started = Instant::now();
            let mut decoder = Decoder::open(song).unwrap();
            let there = decoder.seek(asked).unwrap();
            let took = started.elapsed();
            assert!(decoder.next_block().unwrap().is_some(), "{song:?}");
            let off = there.abs_diff(asked);
            worst = worst.max(off);
            if off > 200 || took > Duration::from_millis(100) {
                println!("{song:?}: asked {asked}, at {there}, {took:?}");
            }
        }
        // From halfway, as much is left as there should be.
        let there = decoder.seek(length / 2).unwrap();
        let format = decoder.format();
        let mut left = 0u64;
        while let Some(block) = decoder.next_block().unwrap() {
            left += block.len() as u64 / u64::from(format.channels);
        }
        let left = (left * 1000 / u64::from(format.rate)) as u32;
        let wrong = (there + left).abs_diff(length);
        if wrong > 300 {
            println!("{song:?}: {wrong} ms between where it says it is and where it is");
        }
    }
    println!("{} songs, at most {worst} ms beside", songs.len());
}

/// What an output was given from its last start on.
#[derive(Default)]
struct Given {
    starts: u32,
    first: Option<i16>,
    muted: bool,
}

/// Keeps the first sample after each start: in the files made here, that says
/// where in the song it is.
struct Listens(Arc<Mutex<Given>>);

impl Output for Listens {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        let mut given = self.0.lock().unwrap();
        (given.starts, given.first, given.muted) = (given.starts + 1, None, false);
        Ok(())
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(4));
        let mut given = self.0.lock().unwrap();
        assert!(!given.muted, "nothing is played into a pause");
        if let Samples::S16(samples) = samples {
            given.first = given.first.or(samples.first().copied());
        }
        Ok(())
    }

    fn set_attenuation(&mut self, _attenuation: u8) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.0.lock().unwrap().muted = true;
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        self.0.lock().unwrap().muted = false;
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}

fn listening() -> (Service, Arc<Mutex<Given>>) {
    let given = Arc::new(Mutex::new(Given::default()));
    let for_output = given.clone();
    let service = Service::spawn(
        move || Ok(Box::new(Listens(for_output.clone())) as Box<dyn Output>),
        Volume::new(20, 40),
    );
    (service, given)
}

fn seek(index: usize, position_ms: u32) -> Request {
    Request::Seek {
        play: 1,
        index,
        position_ms,
    }
}

/// The place a song is at when it is heard from there on, in ms, as far as
/// a sample can say: it comes round every 8,192 ms.
fn place(first: i16) -> u32 {
    u32::from(first as u16) / 8
}

#[test]
fn a_place_in_a_song_is_gone_to_and_the_song_goes_on_from_there() {
    let (service, given) = listening();
    let queue = vec![wav("place-1.wav", 60.0), wav("place-2.wav", 60.0)];
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    wait(&service, "it to play", |s| s.position_ms > 300);

    // Forwards and back, and to its very beginning. What is heard there is
    // what the status says.
    for (count, to) in [(1, 40_000), (2, 12_345), (3, 0)] {
        service.send(seek(0, to));
        let status = wait(&service, "the place", |s| {
            // The place is told a moment before the sound begins there.
            let given = given.lock().unwrap();
            s.seeks == count && given.starts > count as u32 && given.first.is_some()
        });
        let there = status.position_ms;
        assert!(
            (to.saturating_sub(200)..to + 1_500).contains(&there),
            "{status:?}"
        );
        assert!(status.playing && status.index == 0 && status.length_ms == 60_000);
        let given = given.lock().unwrap();
        assert_eq!(given.starts, 1 + count as u32);
        let first = place(given.first.unwrap());
        let asked = to % 8_192;
        assert!(first.abs_diff(asked) <= 160, "heard {first}, asked {asked}");
    }
    assert!(service.take_played().is_empty(), "the song was never left");

    // Only what was heard counts, not what was passed over.
    service.send(seek(0, 50_000));
    let status = wait(&service, "the place", |s| s.position_ms > 50_500);
    assert!(status.playing);
    service.send(Request::Next);
    let mut played = Vec::new();
    wait(&service, "the next song", |s| {
        played.extend(service.take_played());
        s.index == 1 && !played.is_empty()
    });
    assert_eq!((played.len(), &played[0].end), (1, &End::Skipped));
    assert!(
        (800..20_000).contains(&played[0].played_ms),
        "{} ms",
        played[0].played_ms
    );
}

#[test]
fn a_paused_song_waits_at_the_place_it_was_sent_to() {
    let (service, given) = listening();
    let queue = vec![wav("still-1.wav", 30.0), wav("still-2.wav", 1.0)];
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    wait(&service, "it to play", |s| s.position_ms > 300);
    service.send(Request::Toggle);
    wait(&service, "the pause", |s| !s.playing);
    // Two in a row: the last one counts.
    service.send(seek(0, 5_000));
    service.send(seek(0, 20_000));
    let status = wait(&service, "the place", |s| s.seeks == 2);
    assert_eq!((status.loaded, status.playing), (true, false));
    assert_eq!((status.position_ms, status.length_ms), (20_000, 30_000));
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(service.status().position_ms, 20_000);
    assert_eq!(given.lock().unwrap().starts, 1, "it is quiet");
    service.send(Request::Toggle);
    let status = wait(&service, "it to go on", |s| {
        s.playing && given.lock().unwrap().starts == 2 && s.position_ms > 20_100
    });
    assert!(status.position_ms < 23_000);

    // Played to the end of the queue it rests there; the place it is sent
    // to is one to go on from, when somebody presses Play.
    service.send(Request::Next);
    wait(&service, "the end", |s| s.index == 1 && !s.loaded);
    service.send(seek(1, 400));
    let status = wait(&service, "the place", |s| s.seeks == 3);
    assert_eq!((status.loaded, status.playing), (true, false));
    assert_eq!(status.position_ms, 400);
    service.take_played();
    service.send(Request::Toggle);
    let mut played = Vec::new();
    wait(&service, "it to end again", |s| {
        played.extend(service.take_played());
        !s.loaded && !played.is_empty()
    });
    assert_eq!((played[0].index, &played[0].end), (1, &End::Finished));
    assert!(played[0].played_ms <= 800, "{}", played[0].played_ms);
}

#[test]
fn a_place_in_a_song_that_is_no_longer_on_is_nothing() {
    let (service, _given) = listening();
    let queue = vec![wav("gone-1.wav", 30.0), wav("gone-2.wav", 30.0)];
    service.send(Request::Play {
        queue: queue.clone(),
        start: 0,
        up: 0,
    });
    service.send(Request::Next);
    service.send(seek(0, 20_000));
    let status = wait(&service, "the request", |s| s.seeks == 1);
    assert_eq!(status.index, 1);
    assert!(status.position_ms < 5_000, "{status:?}");
    // Nor in another queue.
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    service.send(seek(0, 20_000));
    let status = wait(&service, "the request", |s| s.seeks == 2);
    assert!(status.position_ms < 5_000, "{status:?}");
}

#[test]
fn a_song_is_not_left_at_its_end_while_a_place_in_it_is_chosen() {
    let (service, given) = listening();
    let queue = vec![wav("stay-1.wav", 1.0), wav("stay-2.wav", 30.0)];
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    service.send(Request::Stay(true));
    let at_end = |s: &Status| s.position_ms == 1_000;
    wait(&service, "its end", at_end);
    std::thread::sleep(Duration::from_millis(150));
    let status = service.status();
    assert_eq!(
        (status.index, status.loaded, status.playing),
        (0, true, true)
    );
    assert!(service.take_played().is_empty());

    // Back into it: it plays from there, and ends as any song does.
    service.send(seek(0, 200));
    wait(&service, "the place", |s| s.seeks == 1);
    wait(&service, "its end once more", at_end);
    // Let go of there, the next one comes, from its start.
    service.send(Request::Stay(false));
    wait(&service, "the next song", |s| {
        s.index == 1 && s.position_ms > 300
    });
    let given = given.lock().unwrap();
    assert_eq!(given.starts, 3, "after its end it starts afresh");
    assert_eq!(given.first, Some(0));
    drop(given);
    let played = service.take_played();
    assert_eq!((played.len(), &played[0].end), (1, &End::Finished));
}

#[test]
fn a_track_of_the_queue_is_gone_to_and_the_order_stays() {
    let queue: Vec<_> = (0..4).map(|n| wav(&format!("go{n}.wav"), 60.0)).collect();
    let (service, _) = service(2, Volume::new(10, 20));
    let to = |play, index| Request::GoTo { play, index };
    service.send(to(0, 1));
    let status = wait(&service, "the request", |s| s.jumps == 1);
    assert!(!status.loaded, "there is no queue");

    service.send(Request::Play {
        queue: queue.clone(),
        start: 0,
        up: 0,
    });
    wait(&service, "the first", |s| s.position_ms > 0);
    // Also from a pause: whoever chooses a song wants to hear it.
    service.send(Request::Toggle);
    service.send(to(1, 2));
    let status = wait(&service, "the third", |s| s.jumps == 2 && s.position_ms > 0);
    assert_eq!((status.index, status.at, status.playing), (2, 2, true));

    // Shuffled, the place is still the queue's, and the order stays.
    service.send(Request::Mode(PlayMode::Shuffle));
    let order = wait(&service, "the order", |s| s.order[0] == 2 && s.at == 0).order;
    service.send(to(1, order[3]));
    let status = wait(&service, "the last", |s| s.jumps == 3);
    assert_eq!((status.index, status.at), (order[3], 3));
    assert_eq!(status.order, order);
    wait(&service, "it to play", |s| s.position_ms > 0);

    // For another queue, or no place in this one, it is nothing.
    service.send(to(2, 0));
    service.send(to(1, 9));
    let status = wait(&service, "the requests", |s| s.jumps == 5);
    assert_eq!(status.index, order[3]);

    // What it cut short was left for something else, not skipped.
    let played = service.take_played();
    let ends: Vec<_> = played.iter().map(|p| (p.index, p.end.clone())).collect();
    assert_eq!(ends, [(0, End::Replaced), (2, End::Replaced)]);
}

/// The request for an edit of a queue that is played in order, as `order`
/// says it is; which then says how it is after it.
fn edit(queue: &mut Vec<PathBuf>, order: &mut Order, edit: Edit, new: &[PathBuf]) -> Request {
    let made = order.edited(queue.len(), &edit).unwrap();
    order.rearrange(&made);
    let mut new = new.iter().cloned();
    let paths = made.before.iter();
    *queue = paths
        .map(|before| before.map_or_else(|| new.next().unwrap(), |at| queue[at].clone()))
        .collect();
    Request::Edit {
        queue: queue.clone(),
        new: made,
    }
}

/// A queue of `len` played in order from `start`, as the order of it.
fn in_order(len: usize, start: usize) -> Order {
    Order::seen(PlayMode::InOrder, (0..len).collect(), start, 0, false)
}

#[test]
fn the_queue_is_changed_while_the_song_that_is_on_plays_on() {
    let mut queue: Vec<_> = (0..3).map(|n| wav(&format!("ed{n}.wav"), 60.0)).collect();
    let extra = wav("ed-extra.wav", 60.0);
    let (service, seen) = service(2, Volume::new(10, 20));
    service.send(Request::Play {
        queue: queue.clone(),
        start: 1,
        up: 0,
    });
    let mut order = in_order(3, 1);
    let before = wait(&service, "it to play", |s| s.position_ms > 300);

    let tracks = vec![(9, 60_000)];
    let add = Edit::Add { at: 2, tracks };
    service.send(edit(
        &mut queue,
        &mut order,
        add,
        std::slice::from_ref(&extra),
    ));
    let first = Edit::Move {
        from: 3,
        to: 0,
        up: false,
    };
    service.send(edit(&mut queue, &mut order, first, &[]));
    service.send(edit(&mut queue, &mut order, Edit::Remove(1), &[]));
    let status = wait(&service, "the changes", |s| s.plays == 4);
    assert_eq!((status.index, status.queue_len), (1, 3));
    assert_eq!((&*status.order, status.next), (&[0, 1, 2][..], 1));
    assert!(queue[2].ends_with("ed-extra.wav") && queue[0].ends_with("ed2.wav"));
    assert!(
        status.position_ms >= before.position_ms,
        "it did not begin again"
    );
    assert!(status.playing);
    {
        let seen = seen.lock().unwrap();
        assert_eq!(
            (seen.starts, seen.pauses),
            (1, 0),
            "nothing was heard of it"
        );
    }
    assert!(service.take_played().is_empty(), "nor was it left");

    // Its play is told of in the queue as it is now. Up Next stays next.
    service.send(Request::Previous);
    let status = wait(&service, "the one before it", |s| {
        s.index == 0 && s.position_ms > 0
    });
    assert_eq!((&*status.order, status.next), (&[0, 2, 1][..], 1));
    let played = service.take_played();
    assert_eq!(played.len(), 1);
    assert_eq!((played[0].play, played[0].index), (4, 1));
    assert!(played[0].path.ends_with("ed1.wav"));

    // The song of Up Next is played once, and then it is gone.
    service.send(Request::Next);
    let status = wait(&service, "Up Next", |s| s.index == 2 && s.position_ms > 0);
    assert!(status.extra);
    service.send(Request::Next);
    let status = wait(&service, "the rest", |s| s.index == 1 && s.position_ms > 0);
    assert_eq!(
        (&*status.order, status.next, status.extra),
        (&[0, 1][..], 0, false)
    );
}

#[test]
fn a_song_added_after_the_end_waits_to_be_played() {
    let mut queue = vec![wav("end0.wav", 0.1)];
    let (service, _) = service(0, Volume::new(10, 20));
    service.send(Request::Play {
        queue: queue.clone(),
        start: 0,
        up: 0,
    });
    wait(&service, "the end", |s| s.plays == 1 && !s.loaded);
    let new = [wav("end1.wav", 0.2)];
    let tracks = vec![(9, 200)];
    let mut order = in_order(1, 0);
    let add = Edit::Add { at: 1, tracks };
    service.send(edit(&mut queue, &mut order, add, &new));
    let status = wait(&service, "the new one", |s| s.plays == 2);
    assert_eq!(
        (status.index, status.loaded, status.playing),
        (1, true, false)
    );
    service.send(Request::Toggle);
    let mut played = Vec::new();
    wait(&service, "it to be played", |_| {
        played.extend(service.take_played());
        played.len() == 2
    });
    assert_eq!((played[1].play, played[1].index), (2, 1));
    assert_eq!(
        (played[1].played_ms, played[1].end.clone()),
        (200, End::Finished)
    );
}

#[test]
fn it_fades_out_and_pauses_and_comes_back_as_it_was() {
    let queue = vec![wav("fade1.wav", 1.0), wav("fade2.wav", 60.0)];
    let (service, seen) = service(1, Volume::new(10, 20));
    service.send(Request::FadeOut(Some(500)));
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    wait(&service, "it to start", |s| s.playing && s.position_ms > 0);
    // Over the end of the first song into the second.
    service.send(Request::FadeOut(Some(3_000)));
    let quiet = wait(&service, "the pause", |s| s.loaded && !s.playing);
    assert_eq!(quiet.index, 1);
    // From some place in the first second it takes three.
    assert!(
        (2_000..3_600).contains(&quiet.position_ms),
        "paused at {} ms",
        quiet.position_ms
    );
    assert_eq!(seen.lock().unwrap().pauses, 1);
    // It is there to be played again, and not to be paused again.
    service.send(Request::Toggle);
    wait(&service, "it to go on", |s| {
        s.playing && s.position_ms > quiet.position_ms + 5_000
    });

    // Paused by hand on the way down, that is over.
    service.send(Request::FadeOut(Some(3_000)));
    service.send(Request::Toggle);
    let paused = wait(&service, "the pause", |s| !s.playing);
    service.send(Request::Toggle);
    wait(&service, "it to go on", |s| {
        s.playing && s.position_ms > paused.position_ms + 6_000
    });
    // And so it is when it is taken back.
    service.send(Request::FadeOut(Some(3_000)));
    service.send(Request::FadeOut(None));
    let on = service.status().position_ms;
    wait(&service, "it to go on", |s| {
        s.playing && s.position_ms > on + 6_000
    });
}

#[test]
fn it_stops_once_at_the_end_of_a_song_with_the_next_one_waiting() {
    let queue = vec![
        wav("stop1.wav", 0.5),
        wav("stop2.wav", 0.5),
        wav("stop3.wav", 0.5),
    ];
    let (service, seen) = service(1, Volume::new(10, 20));
    service.send(Request::Crossfade(2));
    service.send(Request::StopAfter(true));
    // Nothing was on: that has been carried out already.
    wait(&service, "the first stop", |s| s.stops == 1);
    service.send(Request::Play {
        queue,
        start: 0,
        up: 0,
    });
    service.send(Request::StopAfter(true));
    let stopped = wait(&service, "the stop", |s| s.stops == 2);
    assert!(stopped.loaded && !stopped.playing);
    assert_eq!((stopped.index, stopped.position_ms), (1, 0));
    // All of the song was heard, and nothing of the next one.
    assert_eq!(seen.lock().unwrap().samples, 4_000);
    assert_eq!(seen.lock().unwrap().finishes, 1);
    let played = service.take_played();
    assert_eq!(played.len(), 1);
    assert_eq!((played[0].played_ms, &played[0].end), (500, &End::Finished));
    // The next day the other two play through.
    service.send(Request::Toggle);
    let end = wait(&service, "the end", |s| !s.loaded);
    assert_eq!((end.index, end.stops), (2, 2));

    // After the last song there is none to wait. It rests as it always does.
    service.send(Request::Toggle);
    service.send(Request::StopAfter(true));
    let end = wait(&service, "the last end", |s| s.stops == 3);
    assert_eq!((end.index, end.loaded), (2, false));
}
