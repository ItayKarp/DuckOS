//! `dacos run`: the interface and the audio together, on the owner's music.
//!
//! The first time the halves meet. It indexes the music folder (or reads an
//! index made before), builds today's mixes from it, shows them on the panel
//! and lets the buttons drive: choosing a song plays it through the DAC.
//!
//! What it is not yet: nothing is logged (so the mixes do not learn from
//! what is played), seeking is ignored, and it runs beside the stock player,
//! which must be paused first.

// Off the player only the tests use most of this: there is no panel to run on.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use dacos_audio::{Request, Service, Volume};
use dacos_daily::{Params, build, catalog};
use dacos_library::{LibIndex, ScanOptions, scan};
use dacos_ui_model::catalog::TrackId;
use dacos_ui_model::{Player, PlayerState};

pub struct Options {
    /// The folder the music is in: the card's top folder on the player.
    pub music: PathBuf,
    /// Where the index is kept. Made by scanning if it is not there.
    pub library: Option<PathBuf>,
    pub volume: u8,
    pub ceiling: u8,
    pub seconds: u32,
    pub device: PathBuf,
}

/// The interface's player, backed by the audio thread.
///
/// The interface asks for the state many times a frame and expects it to
/// change only when it lets time pass, so the state is a copy that is
/// brought up to date in [`Player::tick`].
pub struct RealPlayer {
    service: Service,
    paths: HashMap<TrackId, PathBuf>,
    /// The queue as the interface gave it: (track, length in ms).
    queue: Vec<(TrackId, u32)>,
    /// Which entries of `queue` were sent to the audio thread, in order.
    sent: Vec<usize>,
    state: PlayerState,
    /// The `Play` request the state is waiting to see taken up.
    awaiting: Option<u64>,
    plays_sent: u64,
}

impl RealPlayer {
    pub fn new(service: Service, paths: HashMap<TrackId, PathBuf>) -> RealPlayer {
        let status = service.status();
        RealPlayer {
            service,
            paths,
            queue: Vec::new(),
            sent: Vec::new(),
            state: PlayerState {
                volume: percent(status.volume_step),
                ..PlayerState::default()
            },
            awaiting: None,
            plays_sent: 0,
        }
    }

    fn refresh(&mut self) {
        let status = self.service.status();
        self.state.volume = percent(status.volume_step);
        if let Some(wanted) = self.awaiting {
            if status.plays < wanted {
                // Still describes what was playing before. Keep the guess.
                return;
            }
            self.awaiting = None;
        }
        if self.queue.is_empty() {
            return;
        }
        let at = self
            .sent
            .get(status.index)
            .copied()
            .unwrap_or(self.state.queue_index);
        let (track, length_ms) = self.queue[at];
        self.state.track = Some(track);
        self.state.queue_index = at;
        self.state.queue_len = self.queue.len();
        self.state.playing = status.playing;
        self.state.duration_ms = if status.length_ms > 0 {
            status.length_ms
        } else {
            length_ms
        };
        self.state.position_ms = if status.loaded {
            status.position_ms.min(self.state.duration_ms)
        } else if status.error.is_none() {
            // Played to the end of the queue: it rests there.
            self.state.duration_ms
        } else {
            0
        };
    }
}

/// The audio's volume step as the interface's 0 to 100.
fn percent(step: u8) -> u8 {
    (u16::from(step) * 100 / u16::from(dacos_audio::volume::MAX_STEP)) as u8
}

impl Player for RealPlayer {
    fn state(&self) -> PlayerState {
        self.state.clone()
    }

    fn play_queue(&mut self, tracks: Vec<(TrackId, u32)>, start: usize) {
        // Only what has a file goes to the audio thread; the interface's
        // queue keeps every entry, so positions are translated.
        let mut paths = Vec::new();
        self.sent.clear();
        for (at, (track, _)) in tracks.iter().enumerate() {
            if let Some(path) = self.paths.get(track) {
                paths.push(path.clone());
                self.sent.push(at);
            }
        }
        // Start at the one asked for, or the first after it that has a file.
        let start_sent = self
            .sent
            .iter()
            .position(|&at| at >= start)
            .unwrap_or(self.sent.len().saturating_sub(1));
        self.queue = tracks;
        if paths.is_empty() {
            return;
        }
        let at = self.sent[start_sent];
        self.state.track = Some(self.queue[at].0);
        self.state.queue_index = at;
        self.state.queue_len = self.queue.len();
        self.state.position_ms = 0;
        self.state.duration_ms = self.queue[at].1;
        self.state.playing = true;
        self.plays_sent += 1;
        self.awaiting = Some(self.plays_sent);
        self.service.send(Request::Play {
            queue: paths,
            start: start_sent,
        });
    }

