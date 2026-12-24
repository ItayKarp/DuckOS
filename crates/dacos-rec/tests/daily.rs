//! End-to-end tests of the daily job on a synthetic library.
//!
//! The library has six genres. The "listener" plays three of them (50%, 30%
//! and 20% of the time), mostly finishing tracks, over 120 days.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use dacos_events::{Context, Event, Kind, Reader, Writer};
use dacos_rec::rng::Rng;
use dacos_rec::{
    BlendedSimilarity, ClusterState, CoPlay, CoPlayParams, Daily, DailyParams, Kinds, Library,
    MetadataSimilarity, Mix, NEW_MUSIC_SLOT, OfSong, Pool, Reason, ScoreParams, Scores, Similarity,
    Track, build_daily, enough_for_a_mix,
};

const NOW: u32 = 1_800_000_000;
const DAY: u32 = 86_400;
const TODAY: u32 = NOW / DAY;

const GENRES: u32 = 6;
const ARTISTS_PER_GENRE: u32 = 8;
const ALBUMS_PER_ARTIST: u32 = 4;
const TRACKS_PER_ALBUM: u32 = 10;
const TRACKS_PER_GENRE: u32 = ARTISTS_PER_GENRE * ALBUMS_PER_ARTIST * TRACKS_PER_ALBUM;

/// Track ids are 1-based and laid out genre → artist → album → track.
fn genre_of(track: u32) -> u32 {
    (track - 1) / TRACKS_PER_GENRE
}

fn artist_of(track: u32) -> u32 {
    (track - 1) / (ALBUMS_PER_ARTIST * TRACKS_PER_ALBUM)
}

fn album_of(track: u32) -> u32 {
    (track - 1) / TRACKS_PER_ALBUM
}

fn library() -> Library {
    let total = GENRES * TRACKS_PER_GENRE;
    Library::new(
        (1..=total)
            .map(|id| Track {
                id,
                artist: artist_of(id),
                album: album_of(id),
                genres: [1 + genre_of(id) as u16, 0, 0],
                year: 1960 + 10 * genre_of(id) as u16 + (album_of(id) % 5) as u16,
                duration_s: 240,
                added: NOW - 400 * DAY,
                hidden: false,
            })
            .collect(),
    )
}

/// About ten album-context plays a day for 120 days, ending `ends_days_ago`.
///
/// Within a genre the listener knows only the first five artists, and only
/// the first two albums of each; the rest of the genre is owned but unplayed.
fn history(seed: u64, ends_days_ago: u32) -> Vec<Event> {
    let mut rng = Rng::new(seed);
    let mut events = Vec::new();
    for day in (ends_days_ago..ends_days_ago + 120).rev() {
        for n in 0..10u32 {
            let genre = match rng.below(10) {
                0..=4 => 0,
                5..=7 => 1,
                _ => 2,
            };
            let artist = rng.below(5) as u32;
            let album = rng.below(2) as u32;
            let track = rng.below(TRACKS_PER_ALBUM as usize) as u32;
            let id = 1
                + genre * TRACKS_PER_GENRE
                + artist * ALBUMS_PER_ARTIST * TRACKS_PER_ALBUM
                + album * TRACKS_PER_ALBUM
                + track;
            let finished = rng.below(10) < 8;
            let mut e = Event::play(
                id,
                NOW - day * DAY - (10 - n) * 600,
                if finished { 240 } else { 12 },
                240,
                if finished {
                    Kind::Finished
                } else {
                    Kind::Skipped
                },
            );
            e.context = Context::Album;
            e.user_started = n % 3 == 0;
            events.push(e);
        }
    }
    events
}

fn run(lib: &Library, events: Vec<Event>, prev: Option<&ClusterState>, day: u32) -> Daily {
    let now = day * DAY + DAY / 2;
    let scores = Scores::compute(lib, events, now, &ScoreParams::default());
    let sim = MetadataSimilarity::new(lib);
    build_daily(
        lib,
        &scores,
        &sim,
        &Kinds::none(),
        prev,
        &[],
        day,
        &DailyParams::default(),
    )
}

fn all_tracks(mixes: &[Mix]) -> Vec<u32> {
    mixes
        .iter()
        .flat_map(|m| m.picks.iter().map(|p| p.track))
        .collect()
}

fn dominant_genre(mix: &Mix) -> (u32, f32) {
    let mut counts: HashMap<u32, usize> = HashMap::new();
    for p in &mix.picks {
        *counts.entry(genre_of(p.track)).or_default() += 1;
    }
    let (&genre, &n) = counts.iter().max_by_key(|&(&g, &n)| (n, g)).unwrap();
    (genre, n as f32 / mix.picks.len() as f32)
}

#[test]
fn a_listener_with_three_tastes_gets_mixes_for_them() {
    let lib = library();
    let daily = run(&lib, history(1, 2), None, TODAY);

    assert!(!daily.state.cold);
    assert!(daily.reclustered);
    assert!(
        (3..=6).contains(&daily.mixes.len()),
        "{} mixes",
        daily.mixes.len()
    );

    let mut genres_with_a_mix = HashSet::new();
    for mix in &daily.mixes {
        assert_eq!(mix.picks.len(), 50, "slot {}", mix.slot);
        let (genre, share) = dominant_genre(mix);
        assert!(
            share >= 0.9,
            "slot {} is only {:.0}% genre {genre}",
            mix.slot,
            share * 100.0
        );
        assert!(
            genre <= 2,
            "slot {} is built around unplayed genre {genre}",
            mix.slot
        );
        genres_with_a_mix.insert(genre);
    }
    assert_eq!(
        genres_with_a_mix.len(),
        3,
        "each of the three tastes has a mix"
    );
}

