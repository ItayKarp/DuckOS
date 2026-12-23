//! What a mix is called.
//!
//! The title is the one or two genres that set a cluster apart from the rest
//! of the listening, and the subtitle names the artists most present in
//! today's picks (docs/recommendation-engine.md §4.1). In v0 "genre" is the
//! tag in the files; with audio analysis it becomes the detected style.
//!
//! A cluster with no usable tags is "Daily Mix N" ("Library Mix N" before
//! there is a listening history), numbered by its slot so the name stays put.

use std::collections::HashMap;

use dacos_rec::{ClusterState, Library, Scores};

/// A genre must be on at least this share of a cluster's listening to name
/// it. Untagged albums count against it, so a few tagged albums cannot name a
/// cluster that is mostly something else.
const MIN_SHARE: f32 = 0.25;
/// The second genre joins the title if it scores at least this much of the first …
const SECOND_RATIO: f32 = 0.5;
/// … and the two together are no longer than this. A title has to fit a row
/// of the 240-pixel screen, where about 18 characters of the title font fit;
/// one genre shown whole reads better than two cut short.
const MAX_TITLE_CHARS: usize = 18;

/// The mix of what was added lately ([`dacos_rec::NEW_MUSIC_SLOT`]).
pub const NEW_MUSIC: &str = "New Music";

pub fn fallback(slot: u8, cold: bool) -> String {
    if slot == dacos_rec::NEW_MUSIC_SLOT {
        return NEW_MUSIC.to_string();
    }
    let kind = if cold { "Library" } else { "Daily" };
    format!("{kind} Mix {}", u32::from(slot) + 1)
}

/// A title for every slot in `state`, in the same order.
///
/// `genre_names[id]` is the display name of genre `id`
/// ([`dacos_library::LibIndex::genre_names`]).
pub fn titles(
    lib: &Library,
    genre_names: &[String],
    scores: &Scores,
    state: &ClusterState,
) -> Vec<(u8, String)> {
    // The same weights the clustering used.
    let mass: Vec<f32> = if state.cold {
        lib.albums().iter().map(|a| a.track_count as f32).collect()
    } else {
        scores.album_mass(lib, false)
    };

    // For each genre, the listening that sits in albums carrying its tag:
    // per slot, and over all slots together.
    let mut overall = vec![0f32; genre_names.len()];
    let mut overall_mass = 0f32;
    let mut per_slot: Vec<(Vec<f32>, f32)> = Vec::with_capacity(state.slots.len());
    let mut eras: Vec<Option<u16>> = Vec::with_capacity(state.slots.len());
    for slot in &state.slots {
        let mut tagged = vec![0f32; genre_names.len()];
        let mut slot_mass = 0f32;
        let mut years: Vec<(u16, f32)> = Vec::new();
        for ix in slot.albums.iter().filter_map(|&id| lib.album_ix(id)) {
            let album = &lib.albums()[ix];
            let m = mass[ix].max(0.0);
            slot_mass += m;
            for &(genre, _) in &album.genres {
                if let Some(w) = tagged.get_mut(genre as usize) {
                    *w += m;
                    overall[genre as usize] += m;
                }
            }
            if album.year > 0 && m > 0.0 {
                years.push((album.year, m));
            }
        }
        overall_mass += slot_mass;
        per_slot.push((tagged, slot_mass));
        eras.push(median_decade(years));
    }

    // (first genre, full title) per slot; empty when no tag qualifies.
    let named: Vec<(String, String)> = per_slot
        .iter()
        .map(|(tagged, slot_mass)| {
            if *slot_mass <= 0.0 {
                return (String::new(), String::new());
            }
            // Share: how much of this cluster carries the tag. Lift: how much
            // more common the tag is here than across all the clusters.
            let mut ranked: Vec<(f32, &str)> = tagged
                .iter()
                .enumerate()
                .filter(|&(g, &w)| w / slot_mass >= MIN_SHARE && !genre_names[g].is_empty())
                .map(|(g, &w)| {
                    let share = w / slot_mass;
                    let lift = share / (overall[g] / overall_mass);
                    (share * lift, genre_names[g].as_str())
                })
                .collect();
            ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
            match ranked.as_slice() {
                [] => (String::new(), String::new()),
                [first, second, ..]
                    if second.0 >= SECOND_RATIO * first.0
                        && first.1.chars().count() + second.1.chars().count() + 3
                            <= MAX_TITLE_CHARS =>
                {
                    (first.1.to_string(), format!("{} · {}", first.1, second.1))
                }
                [first, ..] => (first.1.to_string(), first.1.to_string()),
            }
        })
        .collect();

    let mut sharing: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, (_, title)) in named.iter().enumerate() {
        if !title.is_empty() {
            sharing.entry(title).or_default().push(i);
        }
    }
    state
        .slots
        .iter()
        .enumerate()
        .map(|(i, slot)| {
            let (first, title) = &named[i];
            let plain = fallback(slot.slot, state.cold);
            let title = match sharing.get(title.as_str()).map(Vec::as_slice) {
                None => plain,
                Some([_]) => title.clone(),
                // Two clusters of one genre: tell them apart by era if their
                // eras differ, otherwise only the first keeps the name.
                Some(group) => {
                    let mut decades: Vec<Option<u16>> = group.iter().map(|&j| eras[j]).collect();
                    decades.sort_unstable();
                    decades.dedup();
                    let distinct =
                        decades.len() == group.len() && decades.iter().all(Option::is_some);
                    match eras[i] {
                        Some(decade) if distinct => format!("{first} · {}", decade_label(decade)),
                        _ if group[0] == i => title.clone(),
                        _ => plain,
                    }
                }
            };
            (slot.slot, title)
        })
        .collect()
}

