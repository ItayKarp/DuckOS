//! A source that is not there, for tests and the simulator. What goes wrong
//! with it is laid down beforehand.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::source::{Key, Song, Source, Trouble};

pub const NAME: &str = "made-up";

/// One song there.
#[derive(Debug, Clone, Default)]
pub struct Offered {
    pub bytes: Vec<u8>,
    /// Best first.
    pub covers: Vec<Vec<u8>>,
}

#[derive(Debug, Default)]
pub struct Script {
    /// The song of the name "3" is the fourth.
    pub songs: Vec<Offered>,
    /// What comes of the next fetches: after so many bytes this happens.
    /// Those after them go well.
    pub fetches: VecDeque<(u64, Trouble)>,
    /// The same for covers.
    pub covers: VecDeque<Trouble>,
    /// How much of a song is given at a time.
    pub piece: usize,
    /// How long each piece takes.
    pub takes: Duration,
    /// What was asked for: which song, and from which byte on.
    pub asked: Vec<(String, u64)>,
}

/// The source, and a hold on it for whoever lays down what happens.
#[derive(Debug, Clone, Default)]
pub struct MadeUp(Arc<Mutex<Script>>);

impl MadeUp {
    pub fn script(&self) -> MutexGuard<'_, Script> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has a song there, which is given back as the source describes it.
    pub fn offer(&self, title: &str, artist: &str, kind: &str, offered: Offered) -> Song {
        let mut script = self.script();
        let song = Song {
            key: Key {
                source: NAME.to_string(),
                song: script.songs.len().to_string(),
            },
            title: title.to_string(),
            artist: artist.to_string(),
            seconds: 0,
            size: offered.bytes.len() as u64,
            kind: kind.to_string(),
        };
        script.songs.push(offered);
        song
    }

    fn find(script: &Script, song: &Song) -> Result<Offered, Trouble> {
        let at = song.key.song.parse::<usize>().ok();
        let offered = at.and_then(|at| script.songs.get(at));
        offered.cloned().ok_or(Trouble::Gone)
    }
}

impl Source for MadeUp {
    fn name(&self) -> &str {
        NAME
    }

    fn fetch(
        &mut self,
        song: &Song,
        from: u64,
        piece: &mut dyn FnMut(&[u8]) -> Result<(), Trouble>,
    ) -> Result<(), Trouble> {
        let (bytes, fate, most, takes) = {
            let mut script = self.script();
            script.asked.push((song.key.song.clone(), from));
            let bytes = Self::find(&script, song)?.bytes;
            let most = match script.piece {
                0 => crate::PIECE,
                most => most,
            };
            (bytes, script.fetches.pop_front(), most, script.takes)
        };
        let mut left = fate.as_ref().map_or(u64::MAX, |(after, _)| *after);
        for part in bytes[(from as usize).min(bytes.len())..].chunks(most) {
            if left == 0 {
                break;
            }
            std::thread::sleep(takes);
            let part = &part[..part.len().min(left.try_into().unwrap_or(usize::MAX))];
            piece(part)?;
            left -= part.len() as u64;
        }
        fate.map_or(Ok(()), |(_, trouble)| Err(trouble))
    }

    fn cover(&mut self, song: &Song, nth: usize) -> Result<Option<Vec<u8>>, Trouble> {
        let mut script = self.script();
        match script.covers.pop_front() {
            Some(trouble) => Err(trouble),
            None => Ok(Self::find(&script, song)?.covers.get(nth).cloned()),
        }
    }
}