#[test]
fn mixes_respect_every_hard_rule() {
    let lib = library();
    let daily = run(&lib, history(2, 2), None, TODAY);
    let params = DailyParams::default().mix;

    let tracks = all_tracks(&daily.mixes);
    let unique: HashSet<u32> = tracks.iter().copied().collect();
    assert_eq!(
        unique.len(),
        tracks.len(),
        "no track in two mixes, or twice in one"
    );

    for mix in &daily.mixes {
        let mut per_artist: HashMap<u32, usize> = HashMap::new();
        let mut per_album: HashMap<u32, usize> = HashMap::new();
        for p in &mix.picks {
            assert!(lib.track_ix(p.track).is_some());
            *per_artist.entry(artist_of(p.track)).or_default() += 1;
            *per_album.entry(album_of(p.track)).or_default() += 1;
        }
        assert!(
            per_artist.values().all(|&n| n <= 7),
            "artist cap: {per_artist:?}"
        );
        // Known albums may give up to twice the cap when the familiar quota
        // could not be filled otherwise; unheard albums never do.
        assert!(
            per_album.values().all(|&n| n <= 2 * params.max_per_album),
            "album cap: {per_album:?}"
        );
        let mut per_unheard_album: HashMap<u32, usize> = HashMap::new();
        for p in mix.picks.iter().filter(|p| p.pool == Pool::Unheard) {
            *per_unheard_album.entry(album_of(p.track)).or_default() += 1;
        }
        assert!(
            per_unheard_album
                .values()
                .all(|&n| n <= params.max_per_album),
            "unheard album cap: {per_unheard_album:?}"
        );

        for w in mix.picks.windows(params.artist_gap) {
            let artists: HashSet<u32> = w.iter().map(|p| artist_of(p.track)).collect();
            assert_eq!(
                artists.len(),
                w.len(),
                "same artist within {} tracks",
                params.artist_gap
            );
        }
        for w in mix.picks.windows(3) {
            assert!(
                !w.iter().all(|p| p.pool == Pool::Unheard),
                "three unheard in a row"
            );
        }
    }
}

#[test]
fn every_mix_explores_what_is_owned_but_unplayed() {
    let lib = library();
    let events = history(3, 2);
    let played: HashSet<u32> = events.iter().map(|e| e.subject).collect();
    let daily = run(&lib, events, None, TODAY);

    for mix in &daily.mixes {
        let unheard = mix.picks.iter().filter(|p| p.pool == Pool::Unheard).count();
        let familiar = mix
            .picks
            .iter()
            .filter(|p| p.pool == Pool::Familiar)
            .count();
        assert!(
            unheard >= 8,
            "slot {}: only {unheard} unheard (floor is 15%)",
            mix.slot
        );
        assert!(
            familiar >= 15,
            "slot {}: only {familiar} familiar",
            mix.slot
        );
        let never_played = mix
            .picks
            .iter()
            .filter(|p| !played.contains(&p.track))
            .count();
        assert!(
            never_played >= 5,
            "slot {}: only {never_played} never-played tracks",
            mix.slot
        );
        // "New · like X" names something the listener knows, never the
        // pick itself.
        for pick in &mix.picks {
            if let Reason::UnheardSimilar { seed } = pick.reason {
                assert_ne!(seed, pick.track);
                assert!(played.contains(&seed), "seed {seed} was never played");
            }
        }
    }
}

#[test]
fn a_short_shortlist_does_not_crowd_out_unheard_tracks() {
    // With room for only 60 candidates, the tracks nearest the seeds are all
    // ones the listener already plays. Unheard tracks get their own shortlist.
    let lib = library();
    let events = history(13, 2);
    let scores = Scores::compute(&lib, events, NOW, &ScoreParams::default());
    let sim = MetadataSimilarity::new(&lib);
    let mut params = DailyParams::default();
    params.mix.shortlist = 60;
    let daily = build_daily(
        &lib,
        &scores,
        &sim,
        &Kinds::none(),
        None,
        &[],
        TODAY,
        &params,
    );
    assert!(!daily.mixes.is_empty());
    for mix in &daily.mixes {
        let unheard = mix.picks.iter().filter(|p| p.pool == Pool::Unheard).count();
        assert!(unheard >= 8, "slot {}: only {unheard} unheard", mix.slot);
    }
}

#[test]
fn the_same_day_gives_the_same_mixes_and_the_next_day_different_ones() {
    let lib = library();
    let first = run(&lib, history(4, 2), None, TODAY);
    let again = run(&lib, history(4, 2), None, TODAY);
    assert_eq!(
        first, again,
        "regenerating after a reboot gives the identical result"
    );

    let tomorrow = run(&lib, history(4, 2), Some(&first.state), TODAY + 1);
    assert!(!tomorrow.reclustered);
    assert_eq!(tomorrow.mixes.len(), first.mixes.len());
    assert_ne!(tomorrow.mixes, first.mixes, "there is daily variety");
}

#[test]
fn mixes_keep_their_slot_and_taste_from_day_to_day() {
    let lib = library();
    let first = run(&lib, history(5, 9), None, TODAY - 7);
    let taste_of: HashMap<u8, u32> = first
        .mixes
        .iter()
        .map(|m| (m.slot, dominant_genre(m).0))
        .collect();

    // Six days of re-assignment only, then the weekly re-clustering.
    let mut state = first.state.clone();
    for day in TODAY - 6..TODAY {
        let daily = run(&lib, history(5, 9), Some(&state), day);
        assert!(!daily.reclustered, "day {day}");
        for mix in &daily.mixes {
            assert_eq!(
                dominant_genre(mix).0,
                taste_of[&mix.slot],
                "slot {} drifted",
                mix.slot
            );
        }
        state = daily.state;
    }

    // A week on, with a week of new listening, the full clustering runs again.
    let later = run(&lib, history(5, 2), Some(&state), TODAY);
    assert!(later.reclustered);
    assert_eq!(later.state.clustered_on, TODAY);
    for mix in &later.mixes {
        if let Some(&genre) = taste_of.get(&mix.slot) {
            assert_eq!(
                dominant_genre(mix).0,
                genre,
                "slot {} changed taste",
                mix.slot
            );
        }
    }
    let kept = later
        .mixes
        .iter()
        .filter(|m| taste_of.contains_key(&m.slot))
        .count();
    assert!(kept >= 3, "the three tastes kept their slots");
}

