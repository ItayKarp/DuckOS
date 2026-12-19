//! The playback loop, on WAV files made here and an output that records.

use std::path::PathBuf;

use dacos_audio::{Action, Decoder, End, Output, Samples, Volume, play, wav::WavOutput};

/// A WAV file of `seconds` of a ramp, so every sample is known.
fn wav(name: &str, rate: u32, channels: u16, bits: u16, seconds: f64) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dacos-audio-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let frames = (f64::from(rate) * seconds) as u32;
    let bytes = u32::from(bits / 8);
    let block = u32::from(channels) * bytes;
    let mut data: Vec<u8> = Vec::new();
    for frame in 0..frames {
        for channel in 0..u32::from(channels) {
            let value = (frame * 7 + channel * 1000) as i32 % 20_000 - 10_000;
            let value = if bits == 24 { value * 256 + 37 } else { value };
            data.extend(&value.to_le_bytes()[..bytes as usize]);
        }
    }
    let mut file: Vec<u8> = Vec::new();
    file.extend(b"RIFF");
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(channels.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend((rate * block).to_le_bytes());
    file.extend((block as u16).to_le_bytes());
    file.extend(bits.to_le_bytes());
    file.extend(b"data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    std::fs::write(&path, file).unwrap();
    path
}

#[derive(Default)]
struct Recorder {
    /// (rate, channels, wide) of every start.
    starts: Vec<(u32, u16, bool)>,
    narrow: Vec<i16>,
    wide: Vec<i32>,
    /// Every attenuation written, in order.
    levels: Vec<u8>,
    pauses: u32,
    resumes: u32,
    finishes: u32,
    /// What happened, in order.
    log: Vec<String>,
}

impl Output for Recorder {
    fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
        self.starts.push((rate, channels, wide));
        self.log.push("start".into());
        Ok(())
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        match samples {
            Samples::S16(s) => self.narrow.extend(s),
            Samples::S24(s) => self.wide.extend(s),
        }
        Ok(())
    }

    fn set_attenuation(&mut self, attenuation: u8) -> Result<(), String> {
        self.levels.push(attenuation);
        self.log.push(format!("level {attenuation}"));
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        self.pauses += 1;
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        self.resumes += 1;
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        self.finishes += 1;
        Ok(())
    }
}

#[test]
fn files_are_decoded_exactly_and_played_in_order() {
    let a = wav("a16.wav", 44_100, 2, 16, 0.5);
    let b = wav("b24.wav", 96_000, 2, 24, 0.25);
    let mut out = Recorder::default();
    let mut volume = Volume::new(10, 20);
    let mut lines = Vec::new();
    let reports = play(&[a, b], &mut out, &mut volume, Vec::new, |line| {
        lines.push(line.to_string())
    });

    assert_eq!(reports.len(), 2);
    assert!(
        reports.iter().all(|r| r.end == End::Finished),
        "{reports:?}"
    );
    assert_eq!(out.starts, [(44_100, 2, false), (96_000, 2, true)]);
    assert_eq!((reports[0].bits, reports[1].bits), (16, 24));
    assert!((reports[0].played_s - 0.5).abs() < 1e-9);
    assert_eq!(reports[1].length_s, Some(0.25));

    // Every sample of both files, bit for bit.
    assert_eq!(out.narrow.len(), 22_050 * 2);
    for (i, pair) in out.narrow.chunks(2).enumerate() {
        let frame = i as i32;
        assert_eq!(pair[0], ((frame * 7) % 20_000 - 10_000) as i16, "frame {i}");
        assert_eq!(pair[1], ((frame * 7 + 1000) % 20_000 - 10_000) as i16);
    }
    assert_eq!(out.wide.len(), 24_000 * 2);
    for (i, pair) in out.wide.chunks(2).enumerate() {
        let frame = i as i32;
        assert_eq!(
            pair[0],
            ((frame * 7) % 20_000 - 10_000) * 256 + 37,
            "frame {i}"
        );
    }
    assert_eq!(out.finishes, 2);
    // The level is set before each start, and it is the quiet one asked for.
    assert_eq!(out.log, ["level 120", "start", "level 120", "start"]);
    assert!(lines[0].starts_with("playing "), "{lines:?}");
}

