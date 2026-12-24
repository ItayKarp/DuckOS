//! Where the listener was when DACOS was last on: the queue, the song, the
//! place in it and the volume. It is kept on the card while DACOS runs and
//! not only at its end, so that a battery that runs out loses no more than
//! some seconds.

use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use dacos_ui_model::catalog::TrackId;
use dacos_ui_model::{PlayMode, PlayedFrom};

/// The first line of the file.
const HEAD: &str = "dacos-last 1";
/// The last one: without it the file was not written to its end.
const FOOT: &str = "end";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Last {
    /// 0 to 100, of the headphone sockets.
    pub volume: u8,
    /// The same for Bluetooth. `None` from a DACOS that had one for both.
    pub bluetooth: Option<u8>,
    pub mode: PlayMode,
    pub from: PlayedFrom,
    /// The queue. Empty if nothing had been played.
    pub tracks: Arc<[TrackId]>,
    /// Which of `tracks` was on.
    pub at: usize,
    pub position_ms: u32,
    /// Places in `tracks`, in the order they are played. Empty if it is not
    /// known, or the order of `tracks` (as DACOS wrote it before there was
    /// Up Next).
    pub order: Arc<[usize]>,
    /// How many of `order` after the one that was on are Up Next, and
    /// whether that one came from there.
    pub next: usize,
    pub extra: bool,
}

fn numbers<T: ToString>(of: &[T]) -> String {
    let words: Vec<String> = of.iter().map(T::to_string).collect();
    words.join(" ")
}

impl Last {
    fn to_text(&self) -> String {
        let from = match self.from {
            PlayedFrom::Library => "library".to_string(),
            PlayedFrom::Album => "album".to_string(),
            PlayedFrom::Mix(slot) => format!("mix {slot}"),
        };
        let bluetooth = self
            .bluetooth
            .map_or(String::new(), |level| format!("bluetooth {level}\n"));
        format!(
            "{HEAD}\nvolume {}\n{bluetooth}mode {}\nfrom {from}\nat {}\nposition {}\ntracks {}\norder {}\nup {} {}\n{FOOT}\n",
            self.volume,
            self.mode.name(),
            self.at,
            self.position_ms,
            numbers(&self.tracks),
            numbers(&self.order),
            self.next,
            u8::from(self.extra),
        )
    }

    /// `None` for anything that is not a whole record.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn parse(text: &str) -> Option<Last> {
        let mut lines = text.lines();
        if lines.next()? != HEAD || text.lines().last()? != FOOT {
            return None;
        }
        let mut last = Last::default();
        for line in lines {
            let (name, value) = line.split_once(' ').unwrap_or((line, ""));
            match name {
                "volume" => last.volume = value.parse().ok().filter(|&v| v <= 100)?,
                "bluetooth" => {
                    last.bluetooth = Some(value.parse().ok().filter(|&v| v <= 100)?);
                }
                "mode" => last.mode = PlayMode::named(value)?,
                "from" => {
                    last.from = match value.split_once(' ') {
                        Some(("mix", slot)) => PlayedFrom::Mix(slot.parse().ok()?),
                        _ if value == "album" => PlayedFrom::Album,
                        _ => PlayedFrom::Library,
                    }
                }
                "at" => last.at = value.parse().ok()?,
                "position" => last.position_ms = value.parse().ok()?,
                "tracks" => {
                    let ids = value.split_whitespace().map(|id| id.parse().ok());
                    last.tracks = ids.collect::<Option<Vec<_>>>()?.into();
                }
                "order" => {
                    let places = value.split_whitespace().map(|at| at.parse().ok());
                    last.order = places.collect::<Option<Vec<_>>>()?.into();
                }
                "up" => {
                    let (next, extra) = value.split_once(' ')?;
                    last.next = next.parse().ok()?;
                    last.extra = extra == "1";
                }
                // A later DACOS may say more.
                _ => {}
            }
        }
        if !last.tracks.is_empty() && last.at >= last.tracks.len() {
            return None;
        }
        Some(last)
    }

    /// The volume over Bluetooth.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn over_bluetooth(&self) -> u8 {
        self.bluetooth.unwrap_or(self.volume)
    }

    /// The record at `path`. The one being written when the power went is
    /// beside it: whole or not, one of the two is good.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn read(path: &Path) -> Option<Last> {
        [path.to_path_buf(), beside(path)].iter().find_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            Last::parse(&text)
        })
    }

    /// Writes it beside its place, waits until it is on the card, and only
    /// then puts it in the place of the one before.
    fn write(&self, path: &Path) -> std::io::Result<()> {
        let beside = beside(path);
        let mut file = File::create(&beside)?;
        file.write_all(self.to_text().as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&beside, path)
    }

    /// Without the tracks that `there` does not know (any more). If the one
    /// that was on is among them, the next that is there is on, from its
    /// start. Nothing is left of a queue if none is.
    pub fn of_those(&self, there: impl Fn(TrackId) -> bool) -> Last {
        let kept: Vec<usize> = (0..self.tracks.len())
            .filter(|&at| there(self.tracks[at]))
            .collect();
        if kept.len() == self.tracks.len() {
            return self.clone();
        }
        let at = kept.iter().position(|&place| place >= self.at).unwrap_or(0);
        let same = kept.get(at) == Some(&self.at);
        let still = |places: &[usize]| -> Vec<usize> {
            let places = places.iter();
            places
                .filter_map(|place| kept.binary_search(place).ok())
                .collect()
        };
        // Up Next stays behind the one that is on.
        let on = self.order.iter().position(|&place| place == self.at);
        let up = on.and_then(|on| self.order.get(on + 1..=on + self.next));
        let up = up.filter(|_| same).unwrap_or_default();
        Last {
            tracks: kept.iter().map(|&place| self.tracks[place]).collect(),
            at,
            position_ms: if same { self.position_ms } else { 0 },
            order: still(&self.order).into(),
            next: still(up).len(),
            extra: self.extra && same,
            ..self.clone()
        }
    }
}

