//! The listening log: every play, written as it ends, and what the listener
//! said about songs.
//!
//! The audio thread says how each track's playing ended ([`Played`]); this
//! turns that into the 16-byte record of `dacos-events` and appends it to
//! the log the recommender reads (docs/recommendation-engine.md §2.2). It is
//! the one dataset that cannot be made again, so it is written at once and
//! pushed to the card at every track boundary. A like or a hide
//! ([`Said`]) goes in the same log, as it is said.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use dacos_audio::{End, Played};
use dacos_events::{Context, Daypart, Event, EventLog, Kind, Reader, Route};
use dacos_ui_model::{PlayedFrom, Said, kinds};

/// Plays from before this, on a clock that was never set, are logged all the
/// same, marked, and the recommender does not date them.
pub const CLOCK_FLOOR: u32 = dacos_ui_model::clock::FLOOR;

const DAY: i64 = 86_400;

/// What the audio thread does not know about a play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct About {
    pub track: u32,
    /// The length the library has for it, for a file the decoder could not
    /// measure.
    pub known_length_ms: u32,
    pub from: PlayedFrom,
    /// It was put into the queue by hand, so it is not from there.
    pub added: bool,
    /// The listener chose this track, as opposed to it coming up next.
    pub user_started: bool,
    pub utc_offset_s: i32,
}

/// The record for one play.
pub fn event_for(played: &Played, about: &About) -> Event {
    let time = played
        .started
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().min(u64::from(u32::MAX)) as u32);
    let length_ms = if played.length_ms > 0 {
        played.length_ms
    } else {
        about.known_length_ms
    };
    let kind = match played.end {
        End::Finished => Kind::Finished,
        End::Skipped => Kind::Skipped,
        End::Replaced => Kind::Replaced,
        End::Stopped => Kind::Stopped,
        End::Failed(_) => Kind::Failed,
    };
    // Whole seconds heard, rounded down: the skip rules ask "under 2 s?"
    // and must not be told 2 for 1.9.
    let listened_s = (played.played_ms / 1000).min(u32::from(u16::MAX)) as u16;
    let duration_s = ((length_ms + 500) / 1000).min(u32::from(u16::MAX)) as u16;
    let (context, context_id) = match about.from {
        _ if about.added => (Context::Queue, 0),
        // The whole library shuffled: what came up says nothing about what
        // goes with what (docs/recommendation-engine.md).
        PlayedFrom::Library if played.shuffled && !about.user_started => (Context::ShuffleAll, 0),
        PlayedFrom::Library => (Context::None, 0),
        PlayedFrom::Album => (Context::Album, 0),
        PlayedFrom::Mix(slot) => (Context::Mix, slot),
    };
    let (daypart, weekend) = local_parts(time, about.utc_offset_s);
    Event {
        context,
        context_id,
        // Which socket the earphones are in is not read yet.
        route: Route::Other,
        daypart,
        weekend,
        clock_untrusted: time < CLOCK_FLOOR,
        user_started: about.user_started,
        ..Event::play(about.track, time, listened_s, duration_s, kind)
    }
}

/// The record for something said about `track` at `time`. An artist is
/// named by the song it was hidden from.
pub fn feedback_for(track: u32, said: Said, time: u32, utc_offset_s: i32) -> Event {
    let kind = match said {
        Said::Like => Kind::Like,
        Said::Unlike => Kind::Unlike,
        Said::HideSong => Kind::HideTrack,
        Said::ShowSong => Kind::UnhideTrack,
        Said::HideArtist => Kind::HideArtist,
        Said::ShowArtist => Kind::UnhideArtist,
        Said::NotForMix(_) => Kind::NotForMix,
        Said::SongIs(_) => Kind::SongIs,
        Said::ArtistIs(_) => Kind::ArtistIs,
    };
    let (context, context_id) = match said {
        Said::NotForMix(slot) => (Context::Mix, slot),
        Said::SongIs(kind) | Said::ArtistIs(kind) => (Context::None, kind.unwrap_or(0)),
        _ => (Context::None, 0),
    };
    let (daypart, weekend) = local_parts(time, utc_offset_s);
    Event {
        context,
        context_id,
        daypart,
        weekend,
        clock_untrusted: time < CLOCK_FLOOR,
        user_started: true,
        ..Event::feedback(track, time, kind)
    }
}

