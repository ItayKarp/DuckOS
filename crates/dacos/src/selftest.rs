//! `dacos selftest`: everything that needs no hardware, timed.
//!
//! It builds the invented library and listener, runs the daily job, then
//! renders the interface off-screen and drives it with button presses. It
//! touches no device: no framebuffer, no input, no audio, no files unless
//! asked to save a frame.
//!
//! What it is for:
//! * proof that the whole stack (std, the recommender, Slint's software
//!   renderer, run-time text) starts and runs on the player's processor;
//! * first real numbers for the budgets that so far are arithmetic: the daily
//!   job, a full redraw, a transition frame, a list step, peak memory;
//! * checksums of the mixes and of three frames, to compare with the same run
//!   on the Mac. Equal frame checksums mean the simulator shows the player's
//!   exact pixels. The mixes can differ in a tie, because float maths goes
//!   through each platform's maths library.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use dacos_audio::{Converter, Equalizer, Samples};
use dacos_daily::date::DAY;
use dacos_daily::{Params, build, catalog, demo};
use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH};
use dacos_ui_model::{App, Button, Curve, FakePlayer, Press};

/// A fixed instant, so every run sees the same listening history.
const NOW: u32 = 20_805 * DAY + 12 * 3600;
const FRAME_MS: u32 = 16;

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub target: String,
    pub tracks: usize,
    pub plays: usize,
    pub mixes: usize,
    /// Fastest of three runs of the daily job.
    pub daily_job_ms: f64,
    pub mixes_checksum: u64,
    /// Starting the interface and drawing its first frame.
    pub first_frame_ms: f64,
    pub home_checksum: u64,
    /// Frames of the slide into the first mix: (mean, slowest).
    pub transition_frame_ms: (f64, f64),
    pub transition_frames: usize,
    /// Moving the focus one row in a 50-row list and redrawing: (mean, slowest).
    pub list_step_ms: (f64, f64),
    pub mix_checksum: u64,
    /// Taking hold of the panel: the screen is blurred, the panel drawn and
    /// the first frame of the two made.
    pub panel_first_ms: f64,
    /// Every frame after that, as a finger pulls it down: (mean, slowest).
    pub panel_frame_ms: (f64, f64),
    pub panel_checksum: u64,
    /// Each thing a finger does, with covers.
    pub kinds: Vec<crate::kinds::Kind>,
    /// CD sound made ready for Bluetooth: the share of the processor, and
    /// the time before each track in ms.
    pub sound: (f64, f64),
    /// The equaliser, as shares of the processor: five and ten bands at
    /// 44.1 kHz, then at 192 kHz.
    pub equalized: [f64; 4],
    /// Peak resident memory of this process, where the system reports it.
    pub peak_memory_kb: Option<u64>,
}

