//! Plays a list of files to an output, obeying the keys.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dacos_ui_model::Balance;

use crate::decode::Decoder;
use crate::volume::{self, Volume};

/// A block of samples, all channels interleaved.
#[derive(Debug, Clone, Copy)]
pub enum Samples<'a> {
    /// 16 bits a sample.
    S16(&'a [i16]),
    /// 24 bits a sample, sign-extended in 32-bit words.
    S24(&'a [i32]),
}

impl Samples<'_> {
    pub fn len(&self) -> usize {
        match self {
            Samples::S16(s) => s.len(),
            Samples::S24(s) => s.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl<'a> Samples<'a> {
    /// The same in pieces of at most `len` samples, in order.
    pub fn pieces(self, len: usize) -> impl Iterator<Item = Samples<'a>> {
        (0..self.len()).step_by(len.max(1)).map(move |at| {
            let end = (at + len.max(1)).min(self.len());
            match self {
                Samples::S16(s) => Samples::S16(&s[at..end]),
                Samples::S24(s) => Samples::S24(&s[at..end]),
            }
        })
    }
}

/// Whether an output takes sound just now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ready {
    Yes,
    /// Not yet, and it is worth waiting: ask again in a moment.
    NotYet,
    /// There is nowhere for the sound to go, and why. The music is to wait
    /// at its place until somebody asks for it again, with
    /// [`Output::resume`] or a new [`Output::start`].
    Lost(String),
}

/// Where sound goes.
pub trait Output {
    /// Gets ready for a track of this rate, channel count and width.
    fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String>;
    /// Plays a block. Returns when it has been taken, which paces the caller.
    fn write(&mut self, samples: Samples<'_>) -> Result<(), String>;
    /// Sets the DAC's attenuation (see [`crate::volume`]).
    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String>;
    /// The same for an output that is two ([`crate::Routed`]), each with a
    /// level of its own.
    fn set_attenuations(&mut self, main: u8, _other: u8) -> Result<(), String> {
        self.set_attenuation(main)
    }
    /// How loud the two sides are to each other, from the next time a level
    /// is set.
    fn set_balance(&mut self, _balance: Balance) {}
    /// Whether, of two, the main one has the current track.
    fn on_main(&self) -> bool {
        true
    }
    /// Stops the sound at once, keeping the set-up.
    fn pause(&mut self) -> Result<(), String>;
    fn resume(&mut self) -> Result<(), String>;
    /// Lets what has been written play out.
    fn finish(&mut self) -> Result<(), String>;
    /// Asked before each block: whether it can be written now.
    fn ready(&mut self) -> Ready {
        Ready::Yes
    }
    /// Lets go of the device. The next [`start`](Output::start) finds one
    /// afresh. Nothing to do for an output that only ever has the one.
    fn release(&mut self) {}
    /// Called now and then while nothing is playing, for an output that has
    /// something to keep an eye on. Must not wait for anything.
    fn idle(&mut self) {}
    /// Whether the samples of the current track reach the DAC as they are
    /// given: not resampled, mixed or scaled on the way.
    fn exact(&self) -> bool {
        false
    }
    /// Times the output ran dry while playing.
    fn dropouts(&self) -> u32 {
        0
    }
}

/// What a key asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    VolumeUp,
    VolumeDown,
    PlayPause,
    Next,
    Previous,
    Quit,
}

/// How a track's playing ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// It reached its end.
    Finished,
    /// Next or Previous was pressed.
    Skipped,
    /// Something else was chosen to play in its place.
    Replaced,
    /// Quit was pressed.
    Stopped,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackReport {
    pub path: PathBuf,
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
    /// Seconds of the track that were sent to the output.
    pub played_s: f64,
    /// Its whole length, if the file says.
    pub length_s: Option<f64>,
    /// Time spent decoding what was played.
    pub decode_s: f64,
    pub dropouts: u32,
    pub end: End,
}

impl TrackReport {
    /// Share of one processor core the decoding took, while playing.
    pub fn decode_load(&self) -> f64 {
        if self.played_s > 0.0 {
            self.decode_s / self.played_s
        } else {
            0.0
        }
    }

    pub fn to_line(&self) -> String {
        let name = self.path.file_name().map_or_else(
            || self.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let length = self
            .length_s
            .map_or(String::new(), |s| format!(" of {s:.0}"));
        let end = match &self.end {
            End::Finished => "finished".to_string(),
            End::Skipped => "skipped".to_string(),
            End::Replaced => "replaced".to_string(),
            End::Stopped => "stopped".to_string(),
            End::Failed(why) => format!("failed: {why}"),
        };
        format!(
            "{name}: {} Hz, {} ch, {} bit; played {:.1}{length} s; decoding took {:.1}% of a core; {} dropouts; {end}",
            self.rate,
            self.channels,
            self.bits,
            self.played_s,
            self.decode_load() * 100.0,
            self.dropouts
        )
    }
}

fn level(volume: Volume) -> String {
    match volume::decibels(volume.step()) {
        Some(db) => format!(
            "volume {} of {} ({db:.1} dB)",
            volume.step(),
            volume.ceiling()
        ),
        None => "volume 0 (silent)".to_string(),
    }
}

/// Plays `paths` in order. `actions` is asked for key presses many times a
/// second; `say` is told what is happening, a line at a time.
///
/// Previous goes back a file (or restarts the first); Next goes on a file;
/// Quit ends it. The volume never passes its ceiling.
pub fn play(
    paths: &[PathBuf],
    output: &mut dyn Output,
    volume: &mut Volume,
    mut actions: impl FnMut() -> Vec<Action>,
    mut say: impl FnMut(&str),
) -> Vec<TrackReport> {
    let mut reports = Vec::new();
    let mut at = 0usize;
    'tracks: while at < paths.len() {
        let path: &Path = &paths[at];
        let mut report = TrackReport {
            path: path.to_path_buf(),
            rate: 0,
            channels: 0,
            bits: 0,
            played_s: 0.0,
            length_s: None,
            decode_s: 0.0,
            dropouts: 0,
            end: End::Finished,
        };
        let opened = Decoder::open(path).and_then(|decoder| {
            let f = decoder.format();
            // The level is set before the card is started, every time: the
            // controls cannot be read back, and silence is the safe mistake.
            output.set_attenuation(volume.attenuation())?;
            output.start(f.rate, f.channels, f.wide())?;
            Ok(decoder)
        });
        let mut decoder = match opened {
            Ok(decoder) => decoder,
            Err(why) => {
                say(&format!("cannot play: {why}"));
                report.end = End::Failed(why);
                reports.push(report);
                at += 1;
                continue;
            }
        };
        let format = decoder.format();
        report.rate = format.rate;
        report.channels = format.channels;
        report.bits = format.bits;
        report.length_s = format.seconds();
        say(&format!(
            "playing {} ({} Hz, {} bit, {})",
            path.display(),
            format.rate,
            format.bits,
            level(*volume)
        ));
        let dropouts_before = output.dropouts();
        let mut frames = 0u64;
        let mut paused = false;
        let mut go = None;
        loop {
            for action in actions() {
                match action {
                    Action::VolumeUp | Action::VolumeDown => {
                        let changed = if action == Action::VolumeUp {
                            volume.up()
                        } else {
                            volume.down()
                        };
                        if changed {
                            if let Err(why) = output.set_attenuation(volume.attenuation()) {
                                say(&format!("volume: {why}"));
                            }
                            say(&level(*volume));
                        }
                    }
                    Action::PlayPause => {
                        paused = !paused;
                        let result = if paused {
                            output.pause()
                        } else {
                            output.resume()
                        };
                        if let Err(why) = result {
                            say(&format!("pause: {why}"));
                        }
                        say(if paused { "paused" } else { "playing" });
                    }
                    Action::Next => go = Some((End::Skipped, at + 1)),
                    Action::Previous => go = Some((End::Skipped, at.saturating_sub(1))),
                    Action::Quit => go = Some((End::Stopped, paths.len())),
                }
            }
            if go.is_some() {
                break;
            }
            if paused {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            let started = Instant::now();
            let block = decoder.next_block();
            report.decode_s += started.elapsed().as_secs_f64();
            match block {
                Ok(Some(samples)) => {
                    frames += (samples.len() / usize::from(format.channels.max(1))) as u64;
                    if let Err(why) = output.write(samples) {
                        report.end = End::Failed(why);
                        break;
                    }
                }
                Ok(None) => break,
                Err(why) => {
                    report.end = End::Failed(why);
                    break;
                }
            }
        }
        report.played_s = frames as f64 / f64::from(format.rate.max(1));
        let next = match go {
            Some((end, next)) => {
                // Cut the sound now rather than play out the buffer.
                let _ = output.pause();
                report.end = end;
                next
            }
            None => {
                if report.end == End::Finished {
                    let _ = output.finish();
                }
                at + 1
            }
        };
        report.dropouts = output.dropouts() - dropouts_before;
        say(&report.to_line());
        let stop = report.end == End::Stopped;
        reports.push(report);
        if stop {
            break 'tracks;
        }
        at = next;
    }
    reports
}