#[test]
fn feedback_takes_effect() {
    let lib = library();
    let baseline = run(&lib, history(6, 2), None, TODAY);
    let victim_mix = &baseline.mixes[0];
    let hidden_track = victim_mix.picks[0].track;
    let hidden_artist = artist_of(victim_mix.picks[5].track);
    let banished = victim_mix
        .picks
        .iter()
        .find(|p| artist_of(p.track) != hidden_artist && p.track != hidden_track)
        .unwrap()
        .track;

    let mut events = history(6, 2);
    events.push(Event::feedback(hidden_track, NOW - DAY, Kind::HideTrack));
    // The artist is named by one of their tracks.
    let by_them = victim_mix.picks[5].track;
    events.push(Event::feedback(by_them, NOW - DAY, Kind::HideArtist));
    let mut not_here = Event::feedback(banished, NOW - DAY, Kind::NotForMix);
    not_here.context_id = victim_mix.slot;
    events.push(not_here);

    let daily = run(&lib, events, Some(&baseline.state), TODAY);
    let tracks = all_tracks(&daily.mixes);
    assert!(!tracks.contains(&hidden_track));
    assert!(
        tracks.iter().all(|&t| artist_of(t) != hidden_artist),
        "a hidden artist is gone everywhere"
    );
    let same_slot = daily
        .mixes
        .iter()
        .find(|m| m.slot == victim_mix.slot)
        .unwrap();
    assert!(
        same_slot.picks.iter().all(|p| p.track != banished),
        "\"not for this mix\" is respected"
    );
}

#[test]
fn tracks_played_in_the_last_day_rest() {
    let lib = library();
    let mut events = history(7, 2);
    let now = TODAY * DAY + DAY / 2;
    let just_played: Vec<u32> = (1..=40).collect();
    for &id in &just_played {
        let mut e = Event::play(id, now - 3600, 240, 240, Kind::Finished);
        e.context = Context::Album;
        events.push(e);
    }
    let daily = run(&lib, events, None, TODAY);
    let tracks = all_tracks(&daily.mixes);
    assert!(tracks.iter().all(|t| !just_played.contains(t)));
}

/// On the owner's player (2026-12-20) an evening of flicking through 142
/// songs, 44 of them heard, left two mixes of five songs for the next day.
#[test]
fn flicking_through_the_library_does_not_empty_the_next_days_mixes() {
    let lib = library();
    let events = history(7, 2);
    let now = TODAY * DAY + DAY / 2;
    let sizes =
        |daily: &Daily| -> Vec<usize> { daily.mixes.iter().map(|m| m.picks.len()).collect() };
    let before = run(&lib, events.clone(), None, TODAY);

    let mut flicked = events;
    let songs = lib.tracks().iter().filter(|t| genre_of(t.id) < 3);
    for (n, track) in songs.enumerate() {
        let mut e = Event::play(track.id, now - 7200 + n as u32, 1, 240, Kind::Skipped);
        e.context = Context::ShuffleAll;
        flicked.push(e);
    }
    let after = run(&lib, flicked, None, TODAY);
    assert_eq!(sizes(&after), sizes(&before));
}

#[test]
fn a_song_heard_once_is_not_called_new() {
    let lib = library();
    let mut events = history(7, 2);
    let first = run(&lib, events.clone(), None, TODAY);
    let new = |m: &Mix| -> Vec<u32> {
        let unheard = m.picks.iter().filter(|p| p.pool == Pool::Unheard);
        unheard.map(|p| p.track).collect()
    };
    let heard: Vec<u32> = first.mixes.iter().flat_map(new).collect();
    assert!(!heard.is_empty());
    for &id in &heard {
        let time = TODAY * DAY - 5 * DAY;
        events.push(Event::play(id, time, 240, 240, Kind::Finished));
    }
    let after = run(&lib, events, None, TODAY);
    let mut again = 0;
    for pick in after.mixes.iter().flat_map(|m| &m.picks) {
        if heard.contains(&pick.track) {
            again += 1;
            assert_ne!(pick.pool, Pool::Unheard);
            assert_ne!(pick.reason, Reason::Familiar, "once is not on repeat");
        }
    }
    assert!(again > 0, "the test needs some of them to come back");
}

/// Flicked past again and again is a no in the end.
#[test]
fn a_song_that_is_always_flicked_past_leaves_the_mixes() {
    let lib = library();
    let events = history(7, 2);
    let first = run(&lib, events.clone(), None, TODAY);
    let new = |p: &&dacos_rec::Pick| p.pool == Pool::Unheard;
    let song = first.mixes[0].picks.iter().find(new).unwrap().track;
    let mut flicked = events;
    for n in 0..200u32 {
        let time = TODAY * DAY - 40 * DAY + n * 4 * 3600;
        let mut e = Event::play(song, time, 1, 240, Kind::Skipped);
        e.context = Context::Album;
        flicked.push(e);
    }
    let after = run(&lib, flicked, None, TODAY);
    assert!(!all_tracks(&after.mixes).contains(&song));
}