/// What a record says about a song, if it is something said rather than a
/// play: the other way round from [`feedback_for`].
pub fn said(event: &Event) -> Option<(u32, Said)> {
    let said = match event.kind {
        Kind::Like => Said::Like,
        Kind::Unlike => Said::Unlike,
        Kind::HideTrack => Said::HideSong,
        Kind::UnhideTrack => Said::ShowSong,
        Kind::HideArtist => Said::HideArtist,
        Kind::UnhideArtist => Said::ShowArtist,
        Kind::NotForMix => Said::NotForMix(event.context_id),
        Kind::SongIs => Said::SongIs((event.context_id > 0).then_some(event.context_id)),
        Kind::ArtistIs => Said::ArtistIs((event.context_id > 0).then_some(event.context_id)),
        _ => return None,
    };
    Some((event.subject, said))
}

/// The part of the day and whether it is the weekend (Saturday or Sunday,
/// as the history importer has it), in local time.
fn local_parts(time: u32, utc_offset_s: i32) -> (Daypart, bool) {
    let local = i64::from(time) + i64::from(utc_offset_s);
    let hour = local.rem_euclid(DAY) / 3600;
    // 1970-01-01 was a Thursday; 0 = Monday.
    let weekday = (local.div_euclid(DAY) + 3).rem_euclid(7);
    (Daypart::from_local_hour(hour as u8), weekday >= 5)
}

/// One line about a record, for the run's printout.
pub fn describe(event: &Event) -> String {
    if let Some((track, said)) = said(event) {
        let what = match said {
            Said::Like => "liked".to_string(),
            Said::Unlike => "no longer liked".to_string(),
            Said::HideSong => "hidden".to_string(),
            Said::ShowSong => "shown again".to_string(),
            Said::HideArtist => "its artist hidden".to_string(),
            Said::ShowArtist => "its artist shown again".to_string(),
            Said::NotForMix(slot) => format!("not for mix {slot}"),
            Said::SongIs(kind) => format!("is {}", kinds::said(kind)),
            Said::ArtistIs(kind) => format!("is by an artist who is {}", kinds::said(kind)),
        };
        return format!("track {track} {what}");
    }
    let how = match event.kind {
        Kind::Finished => "finished",
        Kind::Skipped => "skipped",
        Kind::Replaced => "replaced",
        Kind::Stopped => "stopped",
        Kind::Failed => "failed",
        _ => "other",
    };
    let from = match event.context {
        Context::Mix => format!(", from mix {}", event.context_id),
        Context::Album => ", from an album".to_string(),
        Context::Queue => ", added to the queue".to_string(),
        _ => String::new(),
    };
    format!(
        "track {} {how} after {} of {} s{from}{}{}",
        event.subject,
        event.listened_s,
        event.duration_s,
        if event.user_started { ", chosen" } else { "" },
        if event.clock_untrusted {
            ", clock not set"
        } else {
            ""
        },
    )
}

/// The records in the log at `path`, oldest first. No file is no records.
pub fn read(path: &Path) -> Result<Vec<Event>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let problem = |e: std::io::Error| format!("{}: {e}", path.display());
    Reader::open(path)
        .map_err(problem)?
        .collect::<std::io::Result<Vec<Event>>>()
        .map_err(problem)
}

/// The log, open for adding to.
///
/// What cannot be written waits, and is written as soon as it can be. So that
/// it outlives a player that is turned off meanwhile, it is also put into the
/// player's own memory, if there is a place for it there.
pub struct PlayLog {
    /// Nothing after it could not be written.
    log: Option<EventLog>,
    path: PathBuf,
    /// Records that are on the card for certain.
    kept: u64,
    /// Those after them, and how many of these the open log was given.
    waiting: Vec<Event>,
    given: usize,
    /// Where they are put when they have to wait, and whether they are there.
    aside: Option<PathBuf>,
    put_aside: bool,
    /// Whether what is written gets to the card.
    writable: Box<dyn Fn(&Path) -> bool>,
}