fn beside(path: &Path) -> PathBuf {
    path.with_extension("tmp")
}

/// Writes records from a thread of its own: the card can take a good part of
/// a second to say that it has something, and the screen is not to wait.
pub struct Keeper {
    records: Option<Sender<Last>>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    pub fn start(path: PathBuf) -> Keeper {
        let (records, inbox) = channel::<Last>();
        let thread = std::thread::Builder::new()
            .name("dacos-last".into())
            .spawn(move || {
                crate::run::behind_the_music();
                let mut well = true;
                while let Ok(mut record) = inbox.recv() {
                    // Only the newest matters.
                    while let Ok(newer) = inbox.try_recv() {
                        record = newer;
                    }
                    let written = record.write(&path);
                    if let Err(why) = &written
                        && well
                    {
                        println!("  where you are cannot be kept ({why})");
                    }
                    well = written.is_ok();
                }
            })
            .ok();
        Keeper {
            records: Some(records),
            thread,
        }
    }

    pub fn keep(&self, record: Last) {
        if let Some(records) = &self.records {
            let _ = records.send(record);
        }
    }
}

impl Drop for Keeper {
    /// What was given to it last is on the card after this.
    fn drop(&mut self) {
        self.records = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Last {
        Last {
            volume: 34,
            bluetooth: Some(21),
            mode: PlayMode::Shuffle,
            from: PlayedFrom::Mix(2),
            tracks: [50, 60, 70, 80].into(),
            at: 2,
            position_ms: 83_000,
            order: [2, 0, 3, 1].into(),
            next: 1,
            extra: false,
        }
    }

    fn place(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("dacos-last-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder.join(name)
    }

    #[test]
    fn a_record_reads_back_and_half_a_one_is_none() {
        for from in [PlayedFrom::Library, PlayedFrom::Album, PlayedFrom::Mix(5)] {
            let record = Last { from, ..record() };
            assert_eq!(Last::parse(&record.to_text()), Some(record));
        }
        let empty = Last::default();
        assert_eq!(Last::parse(&empty.to_text()), Some(empty));

        let from_up_next = Last {
            next: 0,
            extra: true,
            ..record()
        };
        assert_eq!(Last::parse(&from_up_next.to_text()), Some(from_up_next));

        // One from when there was one volume for everything.
        let one = record().to_text().replace("bluetooth 21\n", "");
        assert_eq!(
            Last::parse(&one),
            Some(Last {
                bluetooth: None,
                ..record()
            })
        );

        // One from before there was Up Next.
        let old = record().to_text().replace("up 1 0\n", "added 1 3\n");
        assert_eq!(
            Last::parse(&old),
            Some(Last {
                next: 0,
                ..record()
            })
        );

        // Cut off anywhere, or spoilt: none, and no panic.
        let text = record().to_text();
        for end in 0..text.len() - 1 {
            assert_eq!(Last::parse(&text[..end]), None, "{end} bytes of it");
        }
        for (from, to) in [("at 2", "at 4"), ("volume 34", "volume 134"), ("60", "x")] {
            assert_eq!(Last::parse(&text.replace(from, to)), None, "{to}");
        }
    }

    #[test]
    fn power_that_goes_while_it_is_written_leaves_a_good_one() {
        let path = place("cut");
        let old = record();
        let new = Last {
            position_ms: 98_000,
            ..record()
        };
        old.write(&path).unwrap();
        // Gone in the middle of writing the new one.
        let text = new.to_text();
        std::fs::write(beside(&path), &text[..text.len() / 2]).unwrap();
        assert_eq!(Last::read(&path), Some(old));
        // Gone while the one took the other's place.
        std::fs::write(beside(&path), &text).unwrap();
        std::fs::write(&path, "").unwrap();
        assert_eq!(Last::read(&path), Some(new));
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(beside(&path)).unwrap();
        assert_eq!(Last::read(&path), None);
    }

    #[test]
    fn the_keeper_has_written_the_newest_when_it_is_gone() {
        let path = place("kept");
        let keeper = Keeper::start(path.clone());
        for position_ms in 0..200 {
            keeper.keep(Last {
                position_ms,
                ..record()
            });
        }
        drop(keeper);
        assert_eq!(Last::read(&path).unwrap().position_ms, 199);
    }

    #[test]
    fn tracks_that_are_gone_from_the_card_are_left_out() {
        let last = record();
        assert_eq!(last.of_those(|_| true), last);
        let without = last.of_those(|id| id != 60);
        assert_eq!(*without.tracks, [50, 70, 80]);
        assert_eq!((without.at, without.position_ms), (1, 83_000));
        assert_eq!(*without.order, [1, 0, 2]);
        assert_eq!(without.next, 1);
        assert_eq!(last.of_those(|id| id != 50).next, 0, "it was Up Next");
        // The one that was on.
        let without = last.of_those(|id| id != 70);
        assert_eq!(*without.tracks, [50, 60, 80]);
        assert_eq!((without.at, without.position_ms), (2, 0));
        assert!(last.of_those(|_| false).tracks.is_empty());
    }
}