#[test]
fn recent_mixes_limit_repeats() {
    let lib = library();
    let events = history(8, 2);
    let now = TODAY * DAY + DAY / 2;
    let scores = Scores::compute(&lib, events, now, &ScoreParams::default());
    let sim = MetadataSimilarity::new(&lib);
    let params = DailyParams::default();
    let first = build_daily(
        &lib,
        &scores,
        &sim,
        &Kinds::none(),
        None,
        &[],
        TODAY,
        &params,
    );

    // Same day, same scores, but told that this exact mix was just served.
    let recent: Vec<(u8, Vec<u32>)> = first
        .mixes
        .iter()
        .map(|m| (m.slot, m.picks.iter().map(|p| p.track).collect()))
        .collect();
    let second = build_daily(
        &lib,
        &scores,
        &sim,
        &Kinds::none(),
        Some(&first.state),
        &recent,
        TODAY,
        &params,
    );
    for (a, b) in first.mixes.iter().zip(&second.mixes) {
        let before: HashSet<u32> = a.picks.iter().map(|p| p.track).collect();
        let repeats = b.picks.iter().filter(|p| before.contains(&p.track)).count();
        assert!(
            repeats <= 20,
            "slot {}: {repeats} repeats (cap is 40% of 50)",
            a.slot
        );
        assert_eq!(b.picks.len(), 50);
    }
}

#[test]
fn with_no_history_the_library_itself_is_clustered() {
    let lib = library();
    let daily = run(&lib, Vec::new(), None, TODAY);
    assert!(daily.state.cold);
    assert!(
        (3..=6).contains(&daily.mixes.len()),
        "{} mixes",
        daily.mixes.len()
    );
    let tracks = all_tracks(&daily.mixes);
    assert_eq!(tracks.iter().collect::<HashSet<_>>().len(), tracks.len());
    for mix in &daily.mixes {
        assert_eq!(mix.picks.len(), 50);
        assert!(mix.picks.iter().all(|p| p.pool == Pool::Unheard));
        // Nothing has been played, so there is nothing to say a pick is like.
        assert!(mix.picks.iter().all(|p| p.reason == Reason::Unheard));
        assert!(
            dominant_genre(mix).1 >= 0.9,
            "library mixes still hang together"
        );
    }

    // Once there is history, the cold clusters are replaced the same day.
    let warm = run(&lib, history(9, 2), Some(&daily.state), TODAY + 1);
    assert!(warm.reclustered);
    assert!(!warm.state.cold);
}

#[test]
fn tiny_and_empty_libraries_do_not_panic() {
    let empty = Library::new(Vec::new());
    assert!(run(&empty, Vec::new(), None, TODAY).mixes.is_empty());

    let tiny = Library::new(
        (1..=5u32)
            .map(|id| Track {
                id,
                artist: id,
                album: id,
                genres: [1, 0, 0],
                year: 2000,
                duration_s: 200,
                added: 0,
                hidden: false,
            })
            .collect(),
    );
    let daily = run(&tiny, Vec::new(), None, TODAY);
    let tracks = all_tracks(&daily.mixes);
    assert!(tracks.len() <= 5);
    assert_eq!(tracks.iter().collect::<HashSet<_>>().len(), tracks.len());
}

#[test]
fn a_thin_taste_is_never_padded_with_unrelated_music() {
    // Genre 1 has only six albums (60 tracks); genre 2 is large but unrelated.
    // The listener plays genre 1 only.
    let mut tracks = Vec::new();
    for id in 1..=660u32 {
        let small = id <= 60;
        let album = (id - 1) / 10;
        tracks.push(Track {
            id,
            artist: album / 2,
            album,
            genres: [if small { 1 } else { 2 }, 0, 0],
            year: if small { 1975 } else { 2015 },
            duration_s: 240,
            added: 0,
            hidden: false,
        });
    }
    let lib = Library::new(tracks);
    let mut rng = Rng::new(12);
    let events: Vec<Event> = (0..300u32)
        .map(|i| {
            let mut e = Event::play(
                1 + rng.below(30) as u32,
                NOW - (2 + i / 4) * DAY,
                240,
                240,
                Kind::Finished,
            );
            e.context = Context::Album;
            e
        })
        .collect();
    let daily = run(&lib, events, None, TODAY);

    assert!(!daily.state.cold);
    let tracks = all_tracks(&daily.mixes);
    assert!(!tracks.is_empty());
    assert!(
        tracks.iter().all(|&t| t <= 60),
        "only the genre that is actually played"
    );
    // Six albums at two tracks each would give 12; the caps loosen once, to four.
    let per_album_max = daily
        .mixes
        .iter()
        .flat_map(|mix| {
            (0..6u32).map(move |album| {
                mix.picks
                    .iter()
                    .filter(|p| (p.track - 1) / 10 == album)
                    .count()
            })
        })
        .max()
        .unwrap();
    assert!(
        per_album_max > 2 && per_album_max <= 4,
        "caps loosened once: {per_album_max}"
    );
}

/// Three genres of 20 albums (two per artist). The listener plays only the
/// first eight albums of each genre, a lot; the rest is owned but unheard.
fn narrow_listener() -> (Library, Vec<Event>) {
    let mut tracks = Vec::new();
    for id in 1..=600u32 {
        let album = (id - 1) / 10;
        tracks.push(Track {
            id,
            artist: album / 2,
            album,
            genres: [1 + (album / 20) as u16, 0, 0],
            year: 1970 + 15 * (album / 20) as u16,
            duration_s: 240,
            added: 0,
            hidden: false,
        });
    }
    let mut rng = Rng::new(21);
    let events = (0..3_000u32)
        .map(|i| {
            let genre = rng.below(3) as u32;
            let track = 1 + genre * 200 + rng.below(80) as u32;
            let mut e = Event::play(track, NOW - (2 + i / 20) * DAY, 240, 240, Kind::Finished);
            e.context = Context::Album;
            e
        })
        .collect();
    (Library::new(tracks), events)
}

