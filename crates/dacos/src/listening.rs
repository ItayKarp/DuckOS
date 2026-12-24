//! DACOS listens to the songs on the card, to know which sound alike
//! (`dacos-listen`), while nobody needs the player for anything else.
//!
//! The processor is at work without a pause for it, four seconds for a song.
//! So it is done only on the cable, with the screen off and no music on, and
//! ends within a tenth of a second when that changes. What it has heard is on
//! the card after each song; the mixes of the next day are the first to be
//! made with it.
//!
//! The network's weights are a file on the card, `.dacos/model`. Without it
//! nothing is listened to, and the mixes are made from tags and listening
//! alone. It is not part of DACOS: its licence is another
//! (os/model/make.py). The same goes for `.dacos/styles`, which tells what
//! kinds of music the sounds are.

// Off the player only the tests use most of this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use dacos_library::{LibIndex, Sounds, Styles};
use dacos_listen::{Heard, Listener};

pub const MODEL: &str = "model";
pub const SOUNDS: &str = "sounds";
pub const STYLES: &str = "styles";

/// The player has to be left alone for so long before it begins.
const LEFT_ALONE: Duration = Duration::from_secs(60);
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// After the card could not be written, or the network not be read.
const TRY_AGAIN: Duration = Duration::from_secs(600);

/// Whether the player is free now.
static FREE: AtomicBool = AtomicBool::new(false);

/// Said at every turn of the main loop.
pub fn is_free(screen_on: bool, playing: bool, plugged: bool) {
    FREE.store(!screen_on && !playing && plugged, Ordering::Relaxed);
}

fn must_stop() -> bool {
    !FREE.load(Ordering::Relaxed)
}

/// Where everything is.
#[derive(Debug, Clone)]
pub struct Places {
    pub music: PathBuf,
    /// The library's index.
    pub library: PathBuf,
    /// The folder DACOS keeps its own files in.
    pub data: PathBuf,
}

impl Places {
    /// Where they usually are on a card.
    pub fn on(music: &Path) -> Places {
        let data = music.join(".dacos");
        Places {
            music: music.into(),
            library: data.join("library.tsv"),
            data,
        }
    }
}

/// How the songs sound, for the mixes. What cannot be read is said, and the
/// mixes are made without it.
pub fn sounds(data: &Path) -> Sounds {
    Sounds::read(&data.join(SOUNDS)).unwrap_or_else(|why| {
        println!("sounds   how the songs sound cannot be read ({why})");
        Sounds::default()
    })
}

/// What tells the kinds of music from how the songs sound. Without it the
/// mixes go by the tags alone for that.
pub fn styles(data: &Path) -> Styles {
    Styles::read(&data.join(STYLES)).unwrap_or_else(|why| {
        println!("sounds   the kinds of music cannot be read ({why})");
        Styles::default()
    })
}

/// What came of one go at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Done {
    /// Songs that were listened to, and those in which nothing was heard.
    pub heard: usize,
    pub nothing: usize,
    /// It was stopped, with songs left.
    pub stopped: bool,
}

