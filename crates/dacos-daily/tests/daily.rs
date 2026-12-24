//! The daily job end to end, on the invented library and listener.

use std::collections::HashSet;
use std::path::PathBuf;

use dacos_daily::date::DAY;
use dacos_daily::{Params, RefreshOptions, Today, build, catalog, demo, refresh};
use dacos_events::{Event, Kind};
use dacos_library::{LibIndex, Sounds};
use dacos_rec::Pool;
use dacos_ui_model::Adventurousness;

const TODAY: u32 = 20_805;
const NOON: u32 = TODAY * DAY + 12 * 3600;

fn setup() -> (LibIndex, Vec<Event>) {
    let index = demo::library();
    let events = demo::history(&index, NOON);
    (index, events)
}

fn first_build() -> (LibIndex, Vec<Event>, Today) {
    let (index, events) = setup();
    let today = build(&index, &events, None, NOON, 0, &Params::default());
    (index, events, today)
}

fn all_tracks(today: &Today) -> Vec<u32> {
    today
        .mixes
        .iter()
        .flat_map(|m| m.picks.iter().map(|p| p.track))
        .collect()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dacos-daily-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_listeners_tastes_become_named_mixes() {
    let (index, events, today) = first_build();
    assert_eq!(today.day, TODAY);
    assert!(!today.cold);
    assert_eq!(today.inputs.events, events.len() as u64);
    assert!(
        (3..=6).contains(&today.mixes.len()),
        "{} mixes",
        today.mixes.len()
    );

    let titles: Vec<&str> = today.mixes.iter().map(|m| m.title.as_str()).collect();
    for genre in ["Hard Bop", "Dream Pop", "Trip Hop", "Folk", "Soul"] {
        assert!(
            titles.iter().any(|t| t.starts_with(genre)),
            "no mix named for {genre}: {titles:?}"
        );
    }
    let distinct: HashSet<&str> = titles.iter().copied().collect();
    assert_eq!(distinct.len(), titles.len(), "no two mixes share a name");

    // Every mix is made of its own genre, names real artists, and no track is in two mixes.
    for mix in &today.mixes {
        assert!(
            mix.picks.len() >= 40,
            "{}: {} tracks",
            mix.title,
            mix.picks.len()
        );
        let genre = mix.title.split(" · ").next().unwrap();
        for pick in &mix.picks {
            let track = index.track(pick.track).expect("picks are library tracks");
            assert!(
                track.genres.iter().any(|g| g == genre),
                "{} in {}",
                track.title,
                mix.title
            );
        }
        let first_named = mix.subtitle.split(", ").next().unwrap();
        assert!(
            mix.picks
                .iter()
                .any(|p| index.track(p.track).unwrap().artist == first_named)
        );
        assert!(mix.subtitle.ends_with(" and more"));
    }
    let tracks = all_tracks(&today);
    assert_eq!(tracks.iter().collect::<HashSet<_>>().len(), tracks.len());

    // The styles never played are in no mix. There would be a place for one,
    // but in months of listening they were not chosen once.
    for &track in &tracks {
        let genre = index.track(track).unwrap().genres[0].as_str();
        assert!(!["Ambient", "Post-Punk", "Techno"].contains(&genre));
    }
}

#[test]
fn an_old_favourite_comes_back_as_rediscoveries() {
    let (_, _, today) = first_build();
    let folk = today
        .mixes
        .iter()
        .find(|m| m.title.starts_with("Folk"))
        .unwrap();
    let rediscovered = folk
        .picks
        .iter()
        .filter(|p| p.pool == Pool::Rediscover)
        .count();
    let familiar = folk
        .picks
        .iter()
        .filter(|p| p.pool == Pool::Familiar)
        .count();
    assert!(rediscovered >= 10, "{rediscovered} rediscoveries");
    assert_eq!(familiar, 0, "nothing in it was played in four months");

    let jazz = today
        .mixes
        .iter()
        .find(|m| m.title.starts_with("Hard Bop"))
        .unwrap();
    assert!(
        jazz.picks
            .iter()
            .filter(|p| p.pool == Pool::Familiar)
            .count()
            >= 15
    );
    assert!(
        jazz.picks
            .iter()
            .filter(|p| p.pool == Pool::Unheard)
            .count()
            >= 8
    );
}

#[test]
fn the_same_day_gives_the_same_mixes_and_the_next_day_different_ones() {
    let (index, events, today) = first_build();
    // Later the same day, after more listening: nothing changes.
    let mut later_events = events.clone();
    for (n, pick) in today.mixes[0].picks.iter().take(6).enumerate() {
        let time = NOON + 600 * n as u32;
        later_events.push(Event::play(
            pick.track,
            time,
            5,
            200,
            dacos_events::Kind::Skipped,
        ));
    }
    let again = build(
        &index,
        &later_events,
        None,
        NOON + 3 * 3600,
        0,
        &Params::default(),
    );
    assert!(
        again.mixes == today.mixes,
        "regenerating later the same day changes nothing"
    );
    assert!(again.clusters == today.clusters);
    assert_eq!(again.built_at, NOON + 3 * 3600);

    // Tomorrow, carrying today's state forward.
    let tomorrow_noon = NOON + DAY;
    let events = demo::history(&index, tomorrow_noon);
    let tomorrow = build(
        &index,
        &events,
        Some(&today),
        tomorrow_noon,
        0,
        &Params::default(),
    );
    assert_eq!(tomorrow.day, TODAY + 1);
    assert_eq!(
        tomorrow.clustered_on, today.clustered_on,
        "no full clustering a day later"
    );

    // Every slot keeps its number and its name.
    let names = |t: &Today| -> Vec<(u8, String)> {
        t.mixes.iter().map(|m| (m.slot, m.title.clone())).collect()
    };
    assert_eq!(names(&tomorrow), names(&today));

    // The mixes moved on, within the limit on repeats.
    assert!(tomorrow.mixes != today.mixes, "there is daily variety");
    for (new, old) in tomorrow.mixes.iter().zip(&today.mixes) {
        let before: HashSet<u32> = old.picks.iter().map(|p| p.track).collect();
        let repeats = new
            .picks
            .iter()
            .filter(|p| before.contains(&p.track))
            .count();
        let share = repeats as f32 / new.picks.len() as f32;
        assert!(
            share <= 0.5,
            "{}: {share:.2} of tomorrow's mix repeats today's",
            new.title
        );
    }

    // Today's mixes are remembered as recent, newest first.
    assert_eq!(tomorrow.recent.len(), today.mixes.len());
    assert!(tomorrow.recent.iter().all(|r| r.day == TODAY));
    assert_eq!(
        tomorrow.recent[0].tracks,
        today.mixes[0]
            .picks
            .iter()
            .map(|p| p.track)
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_week_of_days_keeps_slots_stable_and_history_short() {
    let (index, _, mut state) = first_build();
    let first_names: Vec<(u8, String)> = state
        .mixes
        .iter()
        .map(|m| (m.slot, m.title.clone()))
        .collect();
    for step in 1..=9u32 {
        let now = NOON + step * DAY;
        let events = demo::history(&index, now);
        state = build(&index, &events, Some(&state), now, 0, &Params::default());
        // The file form is what is really carried from day to day.
        state = Today::parse(&state.to_text()).unwrap();
    }
    assert_eq!(state.day, TODAY + 9);
    assert!(
        state.clustered_on > TODAY,
        "a full clustering ran within the week"
    );
    let slots: Vec<u8> = state.mixes.iter().map(|m| m.slot).collect();
    assert_eq!(
        slots,
        first_names.iter().map(|(s, _)| *s).collect::<Vec<_>>()
    );
    for ((_, before), mix) in first_names.iter().zip(&state.mixes) {
        let genre = before.split(" · ").next().unwrap();
        assert!(
            mix.title.starts_with(genre),
            "{before} became {}",
            mix.title
        );
    }
    for mix in &state.mixes {
        let kept = state.recent.iter().filter(|r| r.slot == mix.slot).count();
        assert_eq!(kept, 3, "three earlier mixes per slot, no more");
    }
    assert!(state.recent.windows(2).all(|w| w[0].day >= w[1].day));
}

#[test]
fn no_history_gives_library_mixes_over_the_whole_collection() {
    let index = demo::library();
    let today = build(&index, &[], None, NOON, 0, &Params::default());
    assert!(today.cold);
    assert!((3..=6).contains(&today.mixes.len()));
    let genres: HashSet<&str> = all_tracks(&today)
        .iter()
        .map(|&t| index.track(t).unwrap().genres[0].as_str())
        .collect();
    assert!(
        genres.len() >= 4,
        "drawn from across the library: {genres:?}"
    );
    assert!(
        today
            .mixes
            .iter()
            .all(|m| !m.title.is_empty() && !m.picks.is_empty())
    );
    // With nothing played there is no "like X" to offer, least of all the
    // track itself.
    let shown = catalog(&index, Some(&today), NOON, 0);
    for mix in shown.mixes() {
        assert!(
            mix.reasons.iter().all(|r| r == "New to you"),
            "{:?}",
            mix.reasons
        );
    }
}

/// A small collection as people tag them: three kinds of music with a few
/// artists each, one album under a finer tag of one of them, and albums that
/// are the only one of their kind. All from the same few years, so release
/// years say nothing.
fn small_collection() -> LibIndex {
    let mut tracks = Vec::new();
    let mut add = |artist: &str, genre: &str, albums: u32, per_album: u16| {
        for album in 0..albums {
            for n in 1..=per_album {
                tracks.push(dacos_library::LibTrack {
                    id: tracks.len() as u32 + 1,
                    artist: artist.to_string(),
                    album: format!("{artist} {album}"),
                    title: format!("{artist} {album}.{n}"),
                    disc: 1,
                    track: n,
                    duration_s: 200,
                    year: 2018 + (tracks.len() % 5) as u16,
                    genres: if genre.is_empty() {
                        Vec::new()
                    } else {
                        vec![genre.to_string()]
                    },
                    ..dacos_library::LibTrack::default()
                });
            }
        }
    };
    for artist in ["Jay One", "Jay Two", "Jay Three", "Jay Four", "Jay Five"] {
        add(artist, "Jazz", 2, 4);
    }
    add("Vee Jay", "Vocal Jazz", 1, 3);
    for artist in ["Rocco", "Roxy", "Rourke", "Rhodes"] {
        add(artist, "Rock", 2, 4);
    }
    for artist in ["Poppy", "Pim", "Pax", "Polly"] {
        add(artist, "Pop", 2, 3);
    }
    for (artist, genre) in [
        ("Lone Latin", "Latin"),
        ("Lone Dance", "EDM"),
        ("Lone Score", "Film Soundtrack"),
        ("Lone East", "Mizrahi"),
        ("Lone Blank", ""),
    ] {
        add(artist, genre, 1, 2);
    }
    LibIndex::new(tracks)
}

#[test]
fn music_that_is_like_nothing_else_is_left_out_of_the_mixes() {
    let index = small_collection();
    let params = Params::default();
    let today = build(&index, &[], None, NOON, 0, &params);
    assert!(today.cold);

    // Three mixes, each one kind of music. The albums that are the only one
    // of their kind used to be put in whichever mix was from the same years.
    let titles: Vec<&str> = today.mixes.iter().map(|m| m.title.as_str()).collect();
    assert_eq!(titles, ["Jazz", "Rock", "Pop"]);
    let genre_of = |id: u32| {
        index
            .track(id)
            .unwrap()
            .genres
            .first()
            .cloned()
            .unwrap_or_default()
    };
    for mix in &today.mixes {
        for pick in &mix.picks {
            let genre = genre_of(pick.track);
            assert!(
                genre.ends_with(&mix.title),
                "{genre:?} in the {} mix",
                mix.title
            );
        }
    }
    let picked = all_tracks(&today);
    assert!(
        picked
            .iter()
            .all(|&t| !index.track(t).unwrap().artist.starts_with("Lone")),
    );

    // Nor are they without that rule: they are of other kinds of music.
    let mut forced = Params::default();
    forced.daily.cluster.min_link = 0.0;
    let before = build(&index, &[], None, NOON, 0, &forced);
    assert!(
        !all_tracks(&before)
            .iter()
            .any(|&t| index.track(t).unwrap().artist.starts_with("Lone")),
    );

    // "Vocal Jazz" belongs with "Jazz": its album is in that cluster.
    let anchors_of = |slot: u8| {
        &today
            .clusters
            .iter()
            .find(|c| c.slot == slot)
            .unwrap()
            .anchors
    };
    let artist_of = |id: &u32| index.track(*id).unwrap().artist.as_str();
    let jazz = today.mixes.iter().find(|m| m.title == "Jazz").unwrap().slot;
    assert!(anchors_of(jazz).iter().any(|t| artist_of(t) == "Vee Jay"));

    // The five loners are remembered as left out, and saved.
    let mut left: Vec<&str> = today.left_out.iter().map(artist_of).collect();
    left.sort_unstable();
    assert_eq!(
        left,
        [
            "Lone Blank",
            "Lone Dance",
            "Lone East",
            "Lone Latin",
            "Lone Score"
        ]
    );
    assert_eq!(Today::parse(&today.to_text()).unwrap(), today);

    // They are not news the next day: the clusters stand for their week.
    let tomorrow = build(&index, &[], Some(&today), NOON + DAY, 0, &params);
    assert_eq!(tomorrow.clustered_on, today.clustered_on);
    assert_eq!(tomorrow.clusters, today.clusters);
    assert_eq!(tomorrow.left_out, today.left_out);
}

/// The demo library with a second file for every third track, as a card has
/// when songs are also copied into playlist folders. Returns the index and
/// (kept id, copy id) for each.
fn with_copies() -> (LibIndex, Vec<(u32, u32)>) {
    let mut index = demo::library();
    let originals: Vec<_> = index.tracks.iter().step_by(3).cloned().collect();
    let mut pairs = Vec::new();
    for mut track in originals {
        let kept = track.id;
        track.id = index.allocate_id();
        track.path = format!("Playlists/Copies/{}", track.path.replace('/', " - "));
        pairs.push((kept, track.id));
        index.tracks.push(track);
    }
    (index, pairs)
}

#[test]
fn a_song_stored_twice_is_listed_and_offered_once() {
    let plain = demo::library();
    let (index, pairs) = with_copies();
    assert!(pairs.len() > 400);
    let copy_ids: HashSet<u32> = pairs.iter().map(|&(_, copy)| copy).collect();
    let events = demo::history(&plain, NOON);

    // The copies change nothing: the mixes are those of the library without them.
    let params = Params::default();
    let expected = build(&plain, &events, None, NOON, 0, &params);
    let today = build(&index, &events, None, NOON, 0, &params);
    assert_eq!(all_tracks(&today), all_tracks(&expected));
    assert!(all_tracks(&today).iter().all(|t| !copy_ids.contains(t)));

    // Nor does it matter which of the two files was played.
    let copy_of: std::collections::HashMap<u32, u32> = pairs.iter().copied().collect();
    let through_copies: Vec<Event> = events
        .iter()
        .map(|&e| Event {
            subject: copy_of.get(&e.subject).copied().unwrap_or(e.subject),
            ..e
        })
        .collect();
    assert_ne!(through_copies, events, "some plays went through a copy");
    let same = build(&index, &through_copies, None, NOON, 0, &params);
    assert_eq!(same.mixes, today.mixes);
    assert_eq!(same.clusters, today.clusters);

    // With no history either: no song twice in the Library Mixes.
    let cold = build(&index, &[], None, NOON, 0, &params);
    let picked = all_tracks(&cold);
    assert!(picked.iter().all(|t| !copy_ids.contains(t)));
    assert_eq!(picked.iter().collect::<HashSet<_>>().len(), picked.len());

    // The lists show each song once.
    let shown = catalog(&index, Some(&today), NOON, 0);
    assert_eq!(shown.tracks().len(), plain.tracks.len());
    assert!(shown.tracks().iter().all(|t| !copy_ids.contains(&t.id)));
    assert_eq!(
        shown.albums().len(),
        catalog(&plain, None, NOON, 0).albums().len()
    );
}

#[test]
fn mixes_saved_before_copies_were_recognised_still_show_each_song_once() {
    let (index, pairs) = with_copies();
    let events = demo::history(&demo::library(), NOON);
    let today = build(&index, &events, None, NOON, 0, &Params::default());
    let copy_of: std::collections::HashMap<u32, u32> = pairs.iter().copied().collect();

    // A saved file that names the second file of a song, and also names a
    // song through both of its files.
    let mut old = today.clone();
    let picks = &mut old.mixes[0].picks;
    let at = picks
        .iter()
        .position(|p| copy_of.contains_key(&p.track))
        .expect("a pick that has a copy");
    let kept = picks[at].track;
    picks[at].track = copy_of[&kept];
    let mut twice = picks[at];
    twice.track = kept;
    picks.push(twice);

    let shown = catalog(&index, Some(&old), NOON, 0);
    let before = catalog(&index, Some(&today), NOON, 0);
    assert_eq!(shown.mixes()[0].tracks, before.mixes()[0].tracks);
    assert_eq!(
        shown.mixes()[0].reasons.len(),
        shown.mixes()[0].tracks.len()
    );
}

#[test]
fn a_library_without_tags_is_still_grouped_into_the_listeners_tastes() {
    // As a library built from a streaming history is: no genres, no years.
    let (tagged, events) = setup();
    let mut index = tagged.clone();
    for track in &mut index.tracks {
        track.genres.clear();
        track.year = 0;
    }
    let today = build(&index, &events, None, NOON, 0, &Params::default());

    // Nothing to name the mixes with, so they are numbered.
    assert!(
        (3..=6).contains(&today.mixes.len()),
        "{} mixes",
        today.mixes.len()
    );
    for mix in &today.mixes {
        assert_eq!(mix.title, format!("Daily Mix {}", mix.slot + 1));
        assert!(!mix.subtitle.is_empty());
    }

    // But each holds one taste, found from what was played together. The
    // taste of a track is the genre it had before the tags were removed.
    let taste_of = |track: u32| tagged.track(track).unwrap().genres[0].as_str();
    let mut found = HashSet::new();
    for mix in &today.mixes {
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for pick in &mix.picks {
            let taste = taste_of(pick.track);
            match counts.iter_mut().find(|c| c.0 == taste) {
                Some(c) => c.1 += 1,
                None => counts.push((taste, 1)),
            }
        }
        counts.sort_by_key(|c| std::cmp::Reverse(c.1));
        let (taste, most) = counts[0];
        let share = most as f32 / mix.picks.len() as f32;
        assert!(
            share >= 0.95,
            "{}: {share:.2} {taste}, {counts:?}",
            mix.title
        );
        assert!(
            mix.picks.len() >= 30,
            "{}: {} tracks",
            mix.title,
            mix.picks.len()
        );
        found.insert(taste);
    }
    for taste in ["Hard Bop", "Dream Pop", "Trip Hop", "Folk", "Soul"] {
        assert!(found.contains(taste), "no mix for {taste}: {found:?}");
    }

    // Without tags there is no way to reach music by artists never played,
    // so every pick is by an artist the listener knows.
    let known: HashSet<&str> = events
        .iter()
        .map(|e| index.track(e.subject).unwrap().artist.as_str())
        .collect();
    for track in all_tracks(&today) {
        assert!(known.contains(index.track(track).unwrap().artist.as_str()));
    }
}

#[test]
fn the_clusters_survive_the_library_changing_underneath() {
    let (index, _, today) = first_build();

    // Next day: an artist's files are gone, another album is retitled (so
    // album numbering shifts), and new music has arrived.
    let mut changed = index.clone();
    for track in &mut changed.tracks {
        if track.artist == "Renzo Albiani" {
            track.missing = true;
        }
        if track.artist == "Marrow Lake" {
            track.album = format!("{} (Deluxe)", track.album);
        }
    }
    let first_new_id = changed.next_id();
    for number in 1..=10u16 {
        let mut track = index.tracks[0].clone();
        track.id = first_new_id + u32::from(number) - 1;
        track.artist = "A New Arrival".into();
        track.album = "Aardvark Sessions".into();
        track.title = format!("Take {number}");
        track.track = number;
        track.path = format!("new/{number}.flac");
        changed.tracks.push(track);
    }
    let changed = LibIndex::parse(&changed.to_tsv()).unwrap();

    let now = NOON + DAY;
    let events = demo::history(&index, now);
    let tomorrow = build(&changed, &events, Some(&today), now, 0, &Params::default());
    assert_eq!(
        tomorrow.clustered_on, today.clustered_on,
        "the old clusters were recognised"
    );
    let names = |t: &Today| -> Vec<(u8, String)> {
        t.mixes.iter().map(|m| (m.slot, m.title.clone())).collect()
    };
    assert_eq!(names(&tomorrow), names(&today));
    for track in all_tracks(&tomorrow) {
        assert_ne!(changed.track(track).unwrap().artist, "Renzo Albiani");
    }

    // And the screens only list what is there.
    let shown = catalog(&changed, Some(&tomorrow), now, 0);
    assert!(shown.artists().iter().all(|a| a.name != "Renzo Albiani"));
    assert!(shown.artists().iter().any(|a| a.name == "A New Arrival"));
    for mix in shown.mixes() {
        assert_eq!(mix.tracks.len(), mix.reasons.len());
        assert!(mix.tracks.iter().all(|&t| shown.track(t).is_some()));
    }
}

#[test]
fn refresh_keeps_todays_mixes_until_the_day_or_the_inputs_change() {
    let (index, events) = setup();
    let dir = scratch("refresh");
    let state = dir.join("today.tsv");
    let params = Params::default();
    let go = |events: &[Event], now: u32, options: RefreshOptions| {
        refresh(&index, events, Some(&state), now, 0, &params, options).unwrap()
    };

    let first = go(&events, NOON, RefreshOptions::default());
    assert!(!first.loaded);
    assert!(first.warning.is_none());
    assert!(Today::read(&state).unwrap() == first.today);

    // Later the same day: the saved mixes are used as they are.
    let second = go(&events, NOON + 5 * 3600, RefreshOptions::default());
    assert!(second.loaded);
    assert!(second.today == first.today);

    // Before 04:00 the next morning it is still the same day.
    let small_hours = (TODAY + 1) * DAY + 3 * 3600;
    assert!(go(&events, small_hours, RefreshOptions::default()).loaded);

    // More listening arrived (a new import): build again, same day.
    let mut more = events.clone();
    more.push(Event::play(
        1,
        NOON - 60,
        200,
        200,
        dacos_events::Kind::Finished,
    ));
    let third = go(&more, NOON + 6 * 3600, RefreshOptions::default());
    assert!(!third.loaded);
    assert_eq!(third.today.inputs.events, events.len() as u64 + 1);
    assert!(
        third.today.recent.is_empty(),
        "today's own earlier mix is not history"
    );

    // Plays logged with no clock set (the player's reads 2020) do not
    // change today's mixes: they wait for the day to turn, as dated plays
    // made today do.
    let mut undated = more.clone();
    for track in [2, 3, 2, 3, 2] {
        let mut play = Event::play(track, 1_583_135_115, 200, 200, dacos_events::Kind::Finished);
        play.clock_untrusted = true;
        undated.push(play);
    }
    let same_day = go(&undated, NOON + 7 * 3600, RefreshOptions::default());
    assert!(
        same_day.loaded,
        "undated plays do not rebuild the day's mixes"
    );
    assert!(same_day.today == third.today);

    // Looking at another date without saving leaves the file alone.
    let preview = go(
        &more,
        NOON + 3 * DAY,
        RefreshOptions {
            force: false,
            save: false,
        },
    );
    assert!(!preview.loaded);
    assert_eq!(preview.today.day, TODAY + 3);
    assert!(
        Today::read(&state).unwrap() == third.today,
        "a preview is not saved"
    );

    // The next day: new mixes, with yesterday's remembered.
    let next = go(&more, NOON + DAY, RefreshOptions::default());
    assert!(!next.loaded);
    assert_eq!(next.today.day, TODAY + 1);
    assert!(!next.today.recent.is_empty());
    assert!(Today::read(&state).unwrap() == next.today);

    // Forcing rebuilds even when nothing changed, and gives the same mixes.
    let forced = go(
        &more,
        NOON + DAY + 60,
        RefreshOptions {
            force: true,
            save: true,
        },
    );
    assert!(!forced.loaded);
    assert!(forced.today.mixes == next.today.mixes);

    std::fs::remove_dir_all(&dir).unwrap();
}

/// The library can fill neither the familiar nor the new part of its mixes:
/// what there is was all taken, whatever the split was to be.
#[test]
fn the_setting_changes_the_mixes_of_a_small_library_too() {
    let (mut index, events) = setup();
    index.tracks.retain(|t| t.id % 4 == 0);
    let mixes = |adventurousness| {
        let params = Params {
            adventurousness,
            ..Params::default()
        };
        build(&index, &events, None, NOON, 0, &params)
    };
    let [familiar, balanced, adventurous] = Adventurousness::ALL.map(mixes);
    // The mix of new music is what it says, whatever was asked.
    let of = |today: &Today, unheard: bool| -> usize {
        let picks = today.mixes.iter().flat_map(|m| &m.picks);
        picks
            .filter(|p| (p.pool == Pool::Unheard) == unheard)
            .count()
    };
    assert!(balanced.mixes.iter().any(|m| m.picks.len() < 50), "small");
    assert!(of(&familiar, true) < of(&balanced, true));
    for mix in &familiar.mixes {
        let new = mix.picks.iter().filter(|p| p.pool == Pool::Unheard);
        let most = (mix.picks.len() as f32 * 0.25).round() as usize;
        assert!(mix.picks.len() <= 10 || new.count() <= most, "{mix:?}");
    }
    // A shorter mix has room for fewer songs of one artist, so a known one may
    // go too, but not many.
    assert!(of(&familiar, false) * 10 >= of(&balanced, false) * 9);
    assert!(of(&adventurous, true) >= of(&balanced, true));
    assert!(of(&adventurous, false) <= of(&balanced, false));

    // With nothing heard yet there is nothing familiar to keep to.
    let cold = |adventurousness| {
        let params = Params {
            adventurousness,
            ..Params::default()
        };
        build(&index, &[], None, NOON, 0, &params)
    };
    let sizes = |t: Today| t.mixes.iter().map(|m| m.picks.len()).collect::<Vec<_>>();
    assert_eq!(
        sizes(cold(Adventurousness::Familiar)),
        sizes(cold(Adventurousness::Balanced))
    );
}

#[test]
fn a_damaged_saved_file_is_reported_and_replaced() {
    let (index, events) = setup();
    let dir = scratch("damaged");
    let state = dir.join("today.tsv");
    std::fs::write(&state, "not a mixes file\n").unwrap();
    let got = refresh(
        &index,
        &events,
        Some(&state),
        NOON,
        0,
        &Params::default(),
        RefreshOptions::default(),
    )
    .unwrap();
    assert!(!got.loaded);
    assert!(got.warning.unwrap().contains("ignoring the saved mixes"));
    assert!(Today::read(&state).unwrap() == got.today);

    // With nowhere to save, it still builds.
    let unsaved = refresh(
        &index,
        &events,
        None,
        NOON,
        0,
        &Params::default(),
        RefreshOptions::default(),
    )
    .unwrap();
    assert!(unsaved.today.mixes == got.today.mixes);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_catalogue_shows_the_mixes_with_a_reason_for_every_track() {
    let (index, _, today) = first_build();
    let shown = catalog(&index, Some(&today), NOON, 0);
    assert_eq!(shown.artists().len(), 48);
    assert_eq!(shown.tracks().len(), index.tracks.len());
    assert_eq!(shown.mixes().len(), today.mixes.len());
    let mut seen = HashSet::new();
    for (mix, saved) in shown.mixes().iter().zip(&today.mixes) {
        assert_eq!(mix.title, saved.title);
        assert_eq!(mix.tracks.len(), saved.picks.len());
        assert_eq!(mix.reasons.len(), mix.tracks.len());
        for reason in &mix.reasons {
            assert!(!reason.is_empty());
            assert!(
                reason.chars().count() <= 30,
                "too long for the header: {reason}"
            );
            seen.insert(reason.split(' ').next().unwrap().to_string());
        }
    }
    // Familiar, rediscovered and new picks are all explained.
    for start in ["On", "Not", "New"] {
        assert!(
            seen.contains(start),
            "no reason starting with {start:?}: {seen:?}"
        );
    }
}

#[test]
fn new_music_is_named_saved_and_says_when_it_came() {
    let mut index = small_collection();
    let now = 20_810 * DAY + 12 * 3600;
    let newest: Vec<u32> = index.tracks.iter().rev().take(10).map(|t| t.id).collect();
    for track in index.tracks.iter_mut().filter(|t| newest.contains(&t.id)) {
        // Downloaded this morning, after the day's mixes were due.
        track.mtime = u64::from(now - 3600);
    }
    let today = build(&index, &[], None, now, 0, &Params::default());
    let mix = today.mixes.last().unwrap();
    assert_eq!((mix.slot, mix.title.as_str()), (6, "New Music"));
    assert!(mix.picks.iter().all(|p| newest.contains(&p.track)));
    assert_eq!(Today::parse(&today.to_text()).as_ref(), Ok(&today));
    let shown = catalog(&index, Some(&today), now, 0);
    let reasons = &shown.mix(6).unwrap().reasons;
    assert!(
        reasons.iter().all(|r| r == "New · added 23 Dec"),
        "{reasons:?}"
    );
}

/// Every song of a genre sounds much like the others of it, and no genre like
/// another.
fn sounds_of(index: &LibIndex) -> Sounds {
    let mut genres: Vec<&str> = index.tracks.iter().map(|t| t.genres[0].as_str()).collect();
    genres.sort_unstable();
    genres.dedup();
    let mut sounds = Sounds::new(1, genres.len() + 4);
    for track in &index.tracks {
        let mut sound = vec![0i16; sounds.numbers];
        let genre = genres.iter().position(|g| *g == track.genres[0]);
        sound[genre.unwrap()] = 9_000;
        for (n, own) in sound[genres.len()..].iter_mut().enumerate() {
            *own = (track.id.wrapping_mul(2_654_435_761) >> (n * 7) & 0xfff) as i16;
        }
        sounds.insert(track.id, &sound);
    }
    sounds
}

#[test]
fn a_library_without_tags_or_listening_is_grouped_by_how_it_sounds() {
    let tagged = demo::library();
    let mut bare = tagged.clone();
    for track in &mut bare.tracks {
        track.genres.clear();
    }
    let heard = Params {
        sounds: sounds_of(&tagged),
        ..Params::default()
    };
    let of_one_genre = |today: &Today| {
        let genre = |track: u32| tagged.track(track).unwrap().genres[0].as_str();
        let one = |picks: &[u32]| picks.iter().all(|&t| genre(t) == genre(picks[0]));
        let mixes = today.mixes.iter();
        let picks = mixes.map(|m| m.picks.iter().map(|p| p.track).collect::<Vec<_>>());
        picks.filter(|picks| one(picks)).count()
    };
    let deaf = build(&bare, &[], None, NOON, 0, &Params::default());
    let today = build(&bare, &[], None, NOON, 0, &heard);
    assert!(today.mixes.len() >= 3, "{} mixes", today.mixes.len());
    assert_eq!(of_one_genre(&today), today.mixes.len());
    assert!(of_one_genre(&deaf) < 3, "it was the sound that did it");
}

#[test]
fn the_music_is_grouped_again_once_much_more_of_it_was_listened_to() {
    let (index, events, first) = first_build();
    let all = sounds_of(&index);
    let some = |share: usize| {
        let mut sounds = Sounds::new(all.network, all.numbers);
        let tracks = index.tracks.iter().take(index.tracks.len() * share / 100);
        tracks.for_each(|t| sounds.insert(t.id, all.of(t.id).unwrap()));
        Params {
            sounds,
            ..Params::default()
        }
    };
    let next = |before: &Today, days: u32, share: usize| {
        let now = NOON + days * DAY;
        let today = build(&index, &events, Some(before), now, 0, &some(share));
        // As it is after a night with the player off.
        Today::parse(&today.to_text()).unwrap()
    };
    assert_eq!((first.clustered_on, first.sounds), (TODAY, 0));
    let deaf = next(&first, 1, 0);
    assert_eq!(deaf.clustered_on, TODAY, "in the middle of the week");
    let half = next(&deaf, 2, 50);
    assert_eq!(half.clustered_on, TODAY + 2);
    assert_eq!(half.sounds as usize, index.tracks.len() / 2);
    let little_more = next(&half, 3, 55);
    assert_eq!(little_more.clustered_on, TODAY + 2);
    assert_eq!(little_more.sounds, half.sounds);
    let whole = next(&little_more, 4, 100);
    assert_eq!(whole.clustered_on, TODAY + 4);

    // The mixes stay where they were, under their names.
    let named = |today: &Today| -> Vec<(u8, String)> {
        let first = |t: &str| t.split(" · ").next().unwrap().to_string();
        let mixes = today.mixes.iter();
        mixes.map(|m| (m.slot, first(&m.title))).collect()
    };
    assert_eq!(named(&whole), named(&first));
}

/// How a song sounds: how much there is in it of metal, of indie and of jazz.
type Sounding = [i16; 3];
const METAL: Sounding = [22_000, 0, 0];
const INDIE: Sounding = [0, 22_000, 0];
const JAZZ: Sounding = [0, 0, 22_000];

/// What the owner's card has and what went wrong on it (2026-12-24): metal,
/// a quiet band and Israeli singers, nearly all of it tagged "Rock". Metal is
/// played most, and now and then something of the others.
fn tagged_rock(days: u32) -> (LibIndex, Vec<Event>, Params) {
    let mut tracks = Vec::new();
    let mut sounds = dacos_library::Sounds::new(5, 3);
    let mut add = |artist: &str, tag: &str, sound: Sounding, songs: u32| {
        for n in 0..songs {
            let id = tracks.len() as u32 + 1;
            sounds.insert(id, &sound);
            tracks.push(dacos_library::LibTrack {
                id,
                artist: artist.to_string(),
                album: format!("{artist} {}", n / 4),
                title: format!("{artist} {n}"),
                disc: 1,
                track: n as u16 + 1,
                duration_s: 200,
                year: 2001,
                genres: vec![tag.to_string()],
                ..dacos_library::LibTrack::default()
            });
        }
    };
    for (n, artist) in ["Anvil", "Bolt", "Chain", "Drill"].iter().enumerate() {
        add(
            artist,
            if n < 2 { "Rock" } else { "Progressive Metal" },
            METAL,
            8,
        );
    }
    for artist in ["Quiet", "Hush", "Lull", "Murmur"] {
        add(artist, "Rock", INDIE, 8);
    }
    for artist in ["אבנר", "בועז", "גלעד", "דורון"] {
        add(artist, "Rock", INDIE, 8);
    }
    for artist in ["Vee", "Wynn", "Yancey", "Zoot"] {
        add(artist, "Jazz", JAZZ, 8);
    }
    let index = LibIndex::new(tracks);
    let mut events = Vec::new();
    for day in 1..=days {
        let mut played: Vec<u32> = (0..5).map(|n| (day * 7 + n * 9) % 32).collect();
        // One song of a quiet band and one of a singer between the loud ones.
        played.push(32 + day % 4);
        played.push(64 + day % 4);
        for (n, ix) in played.into_iter().enumerate() {
            let time = NOON - day * DAY + n as u32 * 200;
            events.push(Event::play(ix + 1, time, 200, 200, Kind::Finished));
        }
    }
    let params = Params {
        sounds,
        styles: dacos_library::Styles::one_each(5, &["Metal", "Indie", "Jazz"], &[0, 1, 2]),
        ..Params::default()
    };
    (index, events, params)
}

fn artists_of(index: &LibIndex, today: &Today, title: &str) -> HashSet<String> {
    let mix = today.mixes.iter().find(|m| m.title == title);
    let mix = mix.unwrap_or_else(|| {
        let titles: Vec<&str> = today.mixes.iter().map(|m| m.title.as_str()).collect();
        panic!("no {title} in {titles:?}")
    });
    let artist = |id: u32| index.track(id).unwrap().artist.clone();
    mix.picks.iter().map(|p| artist(p.track)).collect()
}

#[test]
fn a_broad_tag_does_not_make_two_albums_one_taste() {
    let (index, events, params) = tagged_rock(10);
    let today = build(&index, &events, None, NOON, 0, &params);
    let of = |title: &str| {
        let mut artists: Vec<String> = artists_of(&index, &today, title).into_iter().collect();
        artists.sort_unstable();
        artists
    };
    assert_eq!(of("Metal"), ["Anvil", "Bolt", "Chain", "Drill"]);
    assert_eq!(of("Indie"), ["Hush", "Lull", "Murmur", "Quiet"]);
    assert_eq!(of("Israeli"), ["אבנר", "בועז", "גלעד", "דורון"]);
    // Not played yet, and there is a place and enough of it.
    assert_eq!(of("Jazz"), ["Vee", "Wynn", "Yancey", "Zoot"]);
    assert_eq!(today.mixes.len(), 4);

    // By the tags alone, as before, "Rock" is all one thing.
    let deaf = Params {
        styles: Default::default(),
        sounds: Default::default(),
        ..params
    };
    let before = build(&index, &events, None, NOON, 0, &deaf);
    assert!(!before.mixes.iter().any(|m| m.title == "Indie"));
}

#[test]
fn a_mix_is_shorter_rather_than_filled_with_another_kind() {
    let (index, events, params) = tagged_rock(10);
    let today = build(&index, &events, None, NOON, 0, &params);
    // Four artists with eight songs each: 32 at most, where a mix has 50.
    for mix in &today.mixes {
        assert!(
            (10..=32).contains(&mix.picks.len()),
            "{}: {}",
            mix.title,
            mix.picks.len()
        );
        assert_eq!(
            artists_of(&index, &today, &mix.title).len(),
            4,
            "{}",
            mix.title
        );
    }
}

#[test]
fn mixes_made_by_older_rules_are_made_anew_at_once() {
    let (index, events, params) = tagged_rock(10);
    let mut old = build(&index, &events, None, NOON, 0, &params);
    assert_eq!(old.inputs.rules, dacos_daily::job::RULES);
    assert_eq!(old.inputs.styles, 5);
    let clusters = old.clusters.clone();

    // As yesterday's rules left it: one group with everything in it.
    old.inputs.rules = 0;
    let all: Vec<u32> = clusters.iter().flat_map(|c| c.anchors.clone()).collect();
    old.clusters.truncate(1);
    old.clusters[0].anchors = all;
    let old = Today::parse(&old.to_text()).unwrap();
    assert_eq!((old.inputs.rules, old.inputs.styles), (0, 5));
    let next = build(&index, &events, Some(&old), NOON + DAY, 0, &params);
    assert_eq!(next.clustered_on, next.day);
    assert_eq!(next.mixes.len(), 4);

    // The day after they stand for their week again.
    let later = build(&index, &events, Some(&next), NOON + 2 * DAY, 0, &params);
    assert_eq!(later.clustered_on, next.clustered_on);
}

#[test]
fn a_kind_that_was_never_chosen_in_a_long_time_has_no_mix() {
    for (days, there) in [(10, true), (60, false)] {
        let (index, events, params) = tagged_rock(days);
        let today = build(&index, &events, None, NOON, 0, &params);
        assert_eq!(
            today.mixes.iter().any(|m| m.title == "Jazz"),
            there,
            "{days} days"
        );
        assert!(today.mixes.iter().any(|m| m.title == "Israeli"));
    }
}

#[test]
fn a_kind_that_was_tried_and_not_liked_has_no_mix() {
    let (index, mut events, params) = tagged_rock(10);
    for (n, song) in (97..=112).enumerate() {
        let time = NOON - DAY - 60 * n as u32;
        let mut tried = Event::play(song, time, 12, 200, Kind::Skipped);
        tried.user_started = true;
        events.push(tried);
    }
    events.sort_by_key(|e| e.time);
    let today = build(&index, &events, None, NOON, 0, &params);
    assert!(!today.mixes.iter().any(|m| m.title == "Jazz"));
}

#[test]
fn what_the_listener_says_a_song_is_holds_at_once() {
    let (index, mut events, params) = tagged_rock(10);
    let today = build(&index, &events, None, NOON, 0, &params);
    let of = |today: &Today, title: &str| artists_of(&index, today, title);
    assert!(of(&today, "Metal").contains("Anvil"));

    // "Anvil is Indie", said today, a minute after the mixes were made.
    let number = |name: &str| {
        let at = dacos_daily::kinds::NAMES.iter().position(|n| *n == name);
        at.unwrap() as u8 + 1
    };
    let says = |song: u32, record: Kind, kind: &str| Event {
        context_id: number(kind),
        ..Event::feedback(song, NOON + 60, record)
    };
    events.push(says(1, Kind::ArtistIs, "Indie"));
    let next = build(&index, &events, Some(&today), NOON + 120, 0, &params);
    assert_ne!(next.inputs, today.inputs, "so that they are made again");
    assert!(!of(&next, "Metal").contains("Anvil"));
    assert!(of(&next, "Indie").contains("Anvil"), "however it sounds");
    assert_eq!(Today::parse(&next.to_text()).unwrap(), next);

    // The others have kept their places.
    let slot =
        |today: &Today, title: &str| today.mixes.iter().find(|m| m.title == title).unwrap().slot;
    for title in ["Metal", "Indie", "Israeli"] {
        assert_eq!(slot(&next, title), slot(&today, title), "{title}");
    }

    // One song of another band alone.
    events.push(says(9, Kind::SongIs, "Israeli"));
    let last = build(&index, &events, Some(&next), NOON + 180, 0, &params);
    let has = |title: &str, id: u32| {
        let mix = last.mixes.iter().find(|m| m.title == title).unwrap();
        mix.picks.iter().any(|p| p.track == id)
    };
    assert!(!has("Metal", 9) && of(&last, "Metal").contains("Bolt"));
    let israeli = of(&last, "Israeli");
    assert!(israeli.len() >= 4 && !of(&last, "Indie").contains("Bolt"));
}