/// The decade holding the middle of the weight, e.g. 1970.
fn median_decade(mut years: Vec<(u16, f32)>) -> Option<u16> {
    years.sort_by_key(|&(year, _)| year);
    let half: f32 = years.iter().map(|&(_, m)| m).sum::<f32>() / 2.0;
    let mut seen = 0.0;
    for (year, m) in years {
        seen += m;
        if seen >= half {
            return Some(year / 10 * 10);
        }
    }
    None
}

fn decade_label(decade: u16) -> String {
    if (1900..2000).contains(&decade) {
        format!("{:02}s", decade % 100)
    } else {
        format!("{decade}s")
    }
}

/// "A, B, C and more" from the artists of a mix's picks, in play order.
/// Each entry is (any number that identifies the artist, the name to show).
/// The artists with the most picks come first; ties keep play order.
pub fn subtitle(pick_artists: &[(u32, &str)]) -> String {
    let mut counts: Vec<(u32, &str, usize)> = Vec::new();
    for &(id, name) in pick_artists {
        match counts.iter_mut().find(|c| c.0 == id) {
            Some(c) => c.2 += 1,
            None => counts.push((id, name, 1)),
        }
    }
    // Stable: equal counts stay in order of first appearance.
    counts.sort_by_key(|c| std::cmp::Reverse(c.2));
    let names: Vec<&str> = counts
        .iter()
        .map(|c| c.1)
        .filter(|n| !n.is_empty())
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [a] => a.to_string(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, c, ..] => format!("{a}, {b}, {c} and more"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dacos_rec::{ScoreParams, Slot, Track};

    /// One album per entry: (genres, year). Album n holds tracks 10n+1..=10n+10.
    fn library(albums: &[(&[u16], u16)]) -> Library {
        let mut tracks = Vec::new();
        for (n, &(genres, year)) in albums.iter().enumerate() {
            let mut tags = [0u16; 3];
            for (slot, &g) in tags.iter_mut().zip(genres) {
                *slot = g;
            }
            for k in 0..10u32 {
                tracks.push(Track {
                    id: n as u32 * 10 + k + 1,
                    artist: n as u32,
                    album: n as u32,
                    genres: tags,
                    year,
                    duration_s: 200,
                    added: 0,
                    hidden: false,
                });
            }
        }
        Library::new(tracks)
    }

    fn name_slots(lib: &Library, names: &[&str], slots: &[&[u32]]) -> Vec<String> {
        let names: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        let scores = Scores::compute(lib, [], 1_800_000_000, &ScoreParams::default());
        let state = ClusterState {
            clustered_on: 0,
            cold: true,
            slots: slots
                .iter()
                .enumerate()
                .map(|(i, albums)| Slot {
                    slot: i as u8,
                    albums: albums.to_vec(),
                })
                .collect(),
            left_out: Vec::new(),
        };
        titles(lib, &names, &scores, &state)
            .into_iter()
            .map(|(_, title)| title)
            .collect()
    }

    const NAMES: [&str; 5] = ["", "Jazz", "Hard Bop", "Rock", "Shoegaze"];

    #[test]
    fn a_cluster_is_named_for_what_sets_it_apart() {
        // "Jazz" is on every album of the first cluster; "Rock" on every album
        // of the second. Each also has a sub-genre on most of its albums.
        let lib = library(&[
            (&[1, 2], 1960),
            (&[1, 2], 1962),
            (&[1], 1964),
            (&[3, 4], 1991),
            (&[3, 4], 1992),
            (&[3], 1993),
        ]);
        let got = name_slots(&lib, &NAMES, &[&[0, 1, 2], &[3, 4, 5]]);
        assert_eq!(got, ["Jazz · Hard Bop", "Rock · Shoegaze"]);
    }

    #[test]
    fn a_genre_everything_shares_gives_way_to_the_one_that_differs() {
        // Everything is tagged Rock; only the second cluster is also Shoegaze.
        let lib = library(&[(&[3], 1975), (&[3], 1976), (&[3, 4], 1991), (&[3, 4], 1992)]);
        let got = name_slots(&lib, &NAMES, &[&[0, 1], &[2, 3]]);
        assert_eq!(got[0], "Rock");
        assert!(got[1].starts_with("Shoegaze"), "{got:?}");
    }

    #[test]
    fn two_clusters_of_one_genre_are_told_apart_by_era() {
        let lib = library(&[(&[3], 1974), (&[3], 1976), (&[3], 2011), (&[3], 2013)]);
        let got = name_slots(&lib, &NAMES, &[&[0, 1], &[2, 3]]);
        assert_eq!(got, ["Rock · 70s", "Rock · 2010s"]);
    }

    #[test]
    fn same_genre_and_era_leaves_one_name_and_one_number() {
        let lib = library(&[(&[3], 1974), (&[3], 1976), (&[3], 1975), (&[3], 1977)]);
        let got = name_slots(&lib, &NAMES, &[&[0, 1], &[2, 3]]);
        assert_eq!(got, ["Rock", "Library Mix 2"]);
    }

    #[test]
    fn two_genres_too_long_for_the_screen_leave_the_first_alone() {
        let names = ["", "Folk", "Singer-Songwriter", "Soul", "Funk"];
        let lib = library(&[
            (&[1, 2], 1970),
            (&[1, 2], 1971),
            (&[3, 4], 1972),
            (&[3, 4], 1973),
        ]);
        let got = name_slots(&lib, &names, &[&[0, 1], &[2, 3]]);
        assert_eq!(got, ["Folk", "Funk · Soul"]);
    }

    #[test]
    fn a_few_tagged_albums_do_not_name_a_mostly_untagged_cluster() {
        // One album in five carries a tag: not enough to speak for the cluster.
        let lib = library(&[
            (&[3], 1990),
            (&[], 1990),
            (&[], 1991),
            (&[], 1992),
            (&[], 1993),
        ]);
        assert_eq!(
            name_slots(&lib, &NAMES, &[&[0, 1, 2, 3, 4]]),
            ["Library Mix 1"]
        );
        // Two in five is.
        let lib = library(&[
            (&[3], 1990),
            (&[3], 1990),
            (&[], 1991),
            (&[], 1992),
            (&[], 1993),
        ]);
        assert_eq!(name_slots(&lib, &NAMES, &[&[0, 1, 2, 3, 4]]), ["Rock"]);
    }

    #[test]
    fn no_tags_means_numbered_mixes() {
        let lib = library(&[(&[], 0), (&[], 0)]);
        assert_eq!(
            name_slots(&lib, &NAMES, &[&[0], &[1]]),
            ["Library Mix 1", "Library Mix 2"]
        );
        assert_eq!(fallback(2, false), "Daily Mix 3");
    }

    #[test]
    fn subtitles_lead_with_the_artists_most_present() {
        let picks = [
            (7, "A"),
            (3, "B"),
            (3, "B"),
            (9, "C"),
            (7, "A"),
            (3, "B"),
            (5, "D"),
        ];
        assert_eq!(subtitle(&picks), "B, A, C and more");
        assert_eq!(subtitle(&picks[..3]), "B and A");
        assert_eq!(subtitle(&[(1, "A"), (2, "B"), (3, "C")]), "A, B and C");
        assert_eq!(subtitle(&[(1, "Solo")]), "Solo");
        assert_eq!(subtitle(&[]), "");
    }
}