/// Listens to the songs that are not known yet, at most `most` of them.
pub fn listen(
    places: &Places,
    most: usize,
    stop: &dyn Fn() -> bool,
    say: &mut dyn FnMut(&str),
) -> Result<Done, String> {
    let mut done = Done::default();
    let network = places.data.join(MODEL);
    if !network.exists() {
        return Ok(done);
    }
    let kept = places.data.join(SOUNDS);
    let mut listener = Listener::open(&network)?;
    let mut known = Sounds::read(&kept).unwrap_or_default();
    if (known.network, known.numbers) != (listener.id(), listener.numbers()) {
        if !known.is_empty() {
            say("another network: all songs are listened to again");
        }
        known = Sounds::new(listener.id(), listener.numbers());
    }
    let index = LibIndex::read(&places.library)?;
    // Of a song stored twice one is enough.
    let copies = index.copies();
    let songs: Vec<(u32, PathBuf, f64)> = index
        .tracks
        .iter()
        .filter(|t| !t.missing && !t.path.is_empty() && !copies.is_copy(t.id))
        .filter(|t| !known.knows(t.id))
        .map(|t| (t.id, places.music.join(&t.path), f64::from(t.duration_s)))
        .collect();
    drop((index, copies));
    let (count, began) = (songs.len(), Instant::now());
    for (track, song, seconds) in songs.into_iter().take(most) {
        if stop() {
            done.stopped = true;
            break;
        }
        let mut heard = listener.listen(&song, seconds, stop);
        if matches!(heard, Heard::Nothing(_)) {
            // It may have been read wrong, and this is for good.
            heard = listener.listen(&song, seconds, stop);
        }
        let sound = match heard {
            Heard::Sound(sound) => {
                done.heard += 1;
                sound
            }
            Heard::Nothing(_) if !song.exists() => {
                // The card is gone, or the song. Not to be written down.
                return Err("a song is not there any more".into());
            }
            Heard::Nothing(_) => {
                say(&format!("nothing could be heard in song {track}"));
                done.nothing += 1;
                vec![0; listener.numbers()]
            }
            Heard::Stopped => {
                done.stopped = true;
                break;
            }
        };
        known.keep(&kept, track, &sound)?;
    }
    if done.heard + done.nothing > 0 {
        say(&format!(
            "listened to {} of {count} songs in {:.0} s; {} are known",
            done.heard + done.nothing,
            began.elapsed().as_secs_f64(),
            known.len(),
        ));
    }
    Ok(done)
}

