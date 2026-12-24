//! The equaliser in the middle of a song: what the output is given, and when
//! the song has to start anew for it.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dacos_audio::{Output, Request, Samples, Service, Volume};
use dacos_ui_model::Curve;

/// A song of two channels at 8 kHz in which every sample is this one.
fn song(name: &str, bits: u16, sample: i32) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dacos-equalizer-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let bytes = usize::from(bits / 8);
    let data = sample.to_le_bytes()[..bytes].repeat(2 * 2_000_000);
    let frame = 2 * bits / 8;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    for part in [1u16, 2] {
        file.extend(part.to_le_bytes());
    }
    file.extend(8_000u32.to_le_bytes());
    file.extend((8_000 * u32::from(frame)).to_le_bytes());
    file.extend(frame.to_le_bytes());
    file.extend(bits.to_le_bytes());
    file.extend(b"data");
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    std::fs::write(&path, file).unwrap();
    path
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Heard {
    starts: usize,
    wide: bool,
    /// The last sample, as one of 24 bits.
    last: i32,
}

struct Hears(Arc<Mutex<Heard>>);

impl Output for Hears {
    fn start(&mut self, _rate: u32, _channels: u16, wide: bool) -> Result<(), String> {
        let mut heard = self.0.lock().unwrap();
        heard.starts += 1;
        heard.wide = wide;
        Ok(())
    }
    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        std::thread::sleep(Duration::from_millis(5));
        let mut heard = self.0.lock().unwrap();
        let (wide, last) = match samples {
            Samples::S16(block) => (false, i32::from(block[block.len() - 1]) << 8),
            Samples::S24(block) => (true, block[block.len() - 1]),
        };
        assert_eq!(wide, heard.wide, "not what the output was set up for");
        heard.last = last;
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
fn it_goes_on_and_off_in_the_middle_of_a_song() {
    let heard = Arc::new(Mutex::new(Heard::default()));
    let ears = heard.clone();
    let service = Service::spawn(
        move || Ok(Box::new(Hears(ears.clone())) as Box<dyn Output>),
        Volume::new(10, 100),
    );
    let hears = |what: &str, starts: usize, wide: bool, last: i32, exact: bool| {
        let begun = Instant::now();
        loop {
            let (now, status) = (*heard.lock().unwrap(), service.status());
            // The room that is made is worked out at places near the bands.
            let same = (now.starts, now.wide) == (starts, wide) && (now.last - last).abs() < 900;
            if same && status.playing && status.exact == Some(exact) {
                return status.position_ms;
            }
            assert!(
                begun.elapsed() < Duration::from_secs(10),
                "waited too long for {what}: {now:?} {status:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    // The bass up by 6 dB: all the rest, as this sound is, is half as loud.
    let mut up = Curve::FLAT;
    up.set(0, 6);
    let half = (256_000.0 * 10f64.powf(-0.3)) as i32;
    let songs = vec![song("16.wav", 16, 1_000), song("24.wav", 24, 256_000)];
    service.send(Request::Play {
        queue: songs,
        start: 0,
        up: 0,
    });
    let begun = hears("the song as it is", 1, false, 256_000, true);
    service.send(Request::Equalizer(Some(up)));
    let on = hears("the equaliser", 2, true, half, false);
    assert!(on >= begun, "the song went on from where it was");
    service.send(Request::Equalizer(Some(Curve::FLAT)));
    hears("a flat one, with no new start", 2, true, 256_000, false);
    service.send(Request::Equalizer(None));
    let off = hears("none", 3, false, 256_000, true);
    assert!(off >= on);

    // A song that is 24 bits already never has to start anew.
    service.send(Request::Next);
    hears("the other song", 4, true, 256_000, true);
    service.send(Request::Equalizer(Some(up)));
    hears("the equaliser", 4, true, half, false);
    service.send(Request::Equalizer(None));
    hears("none", 4, true, 256_000, true);

    // Nothing starts by itself when it changes in a pause.
    service.send(Request::Previous);
    hears("the first song", 5, false, 256_000, true);
    service.send(Request::Toggle);
    service.send(Request::Equalizer(Some(up)));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!service.status().playing);
    service.send(Request::Toggle);
    hears("it to go on", 6, true, half, false);
}