#[test]
fn a_shortfall_is_made_up_from_known_music_before_more_unheard_music() {
    // Two tracks from each of eight albums is 16 familiar tracks, well under
    // the quota of 27.
    let (lib, events) = narrow_listener();
    let daily = run(&lib, events, None, TODAY);
    let params = DailyParams::default().mix;
    let (familiar_quota, _, unheard_quota) = params.quotas();

    assert_eq!(daily.mixes.len(), 3);
    for mix in &daily.mixes {
        assert_eq!(mix.picks.len(), 50);
        let unheard: Vec<u32> = mix
            .picks
            .iter()
            .filter(|p| p.pool == Pool::Unheard)
            .map(|p| p.track)
            .collect();
        let known = mix.picks.len() - unheard.len();
        assert!(
            known >= familiar_quota,
            "slot {}: only {known} known tracks",
            mix.slot
        );
        assert!(
            unheard.len() >= unheard_quota,
            "the unheard quota is still met: {}",
            unheard.len()
        );
        assert!(
            unheard.len() <= 23,
            "slot {}: {} unheard",
            mix.slot,
            unheard.len()
        );

        let most = |tracks: &mut dyn Iterator<Item = u32>, per: u32| {
            let mut counts: HashMap<u32, usize> = HashMap::new();
            for t in tracks {
                *counts.entry((t - 1) / per).or_default() += 1;
            }
            counts.into_values().max().unwrap_or(0)
        };
        let all = || mix.picks.iter().map(|p| p.track);
        assert!(
            most(&mut all(), 10) <= 2 * params.max_per_album,
            "known albums may give up to twice the cap"
        );
        assert!(
            most(&mut all(), 20) <= 7,
            "the artist cap is not loosened for this"
        );
        assert!(
            most(&mut unheard.iter().copied(), 10) <= params.max_per_album,
            "unheard music keeps the normal cap"
        );
    }
}

#[test]
fn tracks_that_fit_several_mixes_equally_are_shared_out() {
    // Everything is tagged with one genre, so the clusters are groups of
    // artists and every unplayed album is exactly as close to each of them.
    let mut tracks = Vec::new();
    for id in 1..=600u32 {
        let album = (id - 1) / 10;
        tracks.push(Track {
            id,
            artist: album / 2,
            album,
            genres: [1, 0, 0],
            year: 1990,
            duration_s: 240,
            added: 0,
            hidden: false,
        });
    }
    let lib = Library::new(tracks);
    let mut rng = Rng::new(22);
    let events: Vec<Event> = (0..2_000u32)
        .map(|i| {
            let mut e = Event::play(
                1 + rng.below(120) as u32,
                NOW - (2 + i / 12) * DAY,
                240,
                240,
                Kind::Finished,
            );
            e.context = Context::Album;
            e
        })
        .collect();
    let daily = run(&lib, events, None, TODAY);
    assert!(daily.mixes.len() >= 3);
    for mix in &daily.mixes {
        let unheard = mix.picks.iter().filter(|p| p.pool == Pool::Unheard).count();
        assert!(
            unheard >= 8,
            "slot {}: only {unheard} unheard tracks",
            mix.slot
        );
        assert_eq!(mix.picks.len(), 50, "slot {}", mix.slot);
    }
    let tracks = all_tracks(&daily.mixes);
    assert_eq!(
        tracks.iter().collect::<HashSet<_>>().len(),
        tracks.len(),
        "still no track in two mixes"
    );
}

#[test]
fn scores_are_the_same_whether_events_come_from_memory_or_a_log_file() {
    let lib = library();
    let events = history(10, 2);

    let mut writer = Writer::create(Vec::new()).unwrap();
    for e in &events {
        writer.append(e).unwrap();
    }
    let bytes = writer.into_inner();
    let from_log = Reader::new(Cursor::new(bytes)).unwrap().map(Result::unwrap);

    let params = ScoreParams::default();
    let a = Scores::compute(&lib, events, NOW, &params);
    let b = Scores::compute(&lib, from_log, NOW, &params);
    assert_eq!(a.tracks, b.tracks);
    assert_eq!(a.positive_plays, b.positive_plays);
}

/// Not a correctness test: prints how long the daily job takes on this
/// machine for a 50,000-track library. Run with
/// The library of [`library`] with every genre tag and year removed, as a
/// library built from a streaming history is.
fn untagged_library() -> Library {
    Library::new(
        library()
            .tracks()
            .iter()
            .map(|t| Track {
                genres: [0; 3],
                year: 0,
                ..*t
            })
            .collect(),
    )
}

/// Two sittings a day for 120 days. Each sitting stays in one of the three
/// tastes and moves between its five known artists, as a listener does who
/// puts on "some jazz" rather than one album.
fn history_in_sittings(seed: u64) -> Vec<Event> {
    let mut rng = Rng::new(seed);
    let mut events = Vec::new();
    for day in (2..122u32).rev() {
        for sitting in 0..2u32 {
            let genre = match rng.below(10) {
                0..=4 => 0,
                5..=7 => 1,
                _ => 2,
            };
            let start = NOW - day * DAY + sitting * 8 * 3600;
            for n in 0..6u32 {
                let artist = rng.below(5) as u32;
                let album = rng.below(2) as u32;
                let track = rng.below(TRACKS_PER_ALBUM as usize) as u32;
                let id = 1
                    + genre * TRACKS_PER_GENRE
                    + artist * ALBUMS_PER_ARTIST * TRACKS_PER_ALBUM
                    + album * TRACKS_PER_ALBUM
                    + track;
                let finished = rng.below(10) < 8;
                let mut e = Event::play(
                    id,
                    start + n * 250,
                    if finished { 240 } else { 12 },
                    240,
                    if finished {
                        Kind::Finished
                    } else {
                        Kind::Skipped
                    },
                );
                e.context = Context::Queue;
                e.user_started = n == 0;
                events.push(e);
            }
        }
    }
    events
}

