//! `dacos play`: files from the card through the DAC, with the buttons.
//!
//! The first sound made by DACOS's own code. It decodes each file and plays
//! it through the player's sound card at the file's own rate and width,
//! with the volume set in the DAC. The volume keys change the level, Play
//! pauses, the skip keys change file, and Power ends it.
//!
//! It is the audio engine's first cut, not the engine: see `dacos_audio`.
//! With `--wav` it writes what it decoded to a WAV file instead of playing,
//! which works anywhere and is how the decoding was checked.

use std::path::PathBuf;

use dacos_audio::wav::{ChecksumOutput, WavOutput};
use dacos_audio::{Action, Output, TrackReport, Volume, play};

pub struct Options {
    pub files: Vec<PathBuf>,
    /// The level to start at, on the scale of `dacos_audio::volume`.
    pub volume: u8,
    /// The level the volume keys cannot pass.
    pub ceiling: u8,
    /// Decode to this WAV file instead of playing.
    pub wav: Option<PathBuf>,
    /// Decode without playing and print a checksum and the speed.
    pub check: bool,
}

/// Quiet on purpose: about 45 dB below full volume to start, and the keys
/// stop about 24 dB below it unless told otherwise.
pub const DEFAULT_VOLUME: u8 = 10;
pub const DEFAULT_CEILING: u8 = 24;

pub fn run(options: &Options) -> Result<Vec<TrackReport>, String> {
    if options.files.is_empty() {
        return Err("no files to play".into());
    }
    let mut volume = Volume::new(options.volume, options.ceiling);
    if let Some(path) = &options.wav {
        if options.files.len() != 1 {
            return Err("--wav takes one file".into());
        }
        let mut output = WavOutput::create(path)?;
        return Ok(play(
            &options.files,
            &mut output,
            &mut volume,
            Vec::new,
            say,
        ));
    }
    if options.check {
        let mut reports = Vec::new();
        for file in &options.files {
            let mut output = ChecksumOutput::new();
            let report = play(
                std::slice::from_ref(file),
                &mut output,
                &mut volume,
                Vec::new,
                |_| {},
            )
            .pop()
            .ok_or("nothing was played")?;
            let speed = if report.decode_s > 0.0 {
                report.played_s / report.decode_s
            } else {
                0.0
            };
            println!(
                "{}: {} Hz, {} ch, {} bit; {:.1} s decoded in {:.2} s ({speed:.1} times as fast as it plays); checksum {:016x}",
                file.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                report.rate,
                report.channels,
                report.bits,
                report.played_s,
                report.decode_s,
                output.checksum()
            );
            reports.push(report);
        }
        return Ok(reports);
    }
    run_on_card(options, &mut volume)
}

fn say(line: &str) {
    println!("{line}");
}

#[cfg(target_os = "linux")]
fn run_on_card(options: &Options, volume: &mut Volume) -> Result<Vec<TrackReport>, String> {
    use std::time::Instant;

    use dacos_audio::alsa::AlsaOutput;
    use dacos_ui_model::PressDetector;
    use dacos_ui_model::input::{self, Command, Context};

    use crate::keys::{KeySource, Keys, button_for};

    let mut output = AlsaOutput::open("hw:0", "hw:0,0")?;
    // Without the buttons it still plays; it just cannot be steered.
    let mut keys = match Keys::open() {
        Ok(keys) => {
            println!("buttons: {}", keys.describe());
            Some(keys)
        }
        Err(why) => {
            println!("no buttons ({why})");
            None
        }
    };
    let mut detector = PressDetector::new();
    let clock = Instant::now();
    let actions = move || {
        let Some(keys) = keys.as_mut() else {
            return Vec::new();
        };
        let now = clock.elapsed().as_millis() as u64;
        let mut presses = Vec::new();
        for edge in keys.edges() {
            let Some(button) = button_for(edge.code) else {
                continue;
            };
            let press = if edge.down {
                detector.down(button, now, Context::NowPlaying)
            } else {
                detector.up(button)
            };
            presses.extend(press.map(|p| (button, p)));
        }
        presses.extend(detector.poll(now));
        presses
            .into_iter()
            .filter_map(|(button, press)| {
                Some(match input::map(button, press, Context::NowPlaying)? {
                    Command::VolumeUp => Action::VolumeUp,
                    Command::VolumeDown => Action::VolumeDown,
                    Command::PlayPause => Action::PlayPause,
                    Command::NextTrack => Action::Next,
                    Command::PreviousTrack => Action::Previous,
                    // A short press of Power, or a long one of Play, ends it.
                    Command::ToggleScreen | Command::Back => Action::Quit,
                    _ => return None,
                })
            })
            .collect()
    };
    let reports = play(
        &options.files,
        &mut output as &mut dyn Output,
        volume,
        actions,
        say,
    );
    Ok(reports)
}

#[cfg(not(target_os = "linux"))]
fn run_on_card(_options: &Options, _volume: &mut Volume) -> Result<Vec<TrackReport>, String> {
    let _: Option<(&dyn Output, Action)> = None;
    Err(
        "playing needs the player's sound card; here, use --wav <file> to decode to a WAV file"
            .into(),
    )
}
