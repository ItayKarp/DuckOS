//! An invented library and an invented listener.
//!
//! The simulator shows these when it is given no data of its own, so the
//! screens hold real recommender output (clusters, pools, reasons) before any
//! real listening history exists. Every artist, album and track name is made
//! up; any match with a real act is accidental. The genre names are ordinary
//! genre words.
//!
//! The listener has three long-standing tastes, one recent interest, one old
//! favourite that has not been played for months, and three corners of the
//! library that have never been played. The history is generated relative to
//! the date asked for, so the mixes move from day to day like real ones.

use dacos_events::{Context, Daypart, Event, Kind};
use dacos_library::{LibIndex, LibTrack};
use dacos_rec::rng::{Rng, mix64};

use crate::date::DAY;

struct Taste {
    genre: &'static str,
    second_genre: &'static str,
    /// First release year of the taste's era.
    era: u16,
    artists: [&'static str; 6],
}

const TASTES: [Taste; 8] = [
    Taste {
        genre: "Hard Bop",
        second_genre: "Modal Jazz",
        era: 1957,
        artists: [
            "Odile Hartmann Trio",
            "The Lantern Quartet",
            "Halvard Lindqvist",
            "Cass Ebony Sextet",
            "Renzo Albiani",
            "The Mirth Street Five",
        ],
    },
    Taste {
        genre: "Dream Pop",
        second_genre: "Shoegaze",
        era: 1988,
        artists: [
            "Marrow Lake",
            "The Paper Suns",
            "Juniper Static",
            "Velvet Almanac",
            "Pale Harbour",
            "Sister Meridian",
        ],
    },
    Taste {
        genre: "Trip Hop",
        second_genre: "Downtempo",
        era: 1994,
        artists: [
            "Night Ferry",
            "Sable & Rook",
            "Costa Verde",
            "Low Lumen",
            "Tessellate Hours",
            "The Undertow Club",
        ],
    },
    Taste {
        genre: "Ambient",
        second_genre: "Drone",
        era: 2001,
        artists: [
            "Glasshouse Radio",
            "Mono Harbor",
            "Low Tide Choir",
            "Aurelia Field",
            "Slow Cartography",
            "Hollow Meridian",
        ],
    },
    Taste {
        genre: "Folk",
        second_genre: "Singer-Songwriter",
        era: 1968,
        artists: [
            "Wren Calloway",
            "The Thistle Road",
            "Ansel Marrow",
            "Birch & Ember",
            "Ida Fenwick",
            "The Salt Hymnal",
        ],
    },
    Taste {
        genre: "Post-Punk",
        second_genre: "New Wave",
        era: 1979,
        artists: [
            "Grey Parade",
            "Static Communion",
            "The Civil Hours",
            "Nadir Youth",
            "Concrete Orchard",
            "Telefon Blau",
        ],
    },
    Taste {
        genre: "Soul",
        second_genre: "Funk",
        era: 1969,
        artists: [
            "Delphine Okafor",
            "The Brass Meridian",
            "Lucius Vane",
            "Honeywell Revue",
            "Mabel Ardent",
            "The Night Shift Players",
        ],
    },
    Taste {
        genre: "Techno",
        second_genre: "House",
        era: 1996,
        artists: [
            "Kiln Ordinance",
            "Vektor Nine",
            "Maren Solis",
            "Lowland Subterra",
            "Opal Circuit",
            "Dusk Protocol",
        ],
    },
];

const ALBUM_A: [&str; 16] = [
    "Blue", "Salt", "Slow", "Northern", "Paper", "After", "Quiet", "Half", "Glass", "Night",
    "Small", "Long", "Low", "Other", "Copper", "Still",
];
const ALBUM_B: [&str; 16] = [
    "Hours", "Wire", "Weather", "Rooms", "Lanterns", "Flood", "Machines", "Light", "Season",
    "Garden", "Rivers", "Field", "Sun", "Mornings", "Sky", "Water",
];
const TRACK_A: [&str; 16] = [
    "Amber", "Hollow", "Silver", "Winter", "Paper", "Distant", "Velvet", "Empty", "Golden",
    "Borrowed", "Second", "Northern", "Slow", "Electric", "Last", "Open",
];
const TRACK_B: [&str; 16] = [
    "Lines",
    "Harbour",
    "Signal",
    "Rooms",
    "Tide",
    "Letters",
    "Orchard",
    "Station",
    "Windows",
    "Parade",
    "Weather",
    "Engine",
    "Shoreline",
    "Machines",
    "Hours",
    "Ghosts",
];

const ARTISTS_PER_TASTE: usize = 6;

/// 48 artists in eight styles, about 140 albums and 1,400 tracks.
/// The same on every call.
pub fn library() -> LibIndex {
    let mut rng = Rng::new(0x0dac_05de_3011);
    let mut tracks = Vec::new();
    let mut id = 0;
    for taste in &TASTES {
        for (a, &artist) in taste.artists.iter().enumerate() {
            let albums = 2 + rng.below(3);
            let mut used_titles: Vec<String> = Vec::new();
            for n in 0..albums {
                let album = loop {
                    let title = format!("{} {}", ALBUM_A[rng.below(16)], ALBUM_B[rng.below(16)]);
                    if !used_titles.contains(&title) {
                        used_titles.push(title.clone());
                        break title;
                    }
                };
                let year = taste.era + (a as u16) + 2 * n as u16 + rng.below(3) as u16;
                // Most albums carry both genre tags, some only the main one.
                let genres = if rng.below(10) < 7 {
                    vec![taste.genre.to_string(), taste.second_genre.to_string()]
                } else {
                    vec![taste.genre.to_string()]
                };
                for number in 1..=8 + rng.below(4) as u16 {
                    id += 1;
                    let title = format!("{} {}", TRACK_A[rng.below(16)], TRACK_B[rng.below(16)]);
                    tracks.push(LibTrack {
                        id,
                        artist: artist.to_string(),
                        album: album.clone(),
                        title: title.clone(),
                        disc: 1,
                        track: number,
                        duration_s: 150 + rng.below(240) as u16,
                        year,
                        genres: genres.clone(),
                        path: format!("{artist}/{album}/{number:02} {title}.flac"),
                        ..LibTrack::default()
                    });
                }
            }
        }
    }
    LibIndex::new(tracks)
}

/// How the listener relates to one taste.
struct Habit {
    taste: usize,
    /// Relative share of listening sessions.
    weight: u32,
    /// Listened to between this many days ago …
    from_days_ago: u32,
    /// … and this many days ago.
    to_days_ago: u32,
}

/// Jazz, dream pop and trip hop throughout; soul for the last three months;
/// folk a lot until about four months ago and not since. Ambient, post-punk
/// and techno have never been played.
const HABITS: [Habit; 5] = [
    Habit {
        taste: 0,
        weight: 34,
        from_days_ago: 300,
        to_days_ago: 0,
    },
    Habit {
        taste: 1,
        weight: 26,
        from_days_ago: 300,
        to_days_ago: 0,
    },
    Habit {
        taste: 2,
        weight: 22,
        from_days_ago: 220,
        to_days_ago: 0,
    },
    Habit {
        taste: 4,
        weight: 40,
        from_days_ago: 300,
        to_days_ago: 120,
    },
    Habit {
        taste: 6,
        weight: 14,
        from_days_ago: 90,
        to_days_ago: 0,
    },
];

/// Of a taste's six artists, the listener knows this many …
const KNOWN_ARTISTS: usize = 4;
/// … and of each known artist's albums, this many.
const KNOWN_ALBUMS: usize = 2;
const HISTORY_DAYS: u32 = 300;

/// How much the listener likes a track they know: (share of plays finished,
/// how often it is picked).
fn liking(track: u32) -> (f64, u32) {
    match mix64(u64::from(track) ^ 0x11fe) % 100 {
        0..20 => (0.96, 5),  // a favourite
        20..85 => (0.85, 2), // fine
        _ => (0.25, 1),      // usually skipped
    }
}

/// About 300 days of listening ending the day before `now`, as an event log.
///
/// The same `index` and the same day give the same events.
pub fn history(index: &LibIndex, now: u32) -> Vec<Event> {
    let today = now / DAY;
    // Tracks the listener knows, per taste, grouped by album in track order.
    let mut known: Vec<Vec<Vec<&LibTrack>>> = vec![Vec::new(); TASTES.len()];
    for (t, taste) in TASTES.iter().enumerate() {
        for artist in &taste.artists[..KNOWN_ARTISTS.min(ARTISTS_PER_TASTE)] {
            let mut albums: Vec<Vec<&LibTrack>> = Vec::new();
            for track in index.tracks.iter().filter(|x| x.artist == *artist) {
                match albums.iter_mut().find(|a| a[0].album == track.album) {
                    Some(album) => album.push(track),
                    None => albums.push(vec![track]),
                }
            }
            known[t].extend(albums.into_iter().take(KNOWN_ALBUMS));
        }
    }

    let mut events = Vec::new();
    for days_ago in (1..=HISTORY_DAYS).rev() {
        let day = today.saturating_sub(days_ago);
        let mut rng = Rng::new(mix64(u64::from(days_ago) ^ 0xd41_1e57));
        let active: Vec<&Habit> = HABITS
            .iter()
            .filter(|h| (h.to_days_ago..=h.from_days_ago).contains(&days_ago))
            .filter(|h| !known[h.taste].is_empty())
            .collect();
        let total: u32 = active.iter().map(|h| h.weight).sum();
        if total == 0 {
            continue;
        }
        // No listening on a quarter of days, two sessions on another quarter.
        let sessions = [0, 1, 1, 2][rng.below(4)];
        for session in 0..sessions {
            let mut pick = rng.below(total as usize) as u32;
            let habit = active
                .iter()
                .find(|h| {
                    if pick < h.weight {
                        true
                    } else {
                        pick -= h.weight;
                        false
                    }
                })
                .expect("pick is below the total weight");
            let albums = &known[habit.taste];

            // Half the sessions are an album from the top, half a run of
            // tracks picked across the taste, favourites more often.
            let whole_album = rng.below(2) == 0;
            let queue: Vec<&LibTrack> = if whole_album {
                albums[rng.below(albums.len())].clone()
            } else {
                let pool: Vec<&LibTrack> = albums
                    .iter()
                    .flatten()
                    .flat_map(|&t| std::iter::repeat_n(t, liking(t.id).1 as usize))
                    .collect();
                (0..8 + rng.below(7))
                    .map(|_| pool[rng.below(pool.len())])
                    .collect()
            };

            let hour = 8 + 6 * session + rng.below(5) as u32;
            let mut time = day * DAY + hour * 3600 + rng.below(3600) as u32;
            for (n, track) in queue.iter().enumerate() {
                let finished = rng.unit() < liking(track.id).0;
                let listened = if finished {
                    track.duration_s
                } else {
                    // Skipped somewhere in the first 40%.
                    (f64::from(track.duration_s) * (0.03 + 0.37 * rng.unit())) as u16
                };
                let kind = if finished {
                    Kind::Finished
                } else {
                    Kind::Skipped
                };
                let mut event = Event::play(track.id, time, listened, track.duration_s, kind);
                event.context = if whole_album {
                    Context::Album
                } else {
                    Context::Queue
                };
                event.user_started = n == 0;
                event.daypart = Daypart::from_local_hour(hour as u8);
                // 1 January 1970 was a Thursday.
                event.weekend = matches!((day + 4) % 7, 0 | 6);
                events.push(event);
                time += u32::from(listened) + 2;
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_library_is_the_same_every_time_and_well_formed() {
        let a = library();
        assert_eq!(a.tracks, library().tracks);
        assert!(
            (1_000..1_800).contains(&a.tracks.len()),
            "{}",
            a.tracks.len()
        );
        let artists: HashSet<&str> = a.tracks.iter().map(|t| t.artist.as_str()).collect();
        assert_eq!(artists.len(), 48, "no artist name is used twice");
        let ids: HashSet<u32> = a.tracks.iter().map(|t| t.id).collect();
        assert_eq!(ids.len(), a.tracks.len());
        let paths: HashSet<&str> = a.tracks.iter().map(|t| t.path.as_str()).collect();
        assert_eq!(paths.len(), a.tracks.len(), "no two tracks share a path");
        assert_eq!(
            a.genre_names().len(),
            17,
            "sixteen genres and the empty one"
        );
        // It survives being saved and read back like any library.
        assert_eq!(LibIndex::parse(&a.to_tsv()).unwrap().tracks, a.tracks);
    }

    #[test]
    fn the_history_is_plausible_and_repeatable() {
        let index = library();
        let now = 20_805 * DAY + 15 * 3600;
        let events = history(&index, now);
        assert_eq!(
            events,
            history(&index, now + 3600),
            "same day, same history"
        );
        assert_ne!(events, history(&index, now + DAY));
        assert!((1_500..4_500).contains(&events.len()), "{}", events.len());

        assert!(
            events.windows(2).all(|w| w[0].time <= w[1].time),
            "in time order"
        );
        assert!(
            events.iter().all(|e| e.time < now / DAY * DAY),
            "nothing today or later"
        );
        assert!(events.iter().all(|e| e.listened_s <= e.duration_s));
        let finished = events.iter().filter(|e| e.kind == Kind::Finished).count();
        let share = finished as f32 / events.len() as f32;
        assert!((0.6..0.95).contains(&share), "finished share {share}");

        // Three styles are never played; folk stops four months back.
        let genre_of = |id: u32| index.track(id).unwrap().genres[0].as_str();
        let played: HashSet<&str> = events.iter().map(|e| genre_of(e.subject)).collect();
        for unheard in ["Ambient", "Post-Punk", "Techno"] {
            assert!(!played.contains(unheard), "{unheard}");
        }
        let last_folk = events
            .iter()
            .filter(|e| genre_of(e.subject) == "Folk")
            .map(|e| e.time)
            .max()
            .unwrap();
        assert!(now - last_folk > 110 * DAY);
    }
}