fn run_blended(lib: &Library, events: &[Event], prev: Option<&ClusterState>, day: u32) -> Daily {
    let now = day * DAY + DAY / 2;
    let scores = Scores::compute(lib, events.iter().copied(), now, &ScoreParams::default());
    let coplay = CoPlay::compute(
        lib,
        &scores,
        events.iter().copied(),
        &CoPlayParams::default(),
    );
    let sim = BlendedSimilarity::new(lib, &coplay);
    build_daily(
        lib,
        &scores,
        &sim,
        &Kinds::none(),
        prev,
        &[],
        day,
        &DailyParams::default(),
    )
}

#[test]
fn an_untagged_library_is_grouped_by_what_is_played_together() {
    let lib = untagged_library();
    let events = history_in_sittings(5);

    // Tags alone have nothing to go on: whatever comes out is not three tastes.
    let by_tags = run(&lib, events.clone(), None, TODAY);
    let pure = |daily: &Daily| {
        daily
            .mixes
            .iter()
            .filter(|m| dominant_genre(m).1 >= 0.95)
            .count()
    };
    let sizes =
        |daily: &Daily| -> Vec<usize> { daily.mixes.iter().map(|m| m.picks.len()).collect() };
    assert!(
        by_tags.mixes.len() != 3 || pure(&by_tags) < 3,
        "tags alone were not expected to find the tastes: {:?}",
        sizes(&by_tags)
    );

    // With co-play the three tastes come out, each in its own mix.
    let daily = run_blended(&lib, &events, None, TODAY);
    assert_eq!(daily.mixes.len(), 3, "sizes {:?}", sizes(&daily));
    let mut found = HashSet::new();
    for mix in &daily.mixes {
        let (genre, share) = dominant_genre(mix);
        assert!(share >= 0.95, "slot {}: {share:.2} of one taste", mix.slot);
        assert!(found.insert(genre), "two mixes for taste {genre}");
        assert!(
            mix.picks.len() >= 40,
            "slot {} has {} tracks",
            mix.slot,
            mix.picks.len()
        );
        // The known artists of the taste are all there.
        let artists: HashSet<u32> = mix.picks.iter().map(|p| artist_of(p.track)).collect();
        assert!(
            artists.len() >= 5,
            "slot {} draws on {} artists",
            mix.slot,
            artists.len()
        );
    }
    assert_eq!(found, HashSet::from([0, 1, 2]));
    let tracks = all_tracks(&daily.mixes);
    assert_eq!(tracks.iter().collect::<HashSet<_>>().len(), tracks.len());

    // And they stay put from day to day.
    let mut state = daily.state.clone();
    for step in 1..=8u32 {
        let next = run_blended(&lib, &events, Some(&state), TODAY + step);
        assert_eq!(next.mixes.len(), 3);
        for (before, after) in daily.mixes.iter().zip(&next.mixes) {
            assert_eq!(before.slot, after.slot);
            assert_eq!(dominant_genre(before).0, dominant_genre(after).0);
        }
        state = next.state;
    }
}

#[test]
fn co_play_does_not_disturb_a_tagged_library() {
    // The usual tagged library, with listening that mixes all three tastes in
    // every sitting: co-play says nothing in particular, and genre still rules.
    let lib = library();
    let events = history(1, 2);
    let daily = run_blended(&lib, &events, None, TODAY);
    assert_eq!(daily.mixes.len(), 3);
    for mix in &daily.mixes {
        assert_eq!(mix.picks.len(), 50);
        assert_eq!(
            dominant_genre(mix).1,
            1.0,
            "slot {} holds one genre",
            mix.slot
        );
    }
    // And with listening that keeps to one taste per sitting, the same.
    let daily = run_blended(&lib, &history_in_sittings(5), None, TODAY);
    assert_eq!(daily.mixes.len(), 3);
    for mix in &daily.mixes {
        assert_eq!(dominant_genre(mix).1, 1.0);
        assert!(
            mix.picks.iter().any(|p| p.pool == Pool::Unheard),
            "unheard music still gets in"
        );
    }
}

/// `cargo test --release -p dacos-rec -- --ignored --nocapture large`.
#[test]
#[ignore]
fn large_library_timing() {
    let per_album = 10u32;
    let lib = Library::new(
        (1..=50_000u32)
            .map(|id| {
                let album = (id - 1) / per_album;
                let artist = album / 4;
                Track {
                    id,
                    artist,
                    album,
                    genres: [1 + (artist % 40) as u16, 0, 0],
                    year: 1960 + (artist % 60) as u16,
                    duration_s: 240,
                    added: 0,
                    hidden: false,
                }
            })
            .collect(),
    );
    let mut rng = Rng::new(11);
    let mut events = Vec::new();
    for i in 0..365_000u32 {
        // Half the listening goes to 2,000 favourite tracks.
        let id = if rng.below(2) == 0 {
            1 + rng.below(2_000) as u32
        } else {
            1 + rng.below(50_000) as u32
        };
        let finished = rng.below(10) < 8;
        let mut e = Event::play(
            id,
            NOW - (365_000 - i) * 860,
            if finished { 240 } else { 10 },
            240,
            if finished {
                Kind::Finished
            } else {
                Kind::Skipped
            },
        );
        e.context = Context::Album;
        events.push(e);
    }

    let t0 = std::time::Instant::now();
    let scores = Scores::compute(&lib, events.iter().copied(), NOW, &ScoreParams::default());
    let t1 = std::time::Instant::now();
    let coplay = CoPlay::compute(&lib, &scores, events, &CoPlayParams::default());
    let t2 = std::time::Instant::now();
    let sim = BlendedSimilarity::new(&lib, &coplay);
    let daily = build_daily(
        &lib,
        &scores,
        &sim,
        &Kinds::none(),
        None,
        &[],
        TODAY,
        &DailyParams::default(),
    );
    let t3 = std::time::Instant::now();
    println!(
        "50,000 tracks, 365,000 events: scores {:?}, co-play {:?} ({} sessions, {} artists), \
         clustering + {} mixes {:?}",
        t1 - t0,
        t2 - t1,
        coplay.sessions(),
        coplay.informed_artists(),
        daily.mixes.len(),
        t3 - t2
    );
    for mix in &daily.mixes {
        let count = |pool| mix.picks.iter().filter(|p| p.pool == pool).count();
        println!(
            "  slot {}: {} tracks = {} familiar + {} rediscover + {} unheard + {} filler",
            mix.slot,
            mix.picks.len(),
            count(Pool::Familiar),
            count(Pool::Rediscover),
            count(Pool::Unheard),
            count(Pool::Filler)
        );
    }
    assert!(!daily.mixes.is_empty());
}

