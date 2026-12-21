//! `dacos ratetest`: how the card changes from one rate to another.
//!
//! Plays short tones, one after another, at rates and widths that differ,
//! and changes the card's set-up between them in one of two ways: closing
//! and opening the device again, as DACOS does today, or keeping it open
//! and setting it up again. Each step of each change is timed and printed,
//! with the time since the system started, which is what the kernel log
//! counts in: the two can be laid side by side. The ear says whether a
//! change clicks. See docs/software-architecture.md §8.
//!
//! The tones are quiet and fade in and out over 5 ms, so that a click heard
//! is the change and not the tone being cut.

use std::time::Duration;

/// The tones, in order: rate, 24 bits or 16, pitch. Each change of rate or
/// width between two of them is a change to time.
pub const TONES: [(u32, bool, f64); 9] = [
    (44_100, false, 440.0),
    (48_000, false, 660.0),
    (44_100, false, 440.0),
    (96_000, true, 660.0),
    (44_100, false, 440.0),
    (44_100, true, 550.0),
    (192_000, true, 660.0),
    (48_000, false, 440.0),
    (44_100, false, 550.0),
];

/// How long each tone is.
pub const TONE: Duration = Duration::from_millis(1_200);
/// A quarter of full scale: -12 dB, before the DAC's own attenuation.
const AMPLITUDE: f64 = 0.25;
const FADE: Duration = Duration::from_millis(5);

pub struct Options {
    pub keep_open: bool,
    pub rounds: u32,
    /// On the scale of `dacos_audio::volume`.
    pub volume: u8,
}

/// Quiet: the same level `dacos play` starts at.
pub const DEFAULT_VOLUME: u8 = 25;
/// The most it will play at.
pub const MOST_VOLUME: u8 = 40;

/// A tone, stereo, faded in and out: 16-bit samples, or 24-bit in 32-bit
/// words.
pub fn tone(rate: u32, wide: bool, pitch: f64, length: Duration) -> (Vec<i16>, Vec<i32>) {
    let frames = (f64::from(rate) * length.as_secs_f64()) as usize;
    let fade = (f64::from(rate) * FADE.as_secs_f64()) as usize;
    let full = if wide { 8_388_607.0 } else { 32_767.0 };
    let level = |i: usize| {
        let edge = i.min(frames - 1 - i);
        let shape = if edge < fade {
            edge as f64 / fade as f64
        } else {
            1.0
        };
        let t = i as f64 / f64::from(rate);
        (2.0 * std::f64::consts::PI * pitch * t).sin() * AMPLITUDE * shape * full
    };
    if wide {
        let samples = (0..frames).flat_map(|i| [level(i) as i32; 2]).collect();
        (Vec::new(), samples)
    } else {
        let samples = (0..frames).flat_map(|i| [level(i) as i16; 2]).collect();
        (samples, Vec::new())
    }
}

/// Seconds since the system started, as the kernel log counts them.
#[cfg(target_os = "linux")]
fn uptime() -> f64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: a valid timespec to fill.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) };
    now.tv_sec as f64 + now.tv_nsec as f64 / 1e9
}

fn kind(rate: u32, wide: bool) -> String {
    format!(
        "{:.1} kHz {} bit",
        f64::from(rate) / 1000.0,
        if wide { 24 } else { 16 }
    )
}