impl PlayLog {
    /// Opens the log at `path`, making it (and its folder) if need be.
    pub fn open(path: &Path) -> Result<PlayLog, String> {
        let problem = |e: std::io::Error| format!("{}: {e}", path.display());
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(problem)?;
        }
        let log = EventLog::open(path).map_err(problem)?;
        Ok(PlayLog {
            kept: log.len().map_err(problem)?,
            log: Some(log),
            path: path.to_path_buf(),
            waiting: Vec::new(),
            given: 0,
            aside: None,
            put_aside: false,
            writable: Box::new(crate::card::is_writable),
        })
    }

    /// Asks `writable` instead of the system.
    #[cfg(test)]
    pub fn on_card(mut self, writable: impl Fn() -> bool + 'static) -> PlayLog {
        self.writable = Box::new(move |_| writable());
        self
    }

    /// Has records that wait put into `folder`, and takes up those left
    /// there by the DACOS before, which are returned.
    ///
    /// Their file has the length of the log they follow in its name. So they
    /// are added once and not twice, and not to the log of another card.
    pub fn putting_aside(mut self, folder: &Path) -> (PlayLog, Vec<Event>) {
        self.aside = Some(folder.to_path_buf());
        let left = self.aside_file().filter(|file| file.exists());
        let Some(left) = left else {
            return (self, Vec::new());
        };
        match read(&left) {
            Ok(events) => {
                self.waiting.clone_from(&events);
                self.put_aside = true;
                match self.sync() {
                    Ok(()) => println!("events   {} that had to wait are in the log", events.len()),
                    Err(why) => println!("events   {} still have to wait ({why})", events.len()),
                }
                (self, events)
            }
            Err(why) => {
                println!("events   what had to wait cannot be read ({why})");
                (self, Vec::new())
            }
        }
    }

    fn aside_file(&self) -> Option<PathBuf> {
        let folder = self.aside.as_ref()?;
        Some(folder.join(format!("plays-after-{}", self.kept)))
    }

    /// Adds a record. If that fails it waits: it is not to be added again.
    pub fn write(&mut self, event: &Event) -> Result<(), String> {
        self.waiting.push(*event);
        self.give().map_err(|why| self.wait(why))
    }

    /// Pushes what was written to the card, and what had to wait. Called at
    /// each track boundary, so a power cut loses at most the play in
    /// progress.
    pub fn sync(&mut self) -> Result<(), String> {
        if self.waiting.is_empty() {
            return Ok(());
        }
        let went = self.give().and_then(|()| self.push());
        went.map_err(|why| self.wait(why))?;
        if std::mem::take(&mut self.put_aside)
            && let Some(file) = self.aside_file()
        {
            let _ = std::fs::remove_file(file);
        }
        self.kept += self.waiting.len() as u64;
        self.waiting.clear();
        self.given = 0;
        Ok(())
    }

    /// Records that are not on the card yet.
    #[cfg(test)]
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Gives the log what it has not been given yet, opening it again if
    /// need be.
    fn give(&mut self) -> Result<(), String> {
        self.look()?;
        let problem = |e: std::io::Error| format!("{}: {e}", self.path.display());
        let log = match &mut self.log {
            Some(log) => log,
            None => {
                // One that is gone is not made anew: the card is.
                if !self.path.exists() {
                    return Err(format!("{}: it is gone", self.path.display()));
                }
                let log = EventLog::open(&self.path).map_err(problem)?;
                // Some may have got there before it failed.
                let there = log.len().map_err(problem)?.checked_sub(self.kept);
                let there = there.filter(|&there| there <= self.waiting.len() as u64);
                let Some(there) = there else {
                    return Err(format!("{}: it is another log", self.path.display()));
                };
                self.given = there as usize;
                self.log.insert(log)
            }
        };
        while let Some(event) = self.waiting.get(self.given) {
            log.append(event).map_err(problem)?;
            self.given += 1;
        }
        Ok(())
    }

    fn push(&self) -> Result<(), String> {
        if let Some(log) = &self.log {
            log.sync()
                .map_err(|e| format!("{}: {e}", self.path.display()))?;
        }
        // It may have stopped being written just now, and no error says so.
        self.look()
    }

    fn look(&self) -> Result<(), String> {
        if (self.writable)(&self.path) {
            Ok(())
        } else {
            Err("the card is read-only".to_string())
        }
    }

    /// After a failure: `why` is handed on.
    fn wait(&mut self, why: String) -> String {
        self.log = None;
        if let Some(file) = self.aside_file() {
            match write_whole(&file, &self.waiting) {
                Ok(()) => self.put_aside = true,
                Err(why) => println!("  what waits cannot be put aside ({why})"),
            }
        }
        why
    }
}

