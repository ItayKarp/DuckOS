//! What the interface lists: artists, albums, songs and today's mixes, from
//! the library index and the saved mixes.
//!
//! Until there is an art pipeline every album gets a placeholder colour
//! derived from its name, and every mix slot has a fixed colour that stays
//! with the slot.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use dacos_library::LibIndex;
use dacos_library::normalize::strict;
use dacos_ui_model::catalog::{Album, Artist, Catalog, MixInfo, Tint, Track};

use crate::date::{DAY, MONTHS, civil_from_days};
use crate::today::{Today, Why};

/// One colour per mix slot.
const SLOT_TINTS: [Tint; 7] = [
    [0xd9, 0x8a, 0x2b],
    [0xc2, 0x4f, 0x86],
    [0x3c, 0x7d, 0xc4],
    [0x3f, 0xa3, 0x8f],
    [0x8a, 0x63, 0xd2],
    [0xc9, 0x5a, 0x3d],
    // New Music
    [0x8f, 0x9a, 0x33],
];

pub fn slot_tint(slot: u8) -> Tint {
    SLOT_TINTS[usize::from(slot) % SLOT_TINTS.len()]
}

/// A muted colour chosen by the text, the same on every run.
fn tint_for(key: &str) -> Tint {
    // FNV-1a.
    let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    });
    let hue = (hash % 360) as f32;
    let lightness = 0.38 + ((hash >> 16) % 16) as f32 / 100.0;
    hsl(hue, 0.45, lightness)
}