/// Starts the thread that listens whenever the player is free. `begin` is run
/// first on it.
pub fn start(places: Places, begin: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        begin();
        // When the library was last gone through to its end.
        let mut through = None;
        let mut free_since: Option<Instant> = None;
        let mut not_before: Option<Instant> = None;
        loop {
            std::thread::sleep(LOOK_EVERY);
            if must_stop() {
                free_since = None;
                continue;
            }
            let since = *free_since.get_or_insert_with(Instant::now);
            if since.elapsed() < LEFT_ALONE || not_before.is_some_and(|at| Instant::now() < at) {
                continue;
            }
            // Songs that come later change the index.
            let written = |path: &Path| std::fs::metadata(path).and_then(|m| m.modified()).ok();
            let now = (written(&places.library), written(&places.data.join(MODEL)));
            if through == Some(now) {
                continue;
            }
            match listen(&places, usize::MAX, &must_stop, &mut |said| {
                println!("  {said}")
            }) {
                Ok(done) if done.stopped => {}
                Ok(_) => through = Some(now),
                Err(why) => {
                    println!("  the songs are not listened to now: {why}");
                    not_before = Some(Instant::now() + TRY_AGAIN);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twenty seconds of a tone.
    fn song(path: &Path, step: f32) {
        let mut wav: Vec<u8> = Vec::new();
        let samples = 20 * 8_000u32;
        wav.extend(b"RIFF");
        wav.extend((36 + samples).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1u16, 1].map(u16::to_le_bytes).concat());
        wav.extend([8_000u32, 8_000].map(u32::to_le_bytes).concat());
        wav.extend([1u16, 8].map(u16::to_le_bytes).concat());
        wav.extend(b"data");
        wav.extend(samples.to_le_bytes());
        wav.extend((0..samples).map(|i| ((i as f32 * step).sin() * 100.0 + 128.0) as u8));
        std::fs::write(path, wav).unwrap();
    }

    fn card(name: &str, network: Option<u32>) -> Places {
        let name = format!("dacos-listening-{name}-{}", std::process::id());
        let music = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&music);
        let data = music.join(".dacos");
        std::fs::create_dir_all(&data).unwrap();
        for (n, step) in [0.3f32, 0.5, 0.9].into_iter().enumerate() {
            song(&music.join(format!("{n}.wav")), step);
        }
        let places = Places::on(&music);
        look(&places);
        if let Some(seed) = network {
            let weights = dacos_listen::net::made_up(seed);
            std::fs::write(places.data.join(MODEL), weights).unwrap();
        }
        places
    }

    /// Takes the songs that are there into the index.
    fn look(places: &Places) {
        let before = LibIndex::read(&places.library).unwrap_or_default();
        let options = dacos_library::ScanOptions::default();
        let (index, _) = dacos_library::scan(&places.music, &before, &options).unwrap();
        index.write(&places.library).unwrap();
    }

    fn all(places: &Places) -> Done {
        listen(places, usize::MAX, &|| false, &mut |_| {}).unwrap()
    }

    #[test]
    fn every_song_is_listened_to_once_and_new_ones_later() {
        let places = card("once", Some(1));
        assert_eq!((all(&places).heard, all(&places).heard), (3, 0));
        song(&places.music.join("3.wav"), 1.3);
        std::fs::write(places.music.join("4.wav"), "").unwrap();
        look(&places);
        assert_eq!(all(&places).heard, 1);
        let sounds = sounds(&places.data);
        assert!((1..=4).all(|id| sounds.of(id).is_some()));
        assert_ne!(sounds.of(1), sounds.of(2));

        // Another network says something else.
        std::fs::write(places.data.join(MODEL), dacos_listen::net::made_up(2)).unwrap();
        assert_eq!(all(&places).heard, 4);
        assert_ne!(super::sounds(&places.data).of(1), sounds.of(1));
        std::fs::remove_dir_all(&places.music).unwrap();
    }

    #[test]
    fn it_stops_at_once_and_goes_on_from_there() {
        let places = card("stops", Some(1));
        // The second song is begun, and somebody comes.
        let known = || sounds(&places.data).len();
        let done = listen(&places, usize::MAX, &|| known() == 1, &mut |_| {}).unwrap();
        assert_eq!((done.heard, done.stopped, known()), (1, true, 1));
        assert_eq!((all(&places).heard, known()), (2, 3));
        std::fs::remove_dir_all(&places.music).unwrap();
    }

    #[test]
    fn a_song_without_sound_is_not_tried_for_ever_but_a_card_that_is_gone_is() {
        let places = card("nothing", Some(1));
        std::fs::write(places.music.join("0.wav"), "not music any more").unwrap();
        let done = all(&places);
        assert_eq!((done.heard, done.nothing), (2, 1));
        assert_eq!(all(&places), Done::default());

        let places_2 = card("gone", Some(1));
        std::fs::remove_file(places_2.music.join("0.wav")).unwrap();
        let gone = listen(&places_2, usize::MAX, &|| false, &mut |_| {});
        assert!(gone.is_err() && sounds(&places_2.data).is_empty());
        for places in [places, places_2] {
            std::fs::remove_dir_all(&places.music).unwrap();
        }
    }

    #[test]
    fn without_a_network_nothing_is_done() {
        let places = card("none", None);
        assert_eq!(all(&places), Done::default());
        assert!(!places.data.join(SOUNDS).exists());
        // One that is damaged is said, and nothing is spoilt by it.
        std::fs::write(places.data.join(MODEL), "half a file").unwrap();
        assert!(listen(&places, 1, &|| false, &mut |_| {}).is_err());
        assert!(!places.data.join(SOUNDS).exists());
        std::fs::remove_dir_all(&places.music).unwrap();
    }

    #[test]
    fn only_on_the_cable_in_the_dark_and_in_silence() {
        let stops = |screen, playing, plugged| {
            is_free(screen, playing, plugged);
            must_stop()
        };
        assert!(!stops(false, false, true));
        assert!(stops(true, false, true), "somebody looks at it");
        assert!(stops(false, true, true), "music");
        assert!(stops(false, false, false), "on the battery");
    }
}
