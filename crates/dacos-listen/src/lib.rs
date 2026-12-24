//! DACOS listens to a song, on the player itself, and keeps how it sounds as
//! 128 numbers. Songs whose numbers point the same way sound alike.
//!
//! * [`sound`]: samples to a picture of the sound.
//! * [`net`]: the picture to numbers, by a neural network.
//!
//! Four pieces of two seconds, spread over the song, say nearly as much as
//! all of it (docs/recommendation-engine.md §2.3), and take the player about
//! four seconds. What is done with the numbers is not decided here:
//! `dacos-library` keeps them and `dacos-rec` compares them.

pub mod net;
pub mod sound;

use std::path::Path;

use dacos_audio::{Decoder, Samples};
use net::Net;
use sound::{BANDS, Eye, MOMENTS, SAMPLES, Slower};

/// Pieces of a song that are listened to.
pub const PIECES: usize = 4;

pub struct Listener {
    net: Net,
    eye: Eye,
}

/// What came of listening to a song.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    /// How it sounds.
    Sound(Vec<i16>),
    /// It cannot be told: a broken file, a second of sound, silence.
    Nothing(String),
    /// It was told to stop. Nothing is known yet.
    Stopped,
}

impl Listener {
    /// With the weights in the file `model`.
    pub fn open(model: &Path) -> Result<Listener, String> {
        Ok(Listener {
            net: Net::open(model)?,
            eye: Eye::new(),
        })
    }

    /// Numbers of two listeners with the same id can be compared.
    pub fn id(&self) -> u32 {
        self.net.id
    }

    /// Numbers for each song.
    pub fn numbers(&self) -> usize {
        self.net.outputs
    }

    /// Listens to a song. `length_s` is for a file that does not say how long
    /// it is. `stop` is asked every tenth of a second or so.
    pub fn listen(&mut self, song: &Path, length_s: f64, stop: &dyn Fn() -> bool) -> Heard {
        match self.pieces(song, length_s, stop) {
            Ok(Some(sum)) => match self.net.fingerprint(&sum) {
                Some(numbers) => Heard::Sound(numbers),
                None => Heard::Nothing("nothing was heard in it".into()),
            },
            Ok(None) => Heard::Stopped,
            Err(why) => Heard::Nothing(why),
        }
    }

    fn pieces(
        &mut self,
        song: &Path,
        length_s: f64,
        stop: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<f32>>, String> {
        let mut decoder = Decoder::open(song)?;
        let length = decoder.format().seconds().unwrap_or(length_s);
        let mut sum: Vec<f32> = Vec::new();
        for piece in 0..PIECES {
            // Neither the very start nor the very end, which are often alike.
            let share = 0.1 + 0.8 * (piece as f64 + 0.5) / PIECES as f64;
            if decoder.seek((length * share * 1000.0) as u32).is_err() {
                // After that it may be anywhere in the file.
                decoder = Decoder::open(song)?;
                continue;
            }
            let format = decoder.format();
            let slower = Slower::new(format.rate);
            let need = slower.needs(SAMPLES);
            let mut mono: Vec<f32> = Vec::with_capacity(need);
            while mono.len() < need {
                if stop() {
                    return Ok(None);
                }
                match decoder.next_block() {
                    Ok(Some(block)) => {
                        let channels = usize::from(format.channels.max(1));
                        one_channel(&block, channels, need, &mut mono);
                    }
                    Ok(None) | Err(_) => break,
                }
            }
            let sound = slower.run(&mono, SAMPLES);
            drop(mono);
            if sound.len() < SAMPLES || sound.iter().all(|s| s.abs() < 1e-4) {
                continue;
            }
            let picture = self.eye.picture(&sound);
            drop(sound);
            let Some(heard) = self.net.run(&picture, (MOMENTS, BANDS), stop) else {
                return Ok(None);
            };
            sum.resize(heard.len(), 0.0);
            sum.iter_mut().zip(&heard).for_each(|(a, b)| *a += b);
        }
        if sum.is_empty() {
            return Err("too short, or silent".into());
        }
        Ok(Some(sum))
    }
}

/// All channels in one, up to `need` samples of it.
fn one_channel(block: &Samples<'_>, channels: usize, need: usize, out: &mut Vec<f32>) {
    let left = need - out.len();
    match block {
        Samples::S16(block) => {
            let scale = 1.0 / (32_768.0 * channels as f32);
            let one = |f: &[i16]| f.iter().map(|&v| f32::from(v)).sum::<f32>() * scale;
            out.extend(block.chunks_exact(channels).take(left).map(one));
        }
        Samples::S24(block) => {
            let scale = 1.0 / (8_388_608.0 * channels as f32);
            let one = |f: &[i32]| f.iter().map(|&v| v as f32).sum::<f32>() * scale;
            out.extend(block.chunks_exact(channels).take(left).map(one));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn file(name: &str, bytes: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("dacos-listen-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// A sound of `seconds` in 16 bits and two channels.
    fn wav(name: &str, seconds: f32, sound: impl Fn(f32) -> f32) -> PathBuf {
        const RATE: u32 = 22_050;
        let frames = (seconds * RATE as f32) as u32;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + frames * 4).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        for n in [1u16, 2] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(RATE.to_le_bytes());
        bytes.extend((RATE * 4).to_le_bytes());
        for n in [4u16, 16] {
            bytes.extend(n.to_le_bytes());
        }
        bytes.extend(b"data");
        bytes.extend((frames * 4).to_le_bytes());
        for i in 0..frames {
            let v = (sound(i as f32 / RATE as f32) * 20_000.0) as i16;
            bytes.extend([v.to_le_bytes(), v.to_le_bytes()].concat());
        }
        file(name, &bytes)
    }

    #[test]
    fn a_song_gives_the_same_numbers_each_time_and_others_than_another() {
        let model = file("model", &net::made_up(1));
        let mut listener = Listener::open(&model).unwrap();
        let low = wav("low.wav", 20.0, |t| (t * 900.0).sin());
        let busy = wav("busy.wav", 20.0, |t| {
            (t * t * 3000.0).sin() * (t * 40.0).cos()
        });
        let heard = listener.listen(&low, 0.0, &|| false);
        assert!(matches!(&heard, Heard::Sound(n) if n.len() == listener.numbers()));
        assert_eq!(listener.listen(&low, 0.0, &|| false), heard);
        assert_ne!(listener.listen(&busy, 0.0, &|| false), heard);
        assert_eq!(listener.listen(&low, 0.0, &|| true), Heard::Stopped);
        for path in [model, low, busy] {
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn what_cannot_be_heard_is_said_and_not_tried_for_ever() {
        let model = file("model-2", &net::made_up(1));
        let mut listener = Listener::open(&model).unwrap();
        let songs = [
            wav("short.wav", 1.0, |t| (t * 900.0).sin()),
            wav("silent.wav", 20.0, |_| 0.0),
            file("broken.mp3", b"no music"),
        ];
        for song in songs {
            let heard = listener.listen(&song, 0.0, &|| false);
            assert!(matches!(heard, Heard::Nothing(_)), "{heard:?}");
            std::fs::remove_file(song).unwrap();
        }
        std::fs::remove_file(model).unwrap();
    }
}
