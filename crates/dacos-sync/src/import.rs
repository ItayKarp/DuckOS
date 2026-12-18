//! From history plays to an event log.
//!
//! Each play is matched to a library track, strictest rule first:
//!
//! 1. **Identifier:** the same ISRC or MusicBrainz recording id.
//! 2. **Exact:** the same artist and title after strict normalisation.
//! 3. **Loose:** the same after dropping edition notes ("Remastered 2011",
//!    "feat. X") and a leading "The".
//! 4. **Fuzzy:** same artist, title within a few typos.
//!
//! Matched plays become imported events. Unmatched plays are "ghosts": music
//! that was heard but is not in the library. They are kept apart, since the
//! event log can only refer to library tracks.

use std::collections::{BTreeMap, HashMap};

use dacos_events::{Context, Event, Kind};

use crate::history::{Ending, Play, Source};
use crate::libindex::{LibIndex, LibTrack};
use crate::normalize::{loose, similarity, strict};
use crate::timeutil::daypart;

/// Titles at least this similar (same artist) count as the same track.
const FUZZY_THRESHOLD: f32 = 0.85;
/// A duration within this many seconds counts as the same recording.
const DURATION_TOLERANCE_S: i64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum How {
    Identifier,
    Exact,
    Loose,
    Fuzzy,
}

fn loose_artist(name: &str) -> String {
    let l = loose(name);
    l.strip_prefix("the ").map(str::to_string).unwrap_or(l)
}

/// Finds the library track a play refers to.
pub struct Matcher<'a> {
    index: &'a LibIndex,
    by_isrc: HashMap<String, usize>,
    by_mbid: HashMap<String, usize>,
    by_strict: HashMap<(String, String), Vec<usize>>,
    by_loose: HashMap<(String, String), Vec<usize>>,
    /// Loose artist → (loose title, track position), for fuzzy matching.
    by_artist: HashMap<String, Vec<(String, usize)>>,
}