    fn toggle(&mut self) {
        self.service.send(Request::Toggle);
    }

    fn next(&mut self) {
        self.service.send(Request::Next);
    }

    fn previous(&mut self) {
        self.service.send(Request::Previous);
    }

    fn seek_by(&mut self, _seconds: i32) {
        // Not built yet: the audio thread cannot seek.
    }

    fn volume_by(&mut self, steps: i8) {
        self.service.send(Request::Volume(steps));
    }

    fn tick(&mut self, _elapsed_ms: u32) {
        self.refresh();
    }
}

fn now_s() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32)
}

/// The index for `music`: read from `library` if it is there, otherwise made
/// by scanning (and saved there, if a place was given).
pub fn index_for(music: &Path, library: Option<&Path>) -> Result<LibIndex, String> {
    if let Some(path) = library.filter(|p| p.exists()) {
        let index = LibIndex::read(path)?;
        println!(
            "library  {} ({} tracks, read)",
            path.display(),
            index.tracks.len()
        );
        return Ok(index);
    }
    let started = Instant::now();
    let (index, report) = scan(music, &LibIndex::default(), &ScanOptions::default())
        .map_err(|e| format!("{}: {e}", music.display()))?;
    println!(
        "library  {} audio files under {} scanned in {:.1} s ({} could not be read)",
        report.files,
        music.display(),
        started.elapsed().as_secs_f64(),
        report.unreadable.len()
    );
    if let Some(path) = library {
        index.write(path)?;
        println!("library  saved to {}", path.display());
    }
    Ok(index)
}

/// Where each track's file is.
pub fn paths_of(index: &LibIndex, music: &Path) -> HashMap<TrackId, PathBuf> {
    index
        .tracks
        .iter()
        .filter(|t| !t.missing && !t.path.is_empty())
        .map(|t| (t.id, music.join(&t.path)))
        .collect()
}