/// Writes a log with just these records, in the place of any there.
fn write_whole(file: &Path, events: &[Event]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let beside = file.with_extension("tmp");
    if beside.exists() {
        std::fs::remove_file(&beside)?;
    }
    let mut log = EventLog::open(&beside)?;
    for event in events {
        log.append(event)?;
    }
    log.sync()?;
    std::fs::rename(&beside, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_about_a_song_is_read_back_as_it_was_said() {
        let all = [
            Said::Like,
            Said::Unlike,
            Said::HideSong,
            Said::ShowSong,
            Said::HideArtist,
            Said::ShowArtist,
            Said::NotForMix(3),
            Said::SongIs(Some(1)),
            Said::SongIs(None),
            Said::ArtistIs(Some(16)),
            Said::ArtistIs(None),
        ];
        for said_now in all {
            let event = feedback_for(42, said_now, CLOCK_FLOOR + 100, 7_200);
            assert_eq!(said(&event), Some((42, said_now)));
            assert!(!event.kind.is_play());
            assert!(!event.clock_untrusted);
            // Through the bytes on the card and back.
            let bytes = event.encode();
            assert_eq!(said(&Event::decode(&bytes)), Some((42, said_now)));
        }
        let mine = feedback_for(42, Said::NotForMix(3), CLOCK_FLOOR + 100, 0);
        assert_eq!((mine.context, mine.context_id), (Context::Mix, 3));
        assert!(said(&Event::play(42, 1, 1, 1, Kind::Skipped)).is_none());
        assert_eq!(describe(&mine), "track 42 not for mix 3");
    }

    use std::time::Duration;

    // 2026-12-19 (a Saturday) 21:30:00 UTC.
    const SATURDAY_NIGHT: u32 = 1_797_715_800;

    fn played(played_ms: u32, length_ms: u32, end: End) -> Played {
        Played {
            play: 1,
            index: 0,
            path: "a.flac".into(),
            started: UNIX_EPOCH + Duration::from_secs(u64::from(SATURDAY_NIGHT)),
            played_ms,
            length_ms,
            shuffled: false,
            end,
        }
    }

    fn about(from: PlayedFrom, user_started: bool) -> About {
        About {
            track: 77,
            known_length_ms: 200_000,
            from,
            added: false,
            user_started,
            utc_offset_s: 0,
        }
    }

    #[test]
    fn only_what_shuffle_brought_up_from_the_library_is_marked_as_shuffled() {
        let mut play = played(200_000, 200_000, End::Finished);
        let context = |play: &Played, from, chosen| event_for(play, &about(from, chosen)).context;
        assert_eq!(context(&play, PlayedFrom::Library, false), Context::None);
        play.shuffled = true;
        assert_eq!(
            context(&play, PlayedFrom::Library, false),
            Context::ShuffleAll
        );
        assert_eq!(context(&play, PlayedFrom::Library, true), Context::None);
        assert_eq!(context(&play, PlayedFrom::Album, false), Context::Album);
        assert_eq!(context(&play, PlayedFrom::Mix(2), false), Context::Mix);
    }

    #[test]
    fn a_play_becomes_a_record() {
        let e = event_for(
            &played(214_900, 215_400, End::Finished),
            &about(PlayedFrom::Mix(3), true),
        );
        assert_eq!((e.subject, e.time), (77, SATURDAY_NIGHT));
        assert_eq!(
            (e.listened_s, e.duration_s),
            (214, 215),
            "heard is rounded down, the length to the nearest second"
        );
        assert_eq!(e.kind, Kind::Finished);
        assert_eq!((e.context, e.context_id), (Context::Mix, 3));
        assert!(e.user_started && !e.imported && !e.clock_untrusted);
        assert_eq!((e.daypart, e.weekend), (Daypart::Evening, true));
        assert_eq!(e.route, Route::Other);
        // It survives the 16 bytes.
        assert_eq!(Event::decode(&e.encode()), e);
    }

    #[test]
    fn every_ending_has_its_kind() {
        for (end, kind) in [
            (End::Finished, Kind::Finished),
            (End::Skipped, Kind::Skipped),
            (End::Replaced, Kind::Replaced),
            (End::Stopped, Kind::Stopped),
            (End::Failed("no such file".into()), Kind::Failed),
        ] {
            let e = event_for(&played(1_900, 0, end), &about(PlayedFrom::Album, false));
            assert_eq!(e.kind, kind);
            assert_eq!(e.listened_s, 1, "1.9 s is under 2 s");
            assert_eq!(e.duration_s, 200, "the library's length fills in");
            assert_eq!((e.context, e.context_id), (Context::Album, 0));
            assert!(!e.user_started);
        }
        let e = event_for(
            &played(0, 1_000, End::Skipped),
            &about(PlayedFrom::Library, true),
        );
        assert_eq!(e.context, Context::None);
        // A track started again with Previous was heard for longer than it is.
        let e = event_for(
            &played(250_000, 200_000, End::Finished),
            &about(PlayedFrom::Library, true),
        );
        assert_eq!((e.listened_s, e.duration_s), (250, 200));
        assert_eq!(e.fraction(), 1.0);
    }

    #[test]
    fn the_time_of_day_is_local_and_an_unset_clock_is_marked() {
        // Two and a half hours east, 21:30 on Saturday is Sunday, at night.
        let mut east = about(PlayedFrom::Library, true);
        east.utc_offset_s = 9_000;
        let e = event_for(&played(10_000, 60_000, End::Skipped), &east);
        assert_eq!((e.daypart, e.weekend), (Daypart::Night, true));
        // Two days and twelve hours on: Tuesday morning.
        let mut tuesday = played(10_000, 60_000, End::Skipped);
        tuesday.started += Duration::from_secs(2 * 86_400 + 12 * 3600);
        let e = event_for(&tuesday, &about(PlayedFrom::Library, true));
        assert_eq!((e.daypart, e.weekend), (Daypart::Morning, false));

        // A clock that was never set: the player's own reads March 2020.
        let mut unset = played(10_000, 60_000, End::Skipped);
        unset.started = UNIX_EPOCH + Duration::from_secs(1_583_100_000);
        let e = event_for(&unset, &about(PlayedFrom::Library, true));
        assert!(e.clock_untrusted);
        assert_eq!(e.time, 1_583_100_000, "the time is kept as it was read");
        assert!(describe(&e).ends_with("clock not set"));
    }

    #[test]
    fn the_log_is_written_and_read_back() {
        let folder = std::env::temp_dir().join(format!("dacos-playlog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join(".dacos").join("events.log");
        assert_eq!(read(&path).unwrap(), [], "no file yet");

        let first = event_for(
            &played(215_000, 215_000, End::Finished),
            &about(PlayedFrom::Mix(1), true),
        );
        let second = event_for(
            &played(4_000, 180_000, End::Skipped),
            &about(PlayedFrom::Mix(1), false),
        );
        let mut log = PlayLog::open(&path).unwrap();
        log.write(&first).unwrap();
        log.sync().unwrap();
        drop(log);
        // Opened again, it carries on where it stopped.
        let mut log = PlayLog::open(&path).unwrap();
        log.write(&second).unwrap();
        drop(log);
        assert_eq!(read(&path).unwrap(), [first, second]);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 16 + 2 * 16);
        assert_eq!(
            describe(&first),
            "track 77 finished after 215 of 215 s, from mix 1, chosen"
        );
        assert_eq!(
            describe(&second),
            "track 77 skipped after 4 of 180 s, from mix 1"
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A log on a card that can be made read-only, in a folder of its own.
    fn on_a_card(name: &str) -> (PathBuf, PathBuf, std::rc::Rc<std::cell::Cell<bool>>) {
        let folder = std::env::temp_dir().join(format!("dacos-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let log = folder.join("card/.dacos/events.log");
        (folder, log, std::rc::Rc::new(std::cell::Cell::new(true)))
    }

    fn open_on(path: &Path, writable: &std::rc::Rc<std::cell::Cell<bool>>) -> PlayLog {
        let writable = writable.clone();
        PlayLog::open(path).unwrap().on_card(move || writable.get())
    }

    fn play(track: u32) -> Event {
        Event::play(track, SATURDAY_NIGHT + track, 100, 200, Kind::Finished)
    }

    #[test]
    fn plays_wait_while_the_card_is_read_only_and_are_written_after() {
        let (folder, path, writable) = on_a_card("wait");
        let mut log = open_on(&path, &writable);
        log.write(&play(1)).unwrap();
        log.sync().unwrap();
        // Written, but the card went before it was pushed there: the file
        // has it, and it is not to be there twice.
        log.write(&play(2)).unwrap();
        writable.set(false);
        assert!(log.sync().is_err());
        assert!(log.write(&play(3)).is_err());
        assert!(log.sync().is_err(), "again and again");
        assert_eq!(log.waiting(), 2);
        writable.set(true);
        log.sync().unwrap();
        assert_eq!(log.waiting(), 0);
        log.write(&play(4)).unwrap();
        log.sync().unwrap();
        assert_eq!(read(&path).unwrap(), [1, 2, 3, 4].map(play));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn plays_that_wait_outlive_a_player_that_is_turned_off() {
        let (folder, path, writable) = on_a_card("aside");
        let own = folder.join("own");
        let (mut log, left) = open_on(&path, &writable).putting_aside(&own);
        assert!(left.is_empty());
        log.write(&play(1)).unwrap();
        log.sync().unwrap();
        assert!(!own.exists(), "nothing had to wait");
        writable.set(false);
        assert!(log.write(&play(2)).is_err());
        assert!(log.write(&play(3)).is_err());
        drop(log);
        assert_eq!(read(&path).unwrap(), [play(1)]);

        // Another card was put in: they are not for its log.
        writable.set(true);
        let other = folder.join("other/events.log");
        let (_, left) = open_on(&other, &writable).putting_aside(&own);
        assert!(left.is_empty());

        let (mut log, left) = open_on(&path, &writable).putting_aside(&own);
        assert_eq!(left, [2, 3].map(play));
        assert_eq!(read(&path).unwrap(), [1, 2, 3].map(play));
        assert_eq!(std::fs::read_dir(&own).unwrap().count(), 0);
        log.write(&play(4)).unwrap();
        log.sync().unwrap();
        drop(log);
        let (_, left) = open_on(&path, &writable).putting_aside(&own);
        assert!(left.is_empty(), "once and not twice");
        assert_eq!(read(&path).unwrap(), [1, 2, 3, 4].map(play));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn plays_that_wait_do_not_go_to_another_cards_log() {
        let (folder, path, writable) = on_a_card("other");
        let mut log = open_on(&path, &writable);
        for track in 1..=5 {
            log.write(&play(track)).unwrap();
        }
        log.sync().unwrap();
        writable.set(false);
        assert!(log.write(&play(6)).is_err());
        writable.set(true);
        std::fs::remove_file(&path).unwrap();
        assert!(log.sync().is_err());
        assert!(!path.exists(), "it is not made anew");
        drop(PlayLog::open(&path).unwrap());
        assert!(log.sync().is_err());
        assert_eq!(read(&path).unwrap(), []);
        assert_eq!(log.waiting(), 1);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
