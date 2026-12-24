//! The end of a song under the beginning of the next one, and when not.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_audio::{End, Output, Played, Request, Samples, Service, Volume};
use dacos_ui_model::PlayMode;

const RATE: u32 = 8_000;

/// What a song is to be like: every sample of it is the same.
#[derive(Clone, Copy)]
struct Song {
    name: &'static str,
    sample: i32,
    seconds: f64,
    bits: u16,
    rate: u32,
    /// Album and number.
    on: Option<(&'static str, u32)>,
}

const SONG: Song = Song {
    name: "",
    sample: 0,
    seconds: 6.0,
    bits: 16,
    rate: RATE,
    on: None,
};

fn file(song: Song) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dacos-crossfade-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{}.wav", song.name));
    let bytes = usize::from(song.bits / 8);
    let frames = (song.seconds * f64::from(song.rate)) as usize;
    let data = song.sample.to_le_bytes()[..bytes].repeat(2 * frames);
    let frame = 2 * song.bits / 8;
    let mut body = b"WAVEfmt ".to_vec();
    body.extend(16u32.to_le_bytes());
    for part in [1u16, 2] {
        body.extend(part.to_le_bytes());
    }
    body.extend(song.rate.to_le_bytes());
    body.extend((song.rate * u32::from(frame)).to_le_bytes());
    body.extend(frame.to_le_bytes());
    body.extend(song.bits.to_le_bytes());
    if let Some((album, number)) = song.on {
        let mut info = b"INFO".to_vec();
        for (key, value) in [(b"IPRD", album.to_string()), (b"IPRT", number.to_string())] {
            let mut value = value.into_bytes();
            value.resize(value.len().next_multiple_of(2), 0);
            info.extend(key);
            info.extend((value.len() as u32).to_le_bytes());
            info.extend(value);
        }
        body.extend(b"LIST");
        body.extend((info.len() as u32).to_le_bytes());
        body.extend(info);
    }
    body.extend(b"data");
    body.extend((data.len() as u32).to_le_bytes());
    body.extend(data);
    let mut all = b"RIFF".to_vec();
    all.extend((body.len() as u32).to_le_bytes());
    all.extend(body);
    std::fs::write(&path, all).unwrap();
    path
}

#[derive(Default)]
struct Heard {
    starts: usize,
    /// The left side of every frame, as it was given.
    left: Vec<i32>,
}

/// Takes sound twenty times as fast as it plays.
struct Hears(Arc<Mutex<Heard>>);

impl Output for Hears {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        self.0.lock().unwrap().starts += 1;
        Ok(())
    }
    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        let s = samples.len() as f64 / 2.0 / f64::from(RATE);
        std::thread::sleep(Duration::from_secs_f64(s / 20.0));
        let mut heard = self.0.lock().unwrap();
        match samples {
            Samples::S16(all) => heard
                .left
                .extend(all.iter().step_by(2).map(|&s| i32::from(s))),
            Samples::S24(all) => heard.left.extend(all.iter().step_by(2)),
        }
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
    fn exact(&self) -> bool {
        true
    }
}

fn service(seconds: u8, songs: &[Song]) -> (Service, Arc<Mutex<Heard>>) {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let ears = heard.clone();
    let service = Service::spawn(
        move || Ok(Box::new(Hears(ears.clone())) as Box<dyn Output>),
        Volume::new(10, 100),
    );
    service.send(Request::Crossfade(seconds));
    service.send(Request::Play {
        queue: songs.iter().map(|&song| file(song)).collect(),
        start: 0,
        up: 0,
    });
    (service, heard)
}