#[cfg(target_os = "linux")]
pub fn run(options: &Options) -> Result<crate::fbdemo::Report, String> {
    use dacos_audio::Output;
    use dacos_audio::alsa::AlsaOutput;
    use dacos_ui::Ui;
    use dacos_ui_model::App;

    // Before any other thread exists: it changes the environment.
    if let Err(why) = dacos_ui::install_fonts() {
        println!("fonts    {why} (Hebrew titles will be blank)");
    }
    let index = index_for(&options.music, options.library.as_deref())?;
    let now = now_s();
    let started = Instant::now();
    let today = build(&index, &[], None, now, 0, &Params::default());
    println!(
        "mixes    {} built in {:.0} ms: {}",
        today.mixes.len(),
        started.elapsed().as_secs_f64() * 1000.0,
        today
            .mixes
            .iter()
            .map(|m| format!("{} ({})", m.title, m.picks.len()))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let shown = catalog(&index, Some(&today), now, 0);
    let service = Service::spawn(
        || AlsaOutput::open("hw:0", "hw:0,0").map(|o| Box::new(o) as Box<dyn Output>),
        Volume::new(options.volume, options.ceiling),
    );
    let player = RealPlayer::new(service, paths_of(&index, &options.music));
    let mut ui = Ui::new(App::new(shown, Box::new(player)))
        .map_err(|e| format!("the interface did not start: {e:?}"))?;
    ui.set_status("", battery_percent().unwrap_or(0));
    crate::fbdemo::run_live_with(&mut ui, &options.device, options.seconds)
}

#[cfg(not(target_os = "linux"))]
pub fn run(_options: &Options) -> Result<crate::fbdemo::Report, String> {
    Err("dacos run needs the player's panel and sound card; on this system use the simulator (dacos-sim)".into())
}

/// The battery's charge.
///
/// Other power supplies (mains, the USB port) have a `capacity` file too,
/// so only ones that call themselves a battery are read. The Variations V1
/// lists two: `battery`, the fuel gauge, and `axp_battery`, the power chip's
/// own, which always says 0. The highest reading is the real one.
#[cfg(target_os = "linux")]
fn battery_percent() -> Option<u8> {
    let supplies = std::fs::read_dir("/sys/class/power_supply").ok()?;
    supplies
        .flatten()
        .filter_map(|supply| {
            let kind = std::fs::read_to_string(supply.path().join("type")).ok()?;
            if kind.trim() != "Battery" {
                return None;
            }
            std::fs::read_to_string(supply.path().join("capacity"))
                .ok()?
                .trim()
                .parse::<u8>()
                .ok()
        })
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dacos_audio::{Output, Samples};
    use std::time::Duration;

    /// Accepts sound at about the speed a card would, and makes none.
    struct Quiet;

    impl Output for Quiet {
        fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
            Ok(())
        }
        fn write(&mut self, _samples: Samples<'_>) -> Result<(), String> {
            std::thread::sleep(Duration::from_millis(3));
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

    fn wav(name: &str, seconds: u32) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dacos-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let (rate, frames) = (8_000u32, 8_000 * seconds);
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
        file.resize(file.len() + (frames * 2) as usize, 0);
        std::fs::write(&path, file).unwrap();
        path
    }

    fn until(
        player: &mut RealPlayer,
        what: &str,
        done: impl Fn(&PlayerState) -> bool,
    ) -> PlayerState {
        let start = Instant::now();
        loop {
            player.tick(16);
            let state = player.state();
            if done(&state) {
                return state;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "waited too long for {what}: {state:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn the_interfaces_player_plays_real_files() {
        // Tracks 10 and 30 have files; 20 does not (a history-only track).
        let paths = HashMap::from([(10, wav("ten.wav", 20)), (30, wav("thirty.wav", 20))]);
        let service = Service::spawn(
            || Ok(Box::new(Quiet) as Box<dyn Output>),
            Volume::new(20, 40),
        );
        let mut player = RealPlayer::new(service, paths);
        assert_eq!(player.state().track, None);
        assert_eq!(player.state().volume, 50);

        // Asked to start at the one without a file: the next that has one plays.
        player.play_queue(vec![(10, 20_000), (20, 5_000), (30, 20_000)], 1);
        // The interface sees the answer at once, before the audio thread has moved.
        let state = player.state();
        assert_eq!(
            (state.track, state.playing, state.queue_len),
            (Some(30), true, 3)
        );
        assert_eq!(state.queue_index, 2);

        // It does not change between ticks, and then it follows the audio.
        let frozen = player.state();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(player.state(), frozen);
        let moving = until(&mut player, "the position to move", |s| s.position_ms > 0);
        assert_eq!((moving.track, moving.duration_ms), (Some(30), 20_000));

        player.previous();
        until(&mut player, "the track before", |s| {
            s.track == Some(10) && s.playing
        });
        player.toggle();
        let paused = until(&mut player, "the pause", |s| !s.playing);
        assert_eq!(paused.track, Some(10));
        player.volume_by(2);
        until(&mut player, "the volume", |s| s.volume == 55);
        player.toggle();
        player.next();
        until(&mut player, "the last track", |s| {
            s.track == Some(30) && s.playing
        });
    }

    #[test]
    fn tracks_find_their_files_under_the_music_folder() {
        let index = LibIndex::new(vec![
            dacos_library::LibTrack {
                id: 4,
                path: "Artists/A/One.flac".into(),
                ..Default::default()
            },
            dacos_library::LibTrack {
                id: 5,
                path: "Artists/A/Gone.flac".into(),
                missing: true,
                ..Default::default()
            },
            dacos_library::LibTrack {
                id: 6,
                ..Default::default()
            },
        ]);
        let paths = paths_of(&index, Path::new("/card"));
        assert_eq!(
            paths.len(),
            1,
            "a missing file and a track with no file are left out"
        );
        assert_eq!(paths[&4], Path::new("/card/Artists/A/One.flac"));
    }
}
