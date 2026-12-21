//! The same song stored twice.
//!
//! A card often holds one file in two places: under its artist, and again in
//! a folder somebody made as a playlist. Both are files, so both get a line
//! and an id in the index. Listed twice and offered twice in a mix, they are
//! one song to the listener.
//!
//! Two tracks are copies when their tags name the same artist, title, album,
//! disc and track number, and they run for the same time to within two
//! seconds or are the same size to the byte. So the same album track as FLAC
//! and as MP3 counts as one song; a live version, a remaster with its own
//! title, or the same song on another album does not.
//!
//! One of the copies is **kept** and stands for the others: the one with the
//! lowest id among those whose files are present. Ids never change, so the
//! kept one stays the kept one for as long as its file is there.

use std::collections::HashMap;

use dacos_events::Event;

use crate::libindex::{LibIndex, LibTrack};
use crate::normalize::strict;

/// Durations this close are the same recording.
const SAME_LENGTH_S: u16 = 2;

/// Which tracks are copies of which. Made by [`LibIndex::copies`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Copies {
    /// Copy id → the id of the track kept in its place.
    kept: HashMap<u32, u32>,
}

fn same_recording(a: &LibTrack, b: &LibTrack) -> bool {
    let same_size = a.size > 0 && a.size == b.size;
    let same_length = a.duration_s > 0
        && b.duration_s > 0
        && a.duration_s.abs_diff(b.duration_s) <= SAME_LENGTH_S;
    same_size || same_length
}

impl Copies {
    /// No copies at all.
    pub fn none() -> Copies {
        Copies::default()
    }

    pub(crate) fn find(index: &LibIndex) -> Copies {
        type Key = (String, String, (String, String), u16, u16);
        let mut groups: HashMap<Key, Vec<&LibTrack>> = HashMap::new();
        for t in &index.tracks {
            groups
                .entry((
                    strict(&t.artist),
                    strict(&t.title),
                    t.album_key(),
                    t.disc,
                    t.track,
                ))
                .or_default()
                .push(t);
        }
        let mut kept: HashMap<u32, u32> = HashMap::new();
        for mut group in groups.into_values().filter(|g| g.len() > 1) {
            // Present files first, then by id: the first of a set is kept.
            group.sort_by_key(|t| (t.missing, t.id));
            let mut keepers: Vec<&LibTrack> = Vec::new();
            for t in group {
                match keepers.iter().find(|k| same_recording(k, t)) {
                    Some(keeper) => {
                        kept.insert(t.id, keeper.id);
                    }
                    None => keepers.push(t),
                }
            }
        }
        Copies { kept }
    }

    /// The track that stands for `id`: itself, unless it is a copy.
    pub fn kept(&self, id: u32) -> u32 {
        self.kept.get(&id).copied().unwrap_or(id)
    }

    pub fn is_copy(&self, id: u32) -> bool {
        self.kept.contains_key(&id)
    }

    /// Every copy, with the track kept in its place.
    pub fn pairs(&self) -> impl Iterator<Item = (u32, u32)> {
        self.kept.iter().map(|(&copy, &kept)| (copy, kept))
    }

    /// How many tracks are copies of another.
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }

    /// The event with a copy's id replaced by the kept track's, so a play of
    /// either file counts for the one song. Events about artists or
    /// discovery items are returned as they are.
    pub fn settle(&self, mut event: Event) -> Event {
        if event.kind.subject_is_track() {
            event.subject = self.kept(event.subject);
        }
        event
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: u32, title: &str, path: &str) -> LibTrack {
        LibTrack {
            id,
            artist: "Air".into(),
            album: "Moon Safari".into(),
            title: title.into(),
            disc: 1,
            track: 3,
            duration_s: 268,
            path: path.into(),
            size: 27_253_771,
            ..LibTrack::default()
        }
    }

    #[test]
    fn the_same_file_in_two_folders_is_one_song() {
        let index = LibIndex::new(vec![
            track(
                9,
                "All I Need",
                "Playlists/Late Night/01 - Air - All I Need.flac",
            ),
            track(
                3,
                "All I Need",
                "Artists/Air/Moon Safari/03 - All I Need.flac",
            ),
            track(
                4,
                "Kelly Watch the Stars",
                "Artists/Air/Moon Safari/04.flac",
            ),
        ]);
        let copies = index.copies();
        assert_eq!(copies.len(), 1);
        assert!(copies.is_copy(9));
        assert_eq!(copies.kept(9), 3, "the lowest id is kept");
        assert_eq!(copies.kept(3), 3);
        assert_eq!(copies.kept(4), 4);
        assert_eq!(copies.kept(77), 77, "an unknown id is left alone");
    }

    #[test]
    fn the_same_track_in_two_formats_is_one_song() {
        let flac = track(1, "All I Need", "a.flac");
        let mut mp3 = track(2, "ALL I NEED", "a.mp3");
        mp3.size = 6_400_000;
        mp3.duration_s = 269;
        assert_eq!(LibIndex::new(vec![flac, mp3]).copies().kept(2), 1);
    }

    #[test]
    fn different_recordings_are_kept_apart() {
        let studio = track(1, "All I Need", "a.flac");
        // Same tags, another length and size: a different cut.
        let mut long = track(2, "All I Need", "b.flac");
        long.duration_s = 301;
        long.size = 30_000_000;
        // Same song on another album.
        let mut best_of = track(3, "All I Need", "c.flac");
        best_of.album = "Twentyears".into();
        // Another track of the album.
        let mut other = track(4, "All I Need", "d.flac");
        other.track = 4;
        // Same song by somebody else.
        let mut cover = track(5, "All I Need", "e.flac");
        cover.artist = "Radiohead".into();
        assert!(
            LibIndex::new(vec![studio, long, best_of, other, cover])
                .copies()
                .is_empty()
        );
    }

    #[test]
    fn nothing_is_a_copy_on_length_alone_when_the_length_is_unknown() {
        let mut a = track(1, "All I Need", "");
        let mut b = track(2, "All I Need", "");
        (a.duration_s, a.size) = (0, 0);
        (b.duration_s, b.size) = (0, 0);
        assert!(LibIndex::new(vec![a, b]).copies().is_empty());
    }

    #[test]
    fn a_present_file_is_kept_ahead_of_a_missing_one() {
        let mut gone = track(1, "All I Need", "old.flac");
        gone.missing = true;
        let here = track(2, "All I Need", "new.flac");
        let third = track(3, "All I Need", "third.flac");
        let copies = LibIndex::new(vec![gone, here, third]).copies();
        assert_eq!(
            copies.kept(1),
            2,
            "its plays count for the file that is there"
        );
        assert_eq!(copies.kept(3), 2);
        assert!(!copies.is_copy(2));
    }

    #[test]
    fn a_play_of_a_copy_counts_for_the_kept_track() {
        use dacos_events::Kind;
        let index = LibIndex::new(vec![
            track(3, "All I Need", "a"),
            track(9, "All I Need", "b"),
        ]);
        let copies = index.copies();
        let play = Event::play(9, 1_000, 268, 268, Kind::Finished);
        assert_eq!(copies.settle(play).subject, 3);
        assert_eq!(copies.settle(play).time, 1_000, "nothing else changes");
        // An artist is hidden by naming one of their tracks: a copy names
        // the same artist as the kept one.
        let hide = Event {
            kind: Kind::HideArtist,
            ..play
        };
        assert_eq!(copies.settle(hide).subject, 3);
    }
}