/// One genre: an artist with `by_one` songs on albums of ten, and `others`
/// songs each by somebody else. And three more genres, of twelve artists each,
/// to tell it from.
fn one_big_artist(by_one: u32, others: u32) -> Library {
    let song = |id: u32, artist: u32, album: u32, genre: u16| Track {
        id,
        artist,
        album,
        genres: [genre, 0, 0],
        year: 1980 + 30 * genre,
        duration_s: 240,
        added: 0,
        hidden: false,
    };
    let mut tracks: Vec<Track> = (0..by_one).map(|i| song(1 + i, 1, 1 + i / 10, 1)).collect();
    tracks.extend((0..others).map(|i| song(1_001 + i, 101 + i, 101 + i, 1)));
    tracks.extend((0..180u32).map(|i| {
        let artist = 201 + i / 5;
        song(2_001 + i, artist, artist, 2 + (i / 60) as u16)
    }));
    Library::new(tracks)
}

#[test]
fn no_artist_has_more_than_a_third_of_a_mix_however_short_it_comes_out() {
    // On the owner's card one artist has 37 songs and the other rock artists
    // one each: 14 of 18 songs in the Rock mix were theirs.
    let lib = one_big_artist(40, 8);
    let daily = run(&lib, Vec::new(), None, TODAY);
    let mix = daily
        .mixes
        .iter()
        .find(|m| m.picks.iter().any(|p| p.track <= 1_000))
        .expect("a mix with the big artist in it");
    let theirs = mix.picks.iter().filter(|p| p.track <= 1_000).count();
    assert_eq!(
        (mix.picks.len(), theirs),
        (13, 5),
        "everybody else's eight, and a third rounded up"
    );
    for mix in &daily.mixes {
        assert!(mix.picks.len() >= DailyParams::default().mix.min_size);
    }
}

#[test]
fn a_mix_too_short_to_be_one_is_not_offered_unless_there_is_nothing_else() {
    // With one song by somebody else, a third leaves no mix of it.
    let lib = one_big_artist(40, 1);
    let daily = run(&lib, Vec::new(), None, TODAY);
    assert!(!daily.mixes.is_empty());
    assert!(all_tracks(&daily.mixes).iter().all(|&t| t > 2_000));

    // Somebody who plays only that artist still gets a mix of them.
    let events = (0..200u32)
        .map(|i| {
            let mut e = Event::play(
                1 + i % 20,
                NOW - (2 + i / 4) * DAY,
                240,
                240,
                Kind::Finished,
            );
            e.context = Context::Album;
            e
        })
        .collect();
    let daily = run(&lib, events, None, TODAY);
    assert!(!daily.state.cold);
    let tracks = all_tracks(&daily.mixes);
    assert!(tracks.len() >= 10, "{tracks:?}");
    assert!(tracks.iter().all(|&t| t <= 2_000));
}

/// The library with `per_album.len()` albums added three days ago, each by an
/// artist of its own and of a kind nothing else is.
fn library_with_new(per_album: &[u32]) -> Library {
    let mut tracks = library().tracks().to_vec();
    let mut id = tracks.len() as u32;
    for (n, &songs) in per_album.iter().enumerate() {
        for _ in 0..songs {
            id += 1;
            tracks.push(Track {
                id,
                artist: 1000 + n as u32,
                album: 1000 + n as u32,
                genres: [90 + n as u16, 0, 0],
                year: 0,
                duration_s: 200,
                added: NOW - 3 * DAY,
                hidden: false,
            });
        }
    }
    Library::new(tracks)
}

fn new_music(daily: &Daily) -> Option<&Mix> {
    daily.mixes.iter().find(|m| m.slot == NEW_MUSIC_SLOT)
}

#[test]
fn what_was_added_lately_has_a_mix_whatever_kind_it_is() {
    let old = run(&library(), history(7, 2), None, TODAY);
    assert!(new_music(&old).is_none(), "nothing is new");

    let lib = library_with_new(&[26, 30, 2]);
    let daily = run(&lib, history(7, 2), None, TODAY);
    let mix = new_music(&daily).expect("a mix of new music");
    assert_eq!(mix.picks.len(), 22, "ten and ten and two");
    assert_eq!(daily.mixes.last(), Some(mix), "after the others");
    let artists: Vec<u32> = mix
        .picks
        .iter()
        .map(|p| lib.tracks()[lib.track_ix(p.track).unwrap()].artist)
        .collect();
    assert!(artists.iter().all(|&a| a >= 1000));
    assert!(
        artists.windows(2).all(|w| w[0] != w[1]),
        "the artists take turns: {artists:?}"
    );
    let added = NOW - 3 * DAY;
    assert!(
        mix.picks
            .iter()
            .all(|p| p.reason == Reason::Added { added } && p.pool == Pool::Unheard)
    );
    let all = all_tracks(&daily.mixes);
    let distinct: HashSet<u32> = all.iter().copied().collect();
    assert_eq!(all.len(), distinct.len(), "no song is in two mixes");
    // The other mixes are what they were.
    assert_eq!(daily.mixes[..daily.mixes.len() - 1], old.mixes[..]);
}