/// The steps of one change, on one line.
pub fn steps_line(steps: &[(&'static str, Duration)]) -> String {
    let total: Duration = steps.iter().map(|(_, d)| *d).sum();
    let parts: Vec<String> = steps
        .iter()
        .map(|(name, d)| format!("{name} {:.1}", d.as_secs_f64() * 1000.0))
        .collect();
    format!(
        "{} (ms); {:.1} ms in all",
        parts.join(", "),
        total.as_secs_f64() * 1000.0
    )
}

#[cfg(target_os = "linux")]
pub fn run(options: &Options) -> Result<(), String> {
    use std::time::Instant;

    use dacos_audio::alsa::{AlsaOutput, RateChange};
    use dacos_audio::{Output, Samples, Volume};

    let mut output = AlsaOutput::open("hw:0", "hw:0,0")?;
    output.set_rate_change(if options.keep_open {
        RateChange::KeepOpen
    } else {
        RateChange::Reopen
    });
    let way = if options.keep_open {
        "kept open and set up again"
    } else {
        "closed and opened again"
    };
    let volume = Volume::new(options.volume.min(MOST_VOLUME), MOST_VOLUME);
    println!(
        "ratetest: the device is {way} at each change; volume {}; {} rounds of {} tones",
        volume.step(),
        options.rounds,
        TONES.len()
    );
    let tones: Vec<_> = TONES
        .iter()
        .map(|&(rate, wide, pitch)| tone(rate, wide, pitch, TONE))
        .collect();
    let mut before: Option<(u32, bool)> = None;
    let mut worked = true;
    for round in 1..=options.rounds {
        for (&(rate, wide, _), (narrow, wide_samples)) in TONES.iter().zip(&tones) {
            let at = uptime();
            output.set_attenuation(volume.attenuation())?;
            let started = output.start(rate, 2, wide);
            let from = before.map_or_else(|| "nothing".to_string(), |(r, w)| kind(r, w));
            let line = steps_line(output.steps());
            match started {
                Err(why) => {
                    println!(
                        "[{at:.6}] round {round}: {from} → {}: FAILED: {why}; {line}",
                        kind(rate, wide)
                    );
                    worked = false;
                    before = None;
                    continue;
                }
                Ok(()) => println!(
                    "[{at:.6}] round {round}: {from} → {}: {line}",
                    kind(rate, wide)
                ),
            }
            let samples = if wide {
                Samples::S24(wide_samples)
            } else {
                Samples::S16(narrow)
            };
            // The first block, timed: it is taken at once, into an empty card.
            let mut pieces = samples.pieces(4_096);
            let began = Instant::now();
            if let Some(first) = pieces.next() {
                output.write(first)?;
            }
            let first_ms = began.elapsed().as_secs_f64() * 1000.0;
            for piece in pieces {
                output.write(piece)?;
            }
            println!(
                "    first block {first_ms:.1} ms; the tone took {:.0} ms to hand over; dropouts so far {}",
                began.elapsed().as_secs_f64() * 1000.0,
                output.dropouts()
            );
            before = Some((rate, wide));
        }
    }
    output.finish()?;
    println!("[{:.6}] ratetest: done", uptime());
    if worked {
        Ok(())
    } else {
        Err("some rates could not be played (above)".into())
    }
}

#[cfg(not(target_os = "linux"))]
pub fn run(_options: &Options) -> Result<(), String> {
    Err("this needs the player's sound card".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tones_fade_in_and_out_and_stay_quiet() {
        let (narrow, wide) = tone(44_100, false, 440.0, TONE);
        assert!(wide.is_empty());
        assert_eq!(narrow.len(), 2 * 52_920);
        assert_eq!(narrow[0], 0, "begins at silence");
        assert!(narrow[2].abs() < 100, "and rises from it");
        assert!(narrow[narrow.len() - 1].abs() < 100, "ends at it");
        let loudest = narrow.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((8_000..=8_192).contains(&loudest), "{loudest}");
        let (narrow, wide) = tone(96_000, true, 660.0, TONE);
        assert!(narrow.is_empty());
        let loudest = wide.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((2_000_000..=2_097_152).contains(&loudest), "{loudest}");
        assert_eq!(wide[0], wide[1], "both sides alike");
    }

    #[test]
    fn every_tone_differs_from_the_one_before_in_rate_or_width() {
        for pair in TONES.windows(2) {
            assert!((pair[0].0, pair[0].1) != (pair[1].0, pair[1].1), "{pair:?}");
        }
    }

    #[test]
    fn a_change_is_one_line() {
        let steps = [
            ("drain", Duration::from_micros(98_400)),
            ("mute", Duration::from_micros(1_200)),
        ];
        assert_eq!(
            steps_line(&steps),
            "drain 98.4, mute 1.2 (ms); 99.6 ms in all"
        );
    }
}