fn hsl(hue: f32, saturation: f32, lightness: f32) -> Tint {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = hue / 60.0;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    [r, g, b].map(|c| ((c + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

fn or<'a>(text: &'a str, fallback: &'a str) -> &'a str {
    if text.trim().is_empty() {
        fallback
    } else {
        text
    }
}

/// The short line Now Playing shows for a pick. Kept under about 24
/// characters: that is what fits beside the back button.
pub fn reason_text(
    why: Why,
    title_of: impl Fn(u32) -> Option<String>,
    now: u32,
    utc_offset_s: i32,
) -> String {
    match why {
        Why::Familiar => "On repeat lately".to_string(),
        Why::Rediscover { last_played: 0 } => "Not played in a while".to_string(),
        Why::Rediscover { last_played } => {
            let local_day =
                |t: u32| (i64::from(t) + i64::from(utc_offset_s)).div_euclid(i64::from(DAY));
            let (year, month, _) = civil_from_days(local_day(last_played));
            let (this_year, this_month, _) = civil_from_days(local_day(now));
            let months_ago = (this_year - year) * 12 + i64::from(this_month) - i64::from(month);
            if months_ago < 12 {
                format!("Not played since {}", MONTHS[month as usize - 1])
            } else {
                format!("Not played since {year}")
            }
        }
        Why::KnownArtist => "New · artist you play".to_string(),
        Why::SimilarTo { seed } => match title_of(seed) {
            Some(title) => format!("New · like {title}"),
            None => "New to you".to_string(),
        },
        Why::New => "New to you".to_string(),
        Why::Fits => "Fits this mix".to_string(),
        Why::Added { added } => {
            let local = (i64::from(added) + i64::from(utc_offset_s)).div_euclid(i64::from(DAY));
            let (_, month, day) = civil_from_days(local);
            format!("New · added {day} {}", MONTHS[month as usize - 1])
        }
    }
}

/// The numbers artists and albums go by in the catalogues of one run.
///
/// They mean nothing outside it, but within it they must not change when the
/// library does: open pages, the covers at hand and the song that plays all
/// refer to albums by number.
#[derive(Debug, Default)]
pub struct Ids {
    artists: HashMap<String, u32>,
    albums: HashMap<(String, String), u32>,
}

/// The number `key` has, or a new one. None is ever taken away, so that one
/// past the last is always free.
fn number<K: Eq + Hash>(numbers: &mut HashMap<K, u32>, key: K) -> u32 {
    let free = numbers.len() as u32 + 1;
    *numbers.entry(key).or_insert(free)
}

/// Builds the catalogue. Tracks whose files are missing are left out, and so
/// are picks that refer to them. A song stored twice is listed once, as the
/// track that is kept ([`LibIndex::copies`]); a pick saved under the other
/// file's id shows as the kept one.
///
/// Artists are listed by name; albums by title; songs by title (something
/// with no name sorts under the name it is shown with, such as "Unknown
/// Artist"). An album belongs to its album artist. `now` and `utc_offset_s` only shape the
/// wording of reasons ("Not played since Mar").
pub fn catalog(index: &LibIndex, today: Option<&Today>, now: u32, utc_offset_s: i32) -> Catalog {
    catalog_with(&mut Ids::default(), index, today, now, utc_offset_s)
}

/// The same, with the numbers artists and albums had in the catalogues made
/// with `ids` before.
pub fn catalog_with(
    ids: &mut Ids,
    index: &LibIndex,
    today: Option<&Today>,
    now: u32,
    utc_offset_s: i32,
) -> Catalog {
    let copies = index.copies();
    let visible = || {
        index
            .tracks
            .iter()
            .filter(|t| !t.missing && !copies.is_copy(t.id))
    };

    // Artists: everyone who owns an album or performs a track.
    let mut artist_names: BTreeMap<String, &str> = BTreeMap::new();
    for t in visible() {
        artist_names.entry(strict(&t.artist)).or_insert(&t.artist);
        artist_names
            .entry(strict(t.album_owner()))
            .or_insert(t.album_owner());
    }
    let mut ordered: Vec<(String, String, &str)> = artist_names
        .into_iter()
        .map(|(key, name)| (strict(or(name, "Unknown Artist")), key, name))
        .collect();
    ordered.sort();
    let artists: Vec<Artist> = ordered
        .into_iter()
        .map(|(_, key, name)| Artist {
            id: number(&mut ids.artists, key),
            name: or(name, "Unknown Artist").to_string(),
        })
        .collect();
    let artist_id = &ids.artists;

    // Albums: the title and owner as first spelled, the earliest year given.
    struct Found<'a> {
        title: &'a str,
        owner: String,
        year: u16,
    }
    let mut found: BTreeMap<(String, String), Found<'_>> = BTreeMap::new();
    for t in visible() {
        let album = found.entry(t.album_key()).or_insert_with(|| Found {
            title: &t.album,
            owner: strict(t.album_owner()),
            year: 0,
        });
        if t.year > 0 && (album.year == 0 || t.year < album.year) {
            album.year = t.year;
        }
    }
    let mut ordered: Vec<(String, (String, String), Found<'_>)> = found
        .into_iter()
        .map(|(key, album)| (strict(or(album.title, "Unknown Album")), key, album))
        .collect();
    ordered.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let albums: Vec<Album> = ordered
        .into_iter()
        .map(|(_, key, album)| {
            let tint = tint_for(&format!("{}\n{}", key.0, key.1));
            Album {
                id: number(&mut ids.albums, key),
                artist: artist_id[&album.owner],
                title: or(album.title, "Unknown Album").to_string(),
                year: album.year,
                tint,
            }
        })
        .collect();

    let album_id = &ids.albums;
    let mut sortable: Vec<(String, Track)> = visible()
        .map(|t| {
            let title = or(&t.title, "Untitled");
            (
                strict(title),
                Track {
                    id: t.id,
                    album: album_id[&t.album_key()],
                    artist: artist_id[&strict(&t.artist)],
                    title: title.to_string(),
                    duration_s: t.duration_s,
                    number: u32::from(t.disc) * 1000 + u32::from(t.track),
                },
            )
        })
        .collect();
    sortable.sort_by(|a, b| (&a.0, a.1.id).cmp(&(&b.0, b.1.id)));
    let tracks: Vec<Track> = sortable.into_iter().map(|(_, t)| t).collect();

    let titles: HashMap<u32, &str> = tracks.iter().map(|t| (t.id, t.title.as_str())).collect();
    let mixes = today.map_or(Vec::new(), |today| {
        today
            .mixes
            .iter()
            .filter_map(|mix| {
                let mut listed: HashSet<u32> = HashSet::new();
                let (ids, reasons): (Vec<u32>, Vec<String>) = mix
                    .picks
                    .iter()
                    .map(|p| (copies.kept(p.track), p.why))
                    .filter(|(track, _)| titles.contains_key(track) && listed.insert(*track))
                    .map(|(track, why)| {
                        let title_of = |id| titles.get(&copies.kept(id)).map(|t| t.to_string());
                        (track, reason_text(why, title_of, now, utc_offset_s))
                    })
                    .unzip();
                (!ids.is_empty()).then(|| MixInfo {
                    slot: mix.slot,
                    title: mix.title.clone(),
                    subtitle: mix.subtitle.clone(),
                    tint: slot_tint(mix.slot),
                    tracks: ids,
                    reasons,
                })
            })
            .collect()
    });

    Catalog::new(artists, albums, tracks, mixes).with_copies(copies.pairs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::date::days_from_civil;
    use crate::today::{SavedMix, SavedPick};
    use dacos_library::LibTrack;
    use dacos_rec::Pool;

    fn track(id: u32, artist: &str, album: &str, title: &str, number: u16) -> LibTrack {
        LibTrack {
            id,
            artist: artist.into(),
            album: album.into(),
            title: title.into(),
            disc: 1,
            track: number,
            duration_s: 200,
            year: 1990 + id as u16,
            ..LibTrack::default()
        }
    }

    fn index() -> LibIndex {
        let mut various = track(5, "The Guests", "Sampler", "Opening", 1);
        various.album_artist = "Various Artists".into();
        let mut gone = track(6, "Zed", "Lost", "Vanished", 1);
        gone.missing = true;
        LibIndex::new(vec![
            track(1, "Zed", "Second", "Beta", 2),
            track(2, "Zed", "Second", "Alpha", 1),
            track(3, "the Aardvarks", "First", "Gamma", 1),
            track(4, "ZED", "second", "Delta", 3),
            various,
            gone,
            track(7, "", "", "", 0),
        ])
    }

    #[test]
    fn lists_are_sorted_and_albums_run_in_track_order() {
        let c = catalog(&index(), None, 0, 0);
        let artists: Vec<&str> = c.artists().iter().map(|a| a.name.as_str()).collect();
        assert_eq!(
            artists,
            [
                "the Aardvarks",
                "The Guests",
                "Unknown Artist",
                "Various Artists",
                "Zed"
            ]
        );
        let albums: Vec<&str> = c.albums().iter().map(|a| a.title.as_str()).collect();
        assert_eq!(albums, ["First", "Sampler", "Second", "Unknown Album"]);
        let songs: Vec<&str> = c.tracks().iter().map(|t| t.title.as_str()).collect();
        assert_eq!(
            songs,
            ["Alpha", "Beta", "Delta", "Gamma", "Opening", "Untitled"]
        );

        // "Zed" and "ZED", "Second" and "second" are one artist and one album.
        let second = c.albums().iter().find(|a| a.title == "Second").unwrap();
        let on_it: Vec<&str> = c.tracks_on(second.id).map(|t| t.title.as_str()).collect();
        assert_eq!(
            on_it,
            ["Alpha", "Beta", "Delta"],
            "by track number, not by name"
        );
        assert_eq!(c.artist_name(second.artist), "Zed");
        assert_eq!(second.year, 1991, "the earliest year on the album");

        assert!(c.track(6).is_none(), "a missing file is not listed");
        assert!(!albums.contains(&"Lost"));
    }

    #[test]
    fn a_compilation_belongs_to_its_album_artist_and_shows_under_its_guests() {
        let c = catalog(&index(), None, 0, 0);
        let sampler = c.albums().iter().find(|a| a.title == "Sampler").unwrap();
        assert_eq!(c.artist_name(sampler.artist), "Various Artists");
        let guests = c.artists().iter().find(|a| a.name == "The Guests").unwrap();
        let theirs: Vec<&str> = c.albums_by(guests.id).map(|a| a.title.as_str()).collect();
        assert_eq!(theirs, ["Sampler"]);
        assert_eq!(c.artist_name(c.track(5).unwrap().artist), "The Guests");
    }

    #[test]
    fn what_was_there_keeps_its_numbers_when_music_comes() {
        let mut ids = Ids::default();
        let mut index = index();
        let before = catalog_with(&mut ids, &index, None, 0, 0);
        // First of the artists, the albums and the songs.
        index.tracks.push(track(8, "Aaa", "Aaa", "Aaa", 1));
        let after = catalog_with(&mut ids, &index, None, 0, 0);
        assert_eq!(after.artists()[0].name, "Aaa");
        assert_eq!(after.albums()[0].title, "Aaa");
        assert_eq!(after.artists()[1..], *before.artists());
        assert_eq!(after.albums()[1..], *before.albums());
        assert_eq!(after.tracks()[1..], *before.tracks());

        // An album that goes and comes back has the number it had.
        index.tracks[2].missing = true;
        catalog_with(&mut ids, &index, None, 0, 0);
        index.tracks[2].missing = false;
        let back = catalog_with(&mut ids, &index, None, 0, 0);
        assert_eq!(back.albums(), after.albums());
    }

    #[test]
    fn a_song_that_became_a_copy_is_still_found() {
        // The file with the lower id was gone, and is back.
        let both = |missing| {
            let mut first = track(1, "Zed", "Second", "Beta", 2);
            first.missing = missing;
            let copy = LibTrack {
                id: 2,
                missing: false,
                ..first.clone()
            };
            catalog(&LibIndex::new(vec![first, copy]), None, 0, 0)
        };
        assert_eq!(both(true).track(2).map(|t| t.id), Some(2));
        let now = both(false);
        assert_eq!(now.tracks().len(), 1);
        assert_eq!(now.track(2).map(|t| t.id), Some(1), "the one that is kept");
    }

    #[test]
    fn album_colours_are_stable_and_differ() {
        let a = catalog(&index(), None, 0, 0);
        let b = catalog(&index(), None, 0, 0);
        let tints = |c: &Catalog| -> Vec<Tint> { c.albums().iter().map(|a| a.tint).collect() };
        assert_eq!(tints(&a), tints(&b));
        let mut distinct = tints(&a);
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), a.albums().len());
    }

    #[test]
    fn mixes_carry_their_picks_in_order_with_a_reason_each() {
        let now = days_from_civil(2026, 12, 18) as u32 * DAY + 12 * 3600;
        let march = days_from_civil(2026, 3, 9) as u32 * DAY;
        let pick = |track, pool, why| SavedPick { track, pool, why };
        let today = Today {
            mixes: vec![
                SavedMix {
                    slot: 4,
                    title: "Indie".into(),
                    subtitle: "Zed and more".into(),
                    picks: vec![
                        pick(2, Pool::Familiar, Why::Familiar),
                        pick(6, Pool::Familiar, Why::Familiar),
                        pick(1, Pool::Rediscover, Why::Rediscover { last_played: march }),
                        pick(4, Pool::Unheard, Why::SimilarTo { seed: 2 }),
                        pick(3, Pool::Unheard, Why::KnownArtist),
                    ],
                },
                SavedMix {
                    slot: 5,
                    title: "All gone".into(),
                    subtitle: String::new(),
                    picks: vec![pick(6, Pool::Familiar, Why::Familiar)],
                },
            ],
            ..Today::default()
        };
        let c = catalog(&index(), Some(&today), now, 0);
        assert_eq!(c.mixes().len(), 1, "a mix with nothing playable is dropped");
        let mix = c.mix(4).unwrap();
        assert_eq!(mix.title, "Indie");
        assert_eq!(mix.tint, slot_tint(4));
        assert_eq!(mix.tracks, [2, 1, 4, 3], "the missing track is skipped");
        assert_eq!(
            mix.reasons,
            [
                "On repeat lately",
                "Not played since Mar",
                "New · like Alpha",
                "New · artist you play"
            ]
        );
    }

    #[test]
    fn reasons_name_the_month_within_a_year_and_the_year_beyond() {
        let at = |y, m, d| days_from_civil(y, m, d) as u32 * DAY + 3600;
        let now = at(2026, 12, 18);
        let none = |_| None;
        let since = |last_played| reason_text(Why::Rediscover { last_played }, none, now, 0);
        assert_eq!(since(at(2026, 9, 30)), "Not played since Sep");
        assert_eq!(since(at(2026, 1, 2)), "Not played since Jan");
        assert_eq!(since(at(2025, 12, 31)), "Not played since 2025");
        assert_eq!(since(at(2024, 6, 1)), "Not played since 2024");
        assert_eq!(since(0), "Not played in a while");
        assert_eq!(
            reason_text(Why::SimilarTo { seed: 9 }, none, now, 0),
            "New to you"
        );
        assert_eq!(reason_text(Why::Fits, none, now, 0), "Fits this mix");
        assert_eq!(reason_text(Why::New, none, now, 0), "New to you");
        // Late on 31 December UTC is already January two hours east.
        let late = at(2025, 12, 31) + 22 * 3600;
        assert_eq!(
            reason_text(Why::Rediscover { last_played: late }, none, now, 2 * 3600),
            "Not played since Jan"
        );
    }
}