#[test]
fn new_music_goes_with_time_and_with_what_the_listener_says() {
    let first = (GENRES * TRACKS_PER_GENRE) + 1;
    let lib = library_with_new(&[12]);
    let ids = |events: Vec<Event>, day: u32| -> Vec<u32> {
        let daily = run(&lib, events, None, day);
        new_music(&daily).map_or(vec![], |m| m.picks.iter().map(|p| p.track).collect())
    };
    let today = ids(history(7, 2), TODAY);
    assert_eq!(today.len(), 10, "one album still makes a mix");
    assert_eq!(today, ids(history(7, 2), TODAY), "the same all day");
    assert_ne!(today, ids(history(7, 2), TODAY + 1));
    assert!(ids(history(7, 2), TODAY + 28).is_empty(), "a month on");
    assert!(ids(history(7, 2), TODAY - 5).is_empty(), "not there yet");

    let mut events = history(7, 2);
    let at = TODAY * DAY - DAY;
    events.push(Event::feedback(first, at, Kind::HideTrack));
    let mut not_here = Event::feedback(first + 1, at, Kind::NotForMix);
    not_here.context_id = NEW_MUSIC_SLOT;
    events.push(not_here);
    for n in 1..=2 {
        let time = at - n * DAY;
        events.push(Event::play(first + 2, time, 200, 200, Kind::Finished));
    }
    let left = ids(events, TODAY);
    assert_eq!(left.len(), 9);
    assert!((first..first + 3).all(|id| !left.contains(&id)));
}

#[test]
fn a_card_just_filled_is_not_new_music() {
    let mut tracks = library().tracks().to_vec();
    tracks.iter_mut().for_each(|t| t.added = NOW - DAY);
    let daily = run(&Library::new(tracks), history(7, 2), None, TODAY);
    assert!(new_music(&daily).is_none());
    assert!(!daily.mixes.is_empty());
}

/// Songs are alike if they are of one group, whatever album they are on.
struct Alike(Vec<u32>);

impl Similarity for Alike {
    fn track(&self, a: usize, b: usize) -> f32 {
        if self.0[a] == self.0[b] { 0.6 } else { 0.0 }
    }
    fn album(&self, a: usize, b: usize) -> f32 {
        // The albums of ten songs each; the odd one is held to be like the
        // rest, as a tag in common made it.
        let of = |album: usize| self.0[album * 10];
        if of(a) == of(b) || a.max(b) <= 5 {
            0.6
        } else {
            0.0
        }
    }
}

#[test]
fn one_odd_album_does_not_open_the_mix_to_its_neighbours() {
    // Albums 0 to 4 are the mix, 5 is the odd one in it, 6 to 9 are like the
    // odd one only. All could pass for the kind, and those last four are
    // another before all else.
    let track = |id: u32| Track {
        id: id + 1,
        artist: id / 10,
        album: id / 10,
        genres: [0; 3],
        year: 0,
        duration_s: 240,
        added: NOW - 400 * DAY,
        hidden: false,
    };
    let lib = Library::new((0..100).map(track).collect());
    let sim = Alike((0..100).map(|n| u32::from(n >= 50)).collect());
    let song = |n: u32| OfSong::new(if n < 60 { 1 } else { 2 }, [1]);
    let mut events = Vec::new();
    for day in 2..30u32 {
        for n in 0..6u32 {
            let at = if n < 5 { n * 10 + day % 5 } else { 50 };
            if n < 5 || day == 3 {
                let time = NOW - day * DAY + n * 300;
                events.push(Event::play(at + 1, time, 240, 240, Kind::Finished));
            }
        }
    }
    let scores = Scores::compute(&lib, events, NOW, &ScoreParams::default());
    let neighbours = |min_fit: f32| {
        let mut params = DailyParams::default();
        params.mix.min_fit = min_fit;
        params.cluster.max_clusters = 1;
        params.cluster.min_clusters = 1;
        let kinds = Kinds::new(&lib, (0..100).map(song).collect());
        let daily = build_daily(&lib, &scores, &sim, &kinds, None, &[], NOW / DAY, &params);
        let mix = daily
            .mixes
            .iter()
            .find(|m| daily.kind_of(m.slot) == 1)
            .unwrap();
        assert!(mix.picks.iter().any(|p| p.track <= 50));
        mix.picks.iter().filter(|p| p.track > 60).count()
    };
    assert_eq!(neighbours(DailyParams::default().mix.min_fit), 0);
    assert!(neighbours(0.0) > 5, "this is what the rule keeps out");
}

#[test]
fn songs_with_too_few_artists_get_no_mix_of_their_own() {
    let lib = library();
    let params = DailyParams::default();
    let of = |artists: std::ops::Range<usize>| -> Vec<usize> {
        (0..lib.len())
            .filter(|&ix| artists.contains(&lib.credited_artist_of(ix)))
            .collect()
    };
    assert!(enough_for_a_mix(&lib, &of(0..4), &params));
    assert!(
        !enough_for_a_mix(&lib, &of(0..3), &params),
        "120 songs, but by three"
    );
    assert!(
        !enough_for_a_mix(&lib, &[0, 40, 80, 120], &params),
        "four songs"
    );
}