impl<'a> Matcher<'a> {
    pub fn new(index: &'a LibIndex) -> Matcher<'a> {
        let mut m = Matcher {
            index,
            by_isrc: HashMap::new(),
            by_mbid: HashMap::new(),
            by_strict: HashMap::new(),
            by_loose: HashMap::new(),
            by_artist: HashMap::new(),
        };
        for (pos, t) in index.tracks.iter().enumerate() {
            if !t.isrc.is_empty() {
                m.by_isrc.entry(t.isrc.to_ascii_uppercase()).or_insert(pos);
            }
            if !t.mb_recording.is_empty() {
                m.by_mbid
                    .entry(t.mb_recording.to_ascii_lowercase())
                    .or_insert(pos);
            }
            m.by_strict
                .entry((strict(&t.artist), strict(&t.title)))
                .or_default()
                .push(pos);
            let (artist, title) = (loose_artist(&t.artist), loose(&t.title));
            m.by_loose
                .entry((artist.clone(), title.clone()))
                .or_default()
                .push(pos);
            m.by_artist.entry(artist).or_default().push((title, pos));
        }
        m
    }

    /// Among several candidates, prefers the same album, then the same
    /// duration, then the lowest track id.
    fn pick(&self, candidates: &[usize], play: &Play) -> usize {
        let album = strict(&play.album);
        let score = |pos: usize| {
            let t = &self.index.tracks[pos];
            let same_album = !album.is_empty() && strict(&t.album) == album;
            let same_length = match (play.duration_ms, t.duration_s) {
                (Some(ms), s) if s > 0 => {
                    (i64::from(ms / 1000) - i64::from(s)).abs() <= DURATION_TOLERANCE_S
                }
                _ => false,
            };
            (same_album, same_length, std::cmp::Reverse(t.id))
        };
        candidates
            .iter()
            .copied()
            .max_by_key(|&pos| score(pos))
            .expect("candidates are never empty")
    }

    /// The matching track, and which rule found it.
    pub fn find(&self, play: &Play) -> Option<(&'a LibTrack, How)> {
        let track = |pos: usize| &self.index.tracks[pos];
        if !play.isrc.is_empty()
            && let Some(&pos) = self.by_isrc.get(&play.isrc.to_ascii_uppercase())
        {
            return Some((track(pos), How::Identifier));
        }
        if !play.mb_recording.is_empty()
            && let Some(&pos) = self.by_mbid.get(&play.mb_recording.to_ascii_lowercase())
        {
            return Some((track(pos), How::Identifier));
        }
        if let Some(candidates) = self
            .by_strict
            .get(&(strict(&play.artist), strict(&play.title)))
        {
            return Some((track(self.pick(candidates, play)), How::Exact));
        }
        let (artist, title) = (loose_artist(&play.artist), loose(&play.title));
        if let Some(candidates) = self.by_loose.get(&(artist.clone(), title.clone())) {
            return Some((track(self.pick(candidates, play)), How::Loose));
        }
        if title.is_empty() {
            return None;
        }
        let mut best: Option<(f32, usize)> = None;
        for (candidate, pos) in self.by_artist.get(&artist)? {
            let s = similarity(&title, candidate);
            if s >= FUZZY_THRESHOLD && best.is_none_or(|(b, _)| s > b) {
                best = Some((s, *pos));
            }
        }
        best.map(|(_, pos)| (track(pos), How::Fuzzy))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceCounts {
    pub plays: usize,
    pub by_identifier: usize,
    pub exact: usize,
    pub loose: usize,
    pub fuzzy: usize,
}

impl SourceCounts {
    pub fn matched(&self) -> usize {
        self.by_identifier + self.exact + self.loose + self.fuzzy
    }

    pub fn match_rate(&self) -> f32 {
        if self.plays == 0 {
            0.0
        } else {
            self.matched() as f32 / self.plays as f32
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ImportReport {
    pub sources: BTreeMap<Source, SourceCounts>,
    /// Unmatched artists with their play counts, most played first.
    pub unmatched_artists: Vec<(String, usize)>,
    /// Earliest and latest event time, if any event was written.
    pub period: Option<(u32, u32)>,
}

impl ImportReport {
    pub fn total(&self) -> SourceCounts {
        let mut total = SourceCounts::default();
        for c in self.sources.values() {
            total.plays += c.plays;
            total.by_identifier += c.by_identifier;
            total.exact += c.exact;
            total.loose += c.loose;
            total.fuzzy += c.fuzzy;
        }
        total
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImportOptions {
    /// Hours to add to UTC to get local time, for dayparts.
    pub utc_offset_hours: f32,
    /// Track length assumed when neither the library nor the history knows it.
    pub nominal_duration_s: u16,
}

impl Default for ImportOptions {
    fn default() -> Self {
        ImportOptions {
            utc_offset_hours: 0.0,
            nominal_duration_s: 240,
        }
    }
}

pub struct Imported<'a> {
    /// Events for matched plays, in time order, flagged as imported.
    pub events: Vec<Event>,
    /// Plays with no library track.
    pub ghosts: Vec<&'a Play>,
    pub report: ImportReport,
}

/// Longest time each track was heard to its natural end (or at all), as a
/// stand-in for its length when nothing better is known.
fn heard_lengths(plays: &[(&Play, u32)]) -> HashMap<u32, u32> {
    let mut finished: HashMap<u32, u32> = HashMap::new();
    let mut any: HashMap<u32, u32> = HashMap::new();
    for &(play, id) in plays {
        let Some(ms) = play.listened_ms else { continue };
        let slot = if play.ending == Ending::Finished {
            &mut finished
        } else {
            &mut any
        };
        let longest = slot.entry(id).or_default();
        *longest = (*longest).max(ms);
    }
    for (id, ms) in any {
        finished.entry(id).or_insert(ms);
    }
    finished
}

/// Matches `plays` against the library and builds the event log.
pub fn import<'a>(index: &LibIndex, plays: &'a [Play], options: &ImportOptions) -> Imported<'a> {
    let matcher = Matcher::new(index);
    let mut report = ImportReport::default();
    let mut matched: Vec<(&Play, u32)> = Vec::new();
    let mut ghosts: Vec<&Play> = Vec::new();
    let mut unmatched: HashMap<String, (String, usize)> = HashMap::new();

    for play in plays {
        let counts = report.sources.entry(play.source).or_default();
        counts.plays += 1;
        match matcher.find(play) {
            Some((track, how)) => {
                match how {
                    How::Identifier => counts.by_identifier += 1,
                    How::Exact => counts.exact += 1,
                    How::Loose => counts.loose += 1,
                    How::Fuzzy => counts.fuzzy += 1,
                }
                matched.push((play, track.id));
            }
            None => {
                let entry = unmatched
                    .entry(strict(&play.artist))
                    .or_insert_with(|| (play.artist.clone(), 0));
                entry.1 += 1;
                ghosts.push(play);
            }
        }
    }
    report.unmatched_artists = unmatched.into_values().collect();
    report
        .unmatched_artists
        .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let heard = heard_lengths(&matched);
    let library_length: HashMap<u32, u16> =
        index.tracks.iter().map(|t| (t.id, t.duration_s)).collect();
    let mut events: Vec<Event> = matched
        .iter()
        .filter_map(|&(play, id)| {
            let time = u32::try_from(play.start).ok()?;
            let seconds = |ms: u32| (ms / 1000).min(u32::from(u16::MAX)) as u16;
            let duration_s = match library_length.get(&id) {
                Some(&s) if s > 0 => s,
                _ => play
                    .duration_ms
                    .or(heard.get(&id).copied())
                    .map(seconds)
                    .filter(|&s| s > 0)
                    .unwrap_or(options.nominal_duration_s),
            };
            // A scrobble says the track was heard; count it as heard through.
            let listened_s = play.listened_ms.map_or(duration_s, seconds);
            let (part, weekend) = daypart(play.start, options.utc_offset_hours);
            let mut event = Event::play(
                id,
                time,
                listened_s,
                duration_s,
                match play.ending {
                    Ending::Scrobbled => Kind::Scrobbled,
                    Ending::Finished => Kind::Finished,
                    Ending::Skipped => Kind::Skipped,
                    Ending::Replaced => Kind::Replaced,
                    Ending::Stopped => Kind::Stopped,
                    Ending::Failed => Kind::Failed,
                },
            );
            event.imported = true;
            event.user_started = play.user_started;
            // A shuffled stream was not chosen track by track.
            event.context = if play.shuffle {
                Context::ShuffleAll
            } else {
                Context::None
            };
            event.daypart = part;
            event.weekend = weekend;
            Some(event)
        })
        .collect();
    events.sort_by_key(|e| e.time);
    report.period = events
        .first()
        .zip(events.last())
        .map(|(a, b)| (a.time, b.time));

    Imported {
        events,
        ghosts,
        report,
    }
}

/// Builds a stand-in library from history: every distinct track that was
/// played becomes a library track.
///
/// This lets the recommender be replayed against real listening before any
/// music files exist. It is not a substitute for the real library: it only
/// contains what was played, so there is nothing "owned but unheard", and
/// without genre tags (only Music.app has them) albums can only be grouped by
/// artist.
pub fn library_from_plays(plays: &[Play]) -> LibIndex {
    struct Seen<'a> {
        first: &'a Play,
        albums: BTreeMap<&'a str, usize>,
        longest_ms: u32,
        longest_finished_ms: u32,
    }
    let mut seen: BTreeMap<(String, String), Seen> = BTreeMap::new();
    for play in plays {
        if play.artist.is_empty() || play.title.is_empty() {
            continue;
        }
        let key = (loose_artist(&play.artist), loose(&play.title));
        let entry = seen.entry(key).or_insert_with(|| Seen {
            first: play,
            albums: BTreeMap::new(),
            longest_ms: 0,
            longest_finished_ms: 0,
        });
        if !play.album.is_empty() {
            *entry.albums.entry(play.album.as_str()).or_default() += 1;
        }
        let ms = play.duration_ms.or(play.listened_ms).unwrap_or(0);
        entry.longest_ms = entry.longest_ms.max(ms);
        if matches!(play.ending, Ending::Finished | Ending::Scrobbled) || play.duration_ms.is_some()
        {
            entry.longest_finished_ms = entry.longest_finished_ms.max(ms);
        }
    }

    let mut tracks: Vec<LibTrack> = seen
        .into_values()
        .map(|s| {
            // The album named most often; ties go to the alphabetically first.
            let album = s
                .albums
                .iter()
                .max_by_key(|&(name, &n)| (n, std::cmp::Reverse(*name)))
                .map(|(name, _)| *name);
            let ms = if s.longest_finished_ms > 0 {
                s.longest_finished_ms
            } else {
                s.longest_ms
            };
            LibTrack {
                artist: s.first.artist.clone(),
                album: album.unwrap_or("").to_string(),
                title: s.first.title.clone(),
                duration_s: (ms / 1000).min(u32::from(u16::MAX)) as u16,
                year: s.first.year,
                genres: if s.first.genre.is_empty() {
                    Vec::new()
                } else {
                    vec![s.first.genre.clone()]
                },
                isrc: s.first.isrc.clone(),
                mb_recording: s.first.mb_recording.clone(),
                ..LibTrack::default()
            }
        })
        .collect();
    tracks.sort_by(|a, b| {
        (strict(&a.artist), strict(&a.album), strict(&a.title)).cmp(&(
            strict(&b.artist),
            strict(&b.album),
            strict(&b.title),
        ))
    });
    for (n, track) in tracks.iter_mut().enumerate() {
        track.id = n as u32 + 1;
    }
    LibIndex { tracks }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: u32, artist: &str, album: &str, title: &str, duration_s: u16) -> LibTrack {
        LibTrack {
            id,
            artist: artist.into(),
            album: album.into(),
            title: title.into(),
            duration_s,
            ..LibTrack::default()
        }
    }

    fn library() -> LibIndex {
        let mut roads = track(1, "Portishead", "Dummy", "Roads", 305);
        roads.isrc = "GBAAA9400001".into();
        roads.mb_recording = "AAAA-1111".into();
        LibIndex {
            tracks: vec![
                roads,
                track(2, "Portishead", "Roseland NYC Live", "Roads", 351),
                track(3, "The Beatles", "Abbey Road", "Come Together", 259),
                track(4, "Björk", "Homogenic", "Jóga", 305),
                track(5, "Massive Attack", "Mezzanine", "Teardrop", 330),
                track(
                    6,
                    "David Bowie",
                    "\"Heroes\"",
                    "\"Heroes\" - 2017 Remaster",
                    371,
                ),
            ],
        }
    }

    fn scrobble(artist: &str, title: &str) -> Play {
        Play::scrobble(Source::LastFm, 1_680_000_000, artist, title, "")
    }

    fn found(m: &Matcher, play: &Play) -> Option<(u32, How)> {
        m.find(play).map(|(t, how)| (t.id, how))
    }

    #[test]
    fn matching_rules_in_order() {
        let lib = library();
        let m = Matcher::new(&lib);

        let mut by_isrc = scrobble("Someone Else", "Another Name");
        by_isrc.isrc = "gbaaa9400001".into();
        assert_eq!(found(&m, &by_isrc), Some((1, How::Identifier)));
        let mut by_mbid = scrobble("Someone Else", "Another Name");
        by_mbid.mb_recording = "aaaa-1111".into();
        assert_eq!(found(&m, &by_mbid), Some((1, How::Identifier)));

        assert_eq!(found(&m, &scrobble("BJORK", "Joga")), Some((4, How::Exact)));
        assert_eq!(
            found(&m, &scrobble("Beatles", "Come Together - Remastered 2009")),
            Some((3, How::Loose))
        );
        assert_eq!(
            found(&m, &scrobble("David Bowie", "Heroes")),
            Some((6, How::Loose))
        );
        assert_eq!(
            found(
                &m,
                &scrobble("Massive Attack", "Teardrop (feat. Elizabeth Fraser)")
            ),
            Some((5, How::Loose))
        );
        assert_eq!(
            found(&m, &scrobble("Massive Attack", "Teardrops")),
            Some((5, How::Fuzzy))
        );

        assert_eq!(
            found(&m, &scrobble("Massive Attack", "Angel")),
            None,
            "a different song"
        );
        assert_eq!(
            found(&m, &scrobble("Nobody", "Teardrop")),
            None,
            "a different artist"
        );
    }

    #[test]
    fn ambiguous_titles_prefer_the_album_then_the_length() {
        let lib = library();
        let m = Matcher::new(&lib);
        let mut live = scrobble("Portishead", "Roads");
        live.album = "Roseland NYC Live".into();
        assert_eq!(found(&m, &live), Some((2, How::Exact)));

        let mut by_length = scrobble("Portishead", "Roads");
        by_length.duration_ms = Some(350_000);
        assert_eq!(found(&m, &by_length), Some((2, How::Exact)));

        assert_eq!(
            found(&m, &scrobble("Portishead", "Roads")),
            Some((1, How::Exact)),
            "otherwise the lowest id"
        );
    }

    #[test]
    fn import_builds_time_ordered_imported_events_and_keeps_ghosts() {
        let lib = library();
        let mut skip = scrobble("Portishead", "Roads");
        skip.source = Source::Spotify;
        skip.start = 1_680_000_500;
        skip.listened_ms = Some(9_000);
        skip.ending = Ending::Skipped;
        skip.shuffle = true;
        let mut early = scrobble("Massive Attack", "Teardrop");
        early.start = 1_679_000_000;
        early.user_started = true;
        let plays = vec![skip, scrobble("Unknown Artist", "Unknown Song"), early];

        let imported = import(&lib, &plays, &ImportOptions::default());
        assert_eq!(imported.ghosts.len(), 1);
        assert_eq!(
            imported.report.unmatched_artists,
            vec![("Unknown Artist".to_string(), 1)]
        );
        assert_eq!(imported.report.total().plays, 3);
        assert!((imported.report.total().match_rate() - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(imported.report.sources[&Source::Spotify].exact, 1);
        assert_eq!(imported.report.period, Some((1_679_000_000, 1_680_000_500)));

        let [first, second] = imported.events.as_slice() else {
            panic!("two events")
        };
        assert_eq!(first.subject, 5, "sorted by time");
        assert!(first.imported && first.user_started);
        assert_eq!(
            (first.listened_s, first.duration_s),
            (330, 330),
            "a scrobble counts as heard through"
        );
        assert_eq!(
            first.kind,
            Kind::Scrobbled,
            "a scrobble keeps its own ending"
        );
        assert_eq!(first.context, Context::None);

        assert_eq!(second.subject, 1);
        assert_eq!((second.listened_s, second.duration_s), (9, 305));
        assert_eq!(second.kind, Kind::Skipped);
        assert_eq!(second.context, Context::ShuffleAll);
    }

    #[test]
    fn unknown_lengths_fall_back_to_what_was_heard_then_to_a_nominal_length() {
        let lib = LibIndex {
            tracks: vec![track(1, "A", "", "One", 0), track(2, "A", "", "Two", 0)],
        };
        let mut full = scrobble("A", "One");
        full.listened_ms = Some(200_000);
        let mut partial = scrobble("A", "One");
        partial.start += 1_000;
        partial.listened_ms = Some(20_000);
        partial.ending = Ending::Skipped;
        let plays = vec![full, partial, scrobble("A", "Two")];
        let imported = import(&lib, &plays, &ImportOptions::default());
        let one: Vec<&Event> = imported.events.iter().filter(|e| e.subject == 1).collect();
        assert!(
            one.iter().all(|e| e.duration_s == 200),
            "the longest finished play stands in for the length"
        );
        let two = imported.events.iter().find(|e| e.subject == 2).unwrap();
        assert_eq!((two.listened_s, two.duration_s), (240, 240));
    }

    #[test]
    fn a_stand_in_library_has_one_track_per_distinct_song() {
        let mut a = scrobble("Portishead", "Roads");
        a.album = "Dummy".into();
        a.listened_ms = Some(305_000);
        let mut b = scrobble("portishead", "Roads - Remastered");
        b.album = "Dummy".into();
        b.listened_ms = Some(10_000);
        b.ending = Ending::Skipped;
        let mut c = scrobble("Portishead", "Roads");
        c.album = "Roseland NYC Live".into();
        let d = scrobble("Massive Attack", "Teardrop");
        let plays = vec![a, b, c, d];

        let lib = library_from_plays(&plays);
        assert_eq!(lib.tracks.len(), 2);
        assert_eq!(
            lib.tracks[0].artist, "Massive Attack",
            "sorted by artist, so ids do not depend on play order"
        );
        assert_eq!(lib.tracks[0].id, 1);
        let roads = &lib.tracks[1];
        assert_eq!((roads.album.as_str(), roads.duration_s), ("Dummy", 305));

        // Every play matches the library built from it.
        let imported = import(&lib, &plays, &ImportOptions::default());
        assert!(imported.ghosts.is_empty());
        let mut reversed = plays.clone();
        reversed.reverse();
        assert_eq!(
            library_from_plays(&reversed)
                .tracks
                .iter()
                .map(|t| &t.title)
                .collect::<Vec<_>>()
                .len(),
            2
        );
    }
}