fn until(what: &str, mut is: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !is() {
        assert!(begun.elapsed() < Duration::from_secs(10), "no {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Plays them all: what was heard, and what was noted of each.
fn play(seconds: u8, songs: &[Song]) -> (Vec<i32>, usize, Vec<Played>) {
    let (service, heard) = service(seconds, songs);
    let mut played = Vec::new();
    until("end", || {
        played.extend(service.take_played());
        played.len() == songs.len()
    });
    let heard = heard.lock().unwrap();
    (heard.left.clone(), heard.starts, played)
}

/// A fade begins with a block, so it can be shorter by one for each.
fn about(len: usize, wanted: usize) {
    assert!((wanted..wanted + 2 * 1152).contains(&len), "{len} {wanted}");
}

fn frames(seconds: f64) -> usize {
    (seconds * f64::from(RATE)) as usize
}

#[test]
fn a_song_goes_out_under_the_next_one() {
    for bits in [16, 24] {
        let loud = if bits == 16 { 30_000 } else { 8_000_000 };
        let (one, two) = (loud, loud / 3);
        let name = |n: usize| ["a16", "b16", "a24", "b24"][n + usize::from(bits == 24) * 2];
        let songs = [
            Song {
                name: name(0),
                sample: one,
                bits,
                ..SONG
            },
            Song {
                name: name(1),
                sample: two,
                bits,
                ..SONG
            },
        ];
        let (left, starts, played) = play(2, &songs);
        assert_eq!(starts, 1);
        // Two seconds of each are the same two seconds.
        about(left.len(), frames(10.0));
        let begins = left.iter().position(|&s| (s - one).abs() > 2).unwrap();
        let ends = left.len()
            - left
                .iter()
                .rev()
                .position(|&s| (s - two).abs() > 2)
                .unwrap();
        let near = |at: usize, wanted: f64| at.abs_diff(frames(wanted)) < frames(0.2);
        assert!(near(begins, 4.0) && near(ends, 6.0), "{begins} {ends}");
        // Evenly from the one to the other: nothing in it could click.
        let most = (one - two) / frames(1.5) as i32 + 4;
        assert!(left.windows(2).all(|w| (w[1] - w[0]).abs() <= most));
        let middle = left[frames(5.0)];
        let half = (one + two) / 2;
        assert!((middle - half).abs() < loud / 20, "{middle} {half}");
        // Outside of it every sample is as it was.
        assert!(left[..frames(3.8)].iter().all(|&s| s == one));
        assert!(left[frames(6.0)..].iter().all(|&s| s == two));
        // Each was heard to its end.
        for song in played {
            assert_eq!(song.end, End::Finished);
            assert!(song.played_ms.abs_diff(6_000) < 3, "{song:?}");
        }
    }
}

#[test]
fn songs_that_belong_together_or_cannot_be_mixed_follow_as_ever() {
    let one = Song {
        name: "one",
        sample: 1_000,
        on: Some(("Album", 1)),
        ..SONG
    };
    let two = Song {
        name: "two",
        sample: 3_000,
        on: Some(("Album", 2)),
        ..SONG
    };
    let three = Song {
        name: "three",
        on: Some(("Album", 3)),
        ..two
    };
    let other = Song {
        name: "other",
        on: Some(("Another", 2)),
        ..two
    };
    let fast = Song {
        name: "fast",
        rate: 2 * RATE,
        on: None,
        ..two
    };
    let wide = Song {
        name: "wide",
        bits: 24,
        on: None,
        ..two
    };
    let together = 2 * frames(6.0);
    for (next, heard, starts) in [
        (two, together, 1),
        // Of the same album, but not the one after it: shuffled.
        (three, together - frames(2.0), 1),
        (other, together - frames(2.0), 1),
        (fast, together + frames(6.0), 2),
        (wide, together, 2),
    ] {
        let (left, started, _) = play(2, &[one, next]);
        assert_eq!(started, starts, "{}", next.name);
        if heard >= together {
            assert_eq!(left.len(), heard, "{}: every sample", next.name);
        } else {
            about(left.len(), heard);
        }
    }
    // Off.
    assert_eq!(play(0, &[one, other]).0.len(), together);
}

#[test]
fn a_short_song_fades_for_no_more_than_half_of_it() {
    let songs = [
        Song {
            name: "long",
            sample: 1_000,
            ..SONG
        },
        Song {
            name: "short",
            sample: 2_000,
            seconds: 2.0,
            ..SONG
        },
        Song {
            name: "last",
            sample: 3_000,
            ..SONG
        },
    ];
    let (left, starts, played) = play(12, &songs);
    // A second at each of its ends.
    about(left.len(), frames(12.0));
    assert_eq!(starts, 1);
    assert!(played.iter().all(|p| p.end == End::Finished));
}

#[test]
fn one_that_is_looped_goes_round_without_it() {
    let song = Song {
        name: "round",
        sample: 1_000,
        seconds: 2.0,
        ..SONG
    };
    let (service, heard) = service(
        1,
        &[
            song,
            Song {
                name: "not",
                ..song
            },
        ],
    );
    service.send(Request::Mode(PlayMode::LoopOne));
    let mut played = Vec::new();
    until("third time", || {
        played.extend(service.take_played());
        played.len() >= 3
    });
    assert!(played.iter().all(|p| p.index == 0));
    assert!(heard.lock().unwrap().left.len() >= frames(6.0));
}

#[test]
fn what_is_pressed_during_a_fade_is_done_at_once() {
    let songs = [
        Song {
            name: "p1",
            sample: 1_000,
            ..SONG
        },
        Song {
            name: "p2",
            sample: 9_000,
            seconds: 20.0,
            ..SONG
        },
        Song {
            name: "p3",
            sample: 20_000,
            seconds: 20.0,
            ..SONG
        },
    ];
    let last = |heard: &Arc<Mutex<Heard>>| heard.lock().unwrap().left.last().copied();
    let fading = || {
        let (service, heard) = service(3, &songs);
        // The next one is the one that is on, and is not exact yet.
        until("fade", || {
            let now = service.status();
            now.index == 1 && now.exact == Some(false)
        });
        assert!(last(&heard).unwrap() < 9_000);
        (service, heard)
    };

    // Left alone it is over soon, and the song is as it is in its file.
    let (alone, heard) = fading();
    until("end of the fade", || alone.status().exact == Some(true));
    assert_eq!(last(&heard), Some(9_000));
    drop(alone);

    // Next, back, and another place: nothing of the first is left under it.
    let (next, heard) = fading();
    next.send(Request::Next);
    until("third song", || last(&heard) == Some(20_000));
    assert_eq!(next.status().index, 2);
    assert_eq!(next.status().exact, Some(true));
    drop(next);

    let (back, heard) = fading();
    back.send(Request::Previous);
    until("first song", || {
        back.status().index == 0 && last(&heard) == Some(1_000)
    });
    drop(back);

    let (sought, heard) = fading();
    let plays = sought.status().plays;
    sought.send(Request::Seek {
        play: plays,
        index: 1,
        position_ms: 10_000,
    });
    until("place", || last(&heard) == Some(9_000));
    assert!(sought.status().position_ms >= 10_000);
    drop(sought);

    // In a pause both wait, and both go on.
    let (paused, heard) = fading();
    paused.send(Request::Toggle);
    until("pause", || !paused.status().playing);
    let len = heard.lock().unwrap().left.len();
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(heard.lock().unwrap().left.len(), len);
    paused.send(Request::Toggle);
    until("end of the fade", || paused.status().exact == Some(true));
    let left = heard.lock().unwrap().left.clone();
    assert!(left.windows(2).all(|w| (w[1] - w[0]).abs() < 10));
    drop(paused);

    // A finger on the bar holds the song that is on.
    let (held, _) = service(3, &songs);
    held.send(Request::Stay(true));
    until("its last second", || held.status().position_ms > 5_000);
    assert_eq!(held.status().index, 0);
    held.send(Request::Stay(false));
    until("the next one", || held.status().index == 1);
}
