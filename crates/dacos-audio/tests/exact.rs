//! When it may be said that the DAC receives exactly the samples that are in
//! the file: which files, and which way the sound goes.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_audio::{
    Decoder, Goes, Output, Request, Routed, Samples, Service, Status, Switch, Volume,
};

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const MULAW: u16 = 7;

/// A WAV of one channel at 8 kHz with these bytes as its samples.
fn wav(name: &str, kind: u16, bits: u16, data: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dacos-exact-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let (rate, frame) = (8_000u32, bits / 8);
    // All but plain samples say how long the rest of the header is.
    let more: &[u8] = if kind == PCM { &[] } else { &[0, 0] };
    let mut file = b"RIFF".to_vec();
    file.extend((36 + more.len() as u32 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend((16 + more.len() as u32).to_le_bytes());
    file.extend(kind.to_le_bytes());
    file.extend(1u16.to_le_bytes());
    file.extend(rate.to_le_bytes());
    file.extend((rate * u32::from(frame)).to_le_bytes());
    file.extend(frame.to_le_bytes());
    file.extend(bits.to_le_bytes());
    file.extend(more);
    file.extend(b"data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    std::fs::write(&path, file).unwrap();
    path
}

fn tone_mp3() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/tone.mp3")
}

fn exact(path: &Path) -> bool {
    Decoder::open(path).unwrap().format().exact
}

#[test]
fn only_files_whose_every_bit_is_given_out_are_exact() {
    // Every sample comes out as it is in the file, to its last bit.
    let narrow: Vec<i16> = (0..4_000).map(|i: i32| (i * 7_919) as i16).collect();
    let bytes: Vec<u8> = narrow.iter().flat_map(|s| s.to_le_bytes()).collect();
    let path = wav("16.wav", PCM, 16, &bytes);
    let mut decoder = Decoder::open(&path).unwrap();
    assert!(decoder.format().exact);
    let mut got = Vec::new();
    while let Some(Samples::S16(block)) = decoder.next_block().unwrap() {
        got.extend_from_slice(block);
    }
    assert_eq!(got, narrow);

    let wide: Vec<i32> = (0..4_000)
        .map(|i: i32| i.wrapping_mul(1_000_003) << 8 >> 8)
        .collect();
    let bytes: Vec<u8> = wide
        .iter()
        .flat_map(|s| s.to_le_bytes().into_iter().take(3))
        .collect();
    let path = wav("24.wav", PCM, 24, &bytes);
    let mut decoder = Decoder::open(&path).unwrap();
    assert!(decoder.format().exact);
    let mut got = Vec::new();
    while let Some(Samples::S24(block)) = decoder.next_block().unwrap() {
        got.extend_from_slice(block);
    }
    assert_eq!(got, wide);

    // These lose something, or hold no samples to begin with.
    let data = [0x35; 16_000];
    assert!(!exact(&wav("32.wav", PCM, 32, &data)), "the last 8 bits");
    assert!(!exact(&wav("float.wav", FLOAT, 32, &data)));
    assert!(!exact(&wav("mulaw.wav", MULAW, 8, &data)));
    assert!(!exact(&tone_mp3()));
}

/// Takes everything, `exact` or not.
struct Takes(bool);

impl Output for Takes {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        Ok(())
    }
    fn write(&mut self, _samples: Samples<'_>) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(5));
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
        self.0
    }
}

fn wait(service: &Service, what: &str, done: impl Fn(&Status) -> bool) {
    let start = Instant::now();
    while !done(&service.status()) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "waited too long for {what}: {:?}",
            service.status()
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn it_is_exact_in_the_sockets_and_never_over_bluetooth() {
    let switch = Arc::new(Switch::default());
    let way = switch.clone();
    let service = Service::spawn_routed(
        // Whatever the other output says of itself.
        move || {
            Ok(Box::new(Routed::new(
                Box::new(Takes(true)),
                Box::new(Takes(true)),
                way.clone(),
            )) as Box<dyn Output>)
        },
        Volume::new(10, 100),
        Volume::new(10, 100),
        switch.clone(),
    );
    assert_ne!(service.status().exact, Some(true), "nothing plays");
    let long = wav("long.wav", PCM, 16, &vec![0; 8_000_000]);
    service.send(Request::Play {
        queue: vec![long, tone_mp3()],
        start: 0,
        up: 0,
    });
    wait(&service, "the song", |s| s.exact == Some(true));
    // Paused, it is still the song that is on; quieter, too.
    service.send(Request::Volume(-3));
    service.send(Request::Toggle);
    wait(&service, "the pause", |s| {
        !s.playing && s.volume_step == 7 && s.exact == Some(true)
    });
    service.send(Request::Toggle);
    wait(&service, "it to go on", |s| s.playing);

    switch.set(Goes::Other);
    wait(&service, "Bluetooth", |s| s.exact == Some(false));
    switch.set(Goes::Main);
    wait(&service, "the pause", |s| !s.playing);
    service.send(Request::Toggle);
    wait(&service, "the sockets", |s| s.exact == Some(true));

    service.send(Request::Next);
    wait(&service, "the MP3", |s| {
        s.index == 1 && s.exact == Some(false)
    });
}

/// Two channels at 8 kHz, a different number in each.
fn stereo(name: &str, frames: usize) -> PathBuf {
    let bytes: Vec<u8> = [1_000i16, 3_000]
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    let path = wav(name, PCM, 16, &bytes.repeat(frames));
    let mut file = std::fs::read(&path).unwrap();
    file[22..24].copy_from_slice(&2u16.to_le_bytes());
    file[28..32].copy_from_slice(&32_000u32.to_le_bytes());
    file[32..34].copy_from_slice(&4u16.to_le_bytes());
    std::fs::write(&path, file).unwrap();
    path
}

/// Remembers the last frame it was given.
struct Hears(Arc<Mutex<Vec<i16>>>);

impl Output for Hears {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        Ok(())
    }
    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(5));
        if let Samples::S16(block) = samples {
            *self.0.lock().unwrap() = block[block.len() - 2..].to_vec();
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

#[test]
fn mono_is_both_sides_in_both_ears_and_not_exact() {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let ears = heard.clone();
    let service = Service::spawn(
        move || Ok(Box::new(Hears(ears.clone())) as Box<dyn Output>),
        Volume::new(10, 100),
    );
    let hears = |what: &str, both: [i16; 2], exact: bool| {
        wait(&service, what, |s| {
            s.playing && *heard.lock().unwrap() == both && s.exact == Some(exact)
        });
    };
    let one = wav("one-channel.wav", PCM, 16, &[7, 0].repeat(2_000_000));
    service.send(Request::Play {
        queue: vec![stereo("two-channels.wav", 2_000_000), one],
        start: 0,
        up: 0,
    });
    hears("each side in its ear", [1_000, 3_000], true);
    service.send(Request::Mono(true));
    hears("both together", [2_000, 2_000], false);
    service.send(Request::Mono(false));
    hears("each side again", [1_000, 3_000], true);
    // A song with one channel has nothing to put together.
    service.send(Request::Mono(true));
    service.send(Request::Next);
    hears("the song with one channel", [7, 7], true);
}

#[test]
fn an_output_that_changes_the_samples_is_not_exact() {
    let service = Service::spawn(
        || Ok(Box::new(Takes(false)) as Box<dyn Output>),
        Volume::new(10, 100),
    );
    service.send(Request::Play {
        queue: vec![wav("changed.wav", PCM, 16, &vec![0; 800_000])],
        start: 0,
        up: 0,
    });
    wait(&service, "it to start", |s| s.position_ms > 0);
    assert_eq!(service.status().exact, Some(false));
}