/// FNV-1a over a stream of 16-bit words.
fn checksum(words: impl IntoIterator<Item = u16>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for word in words {
        for byte in word.to_le_bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1e3
}

fn mean_and_max(samples: &[f64]) -> (f64, f64) {
    let mean = samples.iter().sum::<f64>() / samples.len().max(1) as f64;
    (mean, samples.iter().copied().fold(0.0, f64::max))
}

/// `VmHWM` from `/proc/self/status`: the most memory this process has held.
pub(crate) fn peak_memory_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

/// Brings two seconds of CD sound to what Bluetooth headphones usually take
/// (48 kHz), in the blocks a decoder gives. Returns the share of the
/// processor that takes while playing, and the time to get ready for a track.
fn sound_for_bluetooth() -> (f64, f64) {
    const RATE: u32 = 44_100;
    let block: Vec<i16> = (0..2 * 4096).map(|n| (n * 7919 % 20_000) as i16).collect();
    let start = Instant::now();
    let mut converter = std::hint::black_box(Converter::new(RATE, 2, 48_000, 2));
    let ready_ms = ms_since(start);
    converter.set_gain(0.3);
    let mut out = Vec::new();
    let start = Instant::now();
    let blocks = 2 * RATE as usize / 4096;
    for _ in 0..blocks {
        out.clear();
        converter.convert(Samples::S16(&block), &mut out);
        std::hint::black_box(&out);
    }
    let played_ms = blocks as f64 * 4096.0 / f64::from(RATE) * 1e3;
    (ms_since(start) / played_ms, ready_ms)
}

/// The equaliser with every band in use on two seconds of a song: the share
/// of the processor it takes while the song plays, by its rate and bands.
pub(crate) fn sound_equalized(rate: u32, ten: bool) -> f64 {
    let mut curve = if ten {
        Curve::FLAT.other()
    } else {
        Curve::FLAT
    };
    for band in 0..curve.bands().len() {
        curve.set(band, if band % 2 == 0 { 3 } else { -2 });
    }
    let block: Vec<i16> = (0..2 * 4096).map(|n| (n * 7919 % 20_000) as i16).collect();
    let mut equalizer = std::hint::black_box(Equalizer::new(curve));
    let start = Instant::now();
    let blocks = 2 * rate as usize / 4096;
    for _ in 0..blocks {
        std::hint::black_box(equalizer.shape(Samples::S16(&block), rate, 2));
    }
    ms_since(start) / (blocks as f64 * 4096.0 / f64::from(rate) * 1e3)
}

/// Runs the self-test. `raw` is where to write the home screen, if anywhere:
/// 240×320 pixels of RGB565, two bytes each, low byte first, no header.
pub fn run(raw: Option<&Path>) -> Result<Report, String> {
    // The recommender.
    let index = demo::library();
    let events = demo::history(&index, NOW);
    let params = Params::default();
    let mut daily_job_ms = f64::INFINITY;
    let mut today = None;
    for _ in 0..3 {
        let start = Instant::now();
        let built = build(&index, &events, None, NOW, 0, &params);
        daily_job_ms = daily_job_ms.min(ms_since(start));
        today = Some(built);
    }
    let today = today.expect("the loop ran");
    let mixes_checksum = checksum(today.mixes.iter().flat_map(|mix| {
        std::iter::once(u16::from(mix.slot)).chain(
            mix.picks
                .iter()
                .flat_map(|p| [p.track as u16, (p.track >> 16) as u16]),
        )
    }));

    // The interface, off-screen.
    let shown = catalog(&index, Some(&today), NOW, 0);
    let start = Instant::now();
    let mut ui = Ui::new(App::new(shown, Box::new(FakePlayer::new())))
        .map_err(|e| format!("the interface did not start: {e}"))?;
    ui.set_status("9:07", 82);
    ui.advance(FRAME_MS);
    let first_frame_ms = ms_since(start);
    let home_checksum = checksum(ui.frame().iter().copied());
    if let Some(path) = raw {
        let bytes: Vec<u8> = ui.frame().iter().flat_map(|p| p.to_le_bytes()).collect();
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }

    // Open the first mix: every frame of the slide is composed and drawn.
    ui.walk(Button::Play, Press::Short);
    let mut transition = Vec::new();
    for _ in 0..(TRANSITION_MS as u32 / FRAME_MS + 2) {
        let start = Instant::now();
        ui.advance(FRAME_MS);
        transition.push(ms_since(start));
    }
    if ui.is_animating() {
        return Err("the slide into the mix did not finish".to_string());
    }

    // Walk down the mix: each step moves the focus bar and scrolls the list.
    let mut steps = Vec::new();
    for _ in 0..30 {
        let start = Instant::now();
        ui.walk(Button::Next, Press::Short);
        ui.advance(FRAME_MS);
        steps.push(ms_since(start));
    }
    let mix_checksum = checksum(ui.frame().iter().copied());

    // Pull the panel down over it with a finger, eight pixels a frame.
    let mut pulled = Vec::new();
    ui.touch(Touch::Down, 120.0, 4.0);
    ui.advance(FRAME_MS);
    for step in 2..=20 {
        let start = Instant::now();
        ui.touch(Touch::Move, 120.0, 4.0 + 8.0 * step as f32);
        ui.advance(FRAME_MS);
        pulled.push(ms_since(start));
    }
    let panel_first_ms = pulled.remove(0);
    ui.touch(Touch::Up, 120.0, 164.0);
    for _ in 0..(TRANSITION_MS as u32 / FRAME_MS + 2) {
        let start = Instant::now();
        ui.advance(FRAME_MS);
        pulled.push(ms_since(start));
    }
    if ui.is_animating() {
        return Err("the panel did not come to rest".to_string());
    }
    let panel_checksum = checksum(ui.frame().iter().copied());
    let kinds = crate::kinds::run(ui)?;
    let sound = sound_for_bluetooth();
    let equalized = [
        (44_100, false),
        (44_100, true),
        (192_000, false),
        (192_000, true),
    ]
    .map(|(rate, ten)| sound_equalized(rate, ten));

    Ok(Report {
        target: format!(
            "{} {}, {}-bit, {}-endian",
            std::env::consts::ARCH,
            std::env::consts::OS,
            usize::BITS,
            if cfg!(target_endian = "little") {
                "little"
            } else {
                "big"
            }
        ),
        tracks: index.tracks.len(),
        plays: events.len(),
        mixes: today.mixes.len(),
        daily_job_ms,
        mixes_checksum,
        first_frame_ms,
        home_checksum,
        transition_frame_ms: mean_and_max(&transition),
        transition_frames: transition.len(),
        list_step_ms: mean_and_max(&steps),
        mix_checksum,
        panel_first_ms,
        panel_frame_ms: mean_and_max(&pulled),
        panel_checksum,
        kinds,
        sound,
        equalized,
        peak_memory_kb: peak_memory_kb(),
    })
}

impl Report {
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "dacos selftest on {}", self.target);
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Recommender ({} tracks, {} plays)",
            self.tracks, self.plays
        );
        let _ = writeln!(
            out,
            "  daily job              {:>9.1} ms  (budget on the player: 15 s for 50,000 tracks)",
            self.daily_job_ms
        );
        let _ = writeln!(out, "  mixes                  {:>9}", self.mixes);
        let _ = writeln!(
            out,
            "  mixes checksum          {:016x}",
            self.mixes_checksum
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "Interface ({WIDTH}×{HEIGHT}, drawn off-screen)");
        let _ = writeln!(
            out,
            "  start + first frame    {:>9.1} ms",
            self.first_frame_ms
        );
        let (mean, slowest) = self.transition_frame_ms;
        let _ = writeln!(
            out,
            "  slide, per frame       {mean:>9.2} ms  mean of {}, slowest {slowest:.1}  (33 ms is 30 frames a second)",
            self.transition_frames
        );
        let (mean, slowest) = self.list_step_ms;
        let _ = writeln!(
            out,
            "  list step + redraw     {mean:>9.1} ms  mean of 30, slowest {slowest:.1}  (budget: 33 ms)"
        );
        let _ = writeln!(
            out,
            "  panel, taking hold     {:>9.2} ms  (the blur, and the panel drawn once)",
            self.panel_first_ms
        );
        let (mean, slowest) = self.panel_frame_ms;
        let _ = writeln!(
            out,
            "  panel, per frame       {mean:>9.2} ms  slowest {slowest:.2}  (33 ms is 30 frames a second)"
        );
        let _ = writeln!(out, "  home frame checksum     {:016x}", self.home_checksum);
        let _ = writeln!(out, "  mix frame checksum      {:016x}", self.mix_checksum);
        let _ = writeln!(
            out,
            "  panel frame checksum    {:016x}",
            self.panel_checksum
        );
        let _ = writeln!(out);
        let _ = writeln!(out, "{}", crate::kinds::to_text(&self.kinds));
        let (share, ready) = self.sound;
        let _ = writeln!(
            out,
            "Sound for Bluetooth, 44.1 to 48 kHz: {:.1}% of the processor, {ready:.1} ms before a track\n",
            share * 100.0
        );
        let [five, ten, five_fast, ten_fast] = self.equalized.map(|share| share * 100.0);
        let _ = writeln!(
            out,
            "Equaliser: 44.1 kHz {five:.1}% of the processor with five bands, {ten:.1}% with ten; 192 kHz {five_fast:.1}% and {ten_fast:.1}%\n"
        );
        match self.peak_memory_kb {
            Some(kb) => {
                let _ = writeln!(
                    out,
                    "Peak memory              {:>9.1} MB  (recommender and interface in one process)",
                    kb as f64 / 1024.0
                );
            }
            None => {
                let _ = writeln!(out, "Peak memory              not reported by this system");
            }
        }
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "Compare the four checksums with the same command run on the Mac."
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test: Slint's platform can be installed once per process.
    #[test]
    fn the_selftest_runs_and_is_repeatable_where_it_should_be() {
        let dir = std::env::temp_dir().join(format!("dacos-selftest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = dir.join("home.raw");
        let report = run(Some(&raw)).unwrap();

        assert_eq!(report.mixes, 5);
        assert!(report.tracks > 1_000 && report.plays > 1_000);
        assert!(report.daily_job_ms > 0.0 && report.first_frame_ms > 0.0);
        assert_eq!(report.transition_frames, 22);
        assert_ne!(report.home_checksum, report.mix_checksum);
        assert_ne!(report.panel_checksum, report.mix_checksum);

        // The saved frame is the frame that was checksummed.
        let bytes = std::fs::read(&raw).unwrap();
        assert_eq!(bytes.len(), WIDTH * HEIGHT * 2);
        let pixels = bytes.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        assert_eq!(checksum(pixels), report.home_checksum);
        std::fs::remove_dir_all(&dir).unwrap();

        // The recommender half can run again in the same process and must agree.
        let index = demo::library();
        let events = demo::history(&index, NOW);
        let again = build(&index, &events, None, NOW, 0, &Params::default());
        assert_eq!(again.mixes.len(), report.mixes);

        let text = report.to_text();
        for needle in [
            "daily job",
            "home frame checksum",
            "list step",
            "panel, per frame",
            "skip with a swipe",
            "Peak memory",
        ] {
            assert!(text.contains(needle), "{needle}");
        }
    }

    #[test]
    fn the_checksum_depends_on_every_word_and_its_order() {
        assert_eq!(checksum([]), 0xcbf2_9ce4_8422_2325);
        assert_ne!(checksum([1, 2]), checksum([2, 1]));
        assert_ne!(checksum([0x0100]), checksum([0x0001]));
    }
}