#[test]
fn the_keys_are_obeyed_and_the_ceiling_holds() {
    let files = [
        wav("k1.wav", 44_100, 2, 16, 1.0),
        wav("k2.wav", 44_100, 2, 16, 1.0),
        wav("k3.wav", 44_100, 2, 16, 1.0),
    ];
    let mut out = Recorder::default();
    let mut volume = Volume::new(19, 20);
    // One answer to each time the keys are asked for.
    let mut script = vec![
        vec![Action::VolumeUp, Action::VolumeUp, Action::VolumeUp],
        vec![Action::PlayPause],
        vec![],
        vec![Action::PlayPause],
        vec![Action::Next],
        // Now on the second file.
        vec![Action::VolumeDown],
        vec![Action::Next],
        // Third file.
        vec![Action::Previous],
        // Second again.
        vec![Action::Quit],
    ]
    .into_iter();
    let reports = play(
        &files,
        &mut out,
        &mut volume,
        || script.next().unwrap_or_default(),
        |_| {},
    );

    let names: Vec<(String, End)> = reports
        .iter()
        .map(|r| {
            (
                r.path.file_name().unwrap().to_string_lossy().into_owned(),
                r.end.clone(),
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            ("k1.wav".to_string(), End::Skipped),
            ("k2.wav".to_string(), End::Skipped),
            ("k3.wav".to_string(), End::Skipped),
            ("k2.wav".to_string(), End::Stopped),
        ]
    );
    // Three presses up from 19 under a ceiling of 20: one change, to 20.
    assert_eq!(
        volume.step(),
        19,
        "up to 20, then down one on the second file"
    );
    assert_eq!(
        out.levels[..2],
        [102, 100],
        "the start level, then one step up and no more"
    );
    assert!(
        out.levels.iter().all(|&l| l >= 100),
        "never past the ceiling: {:?}",
        out.levels
    );
    assert_eq!(out.resumes, 1);
    assert!(
        out.pauses >= 5,
        "one pause, and a cut at each skip and at the stop"
    );
    assert_eq!(out.finishes, 0, "nothing played to its end");
    // Nothing was written while paused, and little before each skip.
    assert!(reports.iter().all(|r| r.played_s < 0.5), "{reports:?}");
}

#[test]
fn a_file_that_cannot_be_played_is_reported_and_passed_over() {
    let dir = std::env::temp_dir().join(format!("dacos-audio-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let junk = dir.join("junk.flac");
    std::fs::write(&junk, b"this is not music").unwrap();
    let good = wav("good.wav", 48_000, 1, 16, 0.1);
    let missing = dir.join("nothing-here.mp3");
    let mut out = Recorder::default();
    let mut volume = Volume::new(5, 10);
    let reports = play(
        &[junk, missing, good],
        &mut out,
        &mut volume,
        Vec::new,
        |_| {},
    );
    assert!(matches!(reports[0].end, End::Failed(_)));
    assert!(matches!(reports[1].end, End::Failed(_)));
    assert_eq!(reports[2].end, End::Finished);
    assert_eq!(
        out.starts,
        [(48_000, 1, false)],
        "the card is only started for the good one"
    );
}

#[test]
fn the_wav_output_writes_what_was_decoded() {
    let source = wav("w24.wav", 48_000, 2, 24, 0.2);
    let copy = source.with_file_name("w24-copy.wav");
    let mut out = WavOutput::create(&copy).unwrap();
    let mut volume = Volume::new(1, 1);
    let reports = play(
        std::slice::from_ref(&source),
        &mut out,
        &mut volume,
        Vec::new,
        |_| {},
    );
    assert_eq!(reports[0].end, End::Finished);
    drop(out);
    assert_eq!(
        std::fs::read(&copy).unwrap(),
        std::fs::read(&source).unwrap()
    );
    // And it reads back as the same format.
    let format = Decoder::open(&copy).unwrap().format();
    assert_eq!((format.rate, format.channels, format.bits), (48_000, 2, 24));
}
