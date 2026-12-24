//! The daily job: build today's mixes, or keep the saved ones if they are
//! still today's.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use dacos_events::Event;
use dacos_library::{Copies, LibIndex, LibTrack, Sounds, Styles};
use dacos_rec::{
    AlbumId, BlendedSimilarity, ClusterState, CoPlay, CoPlayParams, DailyParams, Library, Reason,
    ScoreParams, Scores, Slot, Sound, TrackId, build_daily, enough_for_a_mix,
};

use dacos_ui_model::Adventurousness;

use crate::corrections::Corrections;
use crate::date::DAY;
use crate::kinds;
use crate::names::{self, ToName};
use crate::today::{Cluster, Inputs, Past, SavedMix, SavedPick, Today, Why};

/// The day's mixes change at this local hour, so a late night still belongs
/// to the day before (PRD FR-MIX-2).
pub const DAY_STARTS_AT_HOUR: u32 = 4;

/// Counted up whenever the rules by which the mixes are made change. Mixes
/// and groups made by others are not kept, not even for the day.
pub const RULES: u32 = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct Params {
    pub score: ScoreParams,
    pub coplay: CoPlayParams,
    pub daily: DailyParams,
    /// How many of a slot's earlier mixes count as "recent" for the limit on
    /// repeats, and are kept in the saved file.
    pub recent_mixes: usize,
    /// How the songs sound, as far as DACOS has listened to them.
    pub sounds: Sounds,
    /// What kinds of music those sounds are.
    pub styles: Styles,
    /// Moves the split of `daily.mix`.
    pub adventurousness: Adventurousness,
}

impl Default for Params {
    fn default() -> Self {
        Params {
            score: ScoreParams::default(),
            coplay: CoPlayParams::default(),
            daily: DailyParams::default(),
            recent_mixes: 3,
            sounds: Sounds::default(),
            styles: Styles::default(),
            adventurousness: Adventurousness::default(),
        }
    }
}

/// The local day number `now` belongs to. A day runs from 04:00 to 04:00.
pub fn local_day(now: u32, utc_offset_s: i32) -> u32 {
    let local = i64::from(now) + i64::from(utc_offset_s) - i64::from(DAY_STARTS_AT_HOUR * 3600);
    local.div_euclid(i64::from(DAY)).max(0) as u32
}

/// The instant (Unix seconds) at which local day `day` starts.
pub fn day_start(day: u32, utc_offset_s: i32) -> u32 {
    let start = i64::from(day) * i64::from(DAY) + i64::from(DAY_STARTS_AT_HOUR * 3600)
        - i64::from(utc_offset_s);
    start.clamp(0, i64::from(u32::MAX)) as u32
}

/// What the mixes are built from, reduced to what tells two inputs apart.
///
/// Plays logged while the clock was not set are not counted. A dated play
/// made today is left for tomorrow by [`build`], so building again gives
/// the same mixes; an undated one cannot be placed before or after the
/// start of the day, and would change today's mixes the moment it was
/// logged. Leaving them out here keeps the day's mixes as they are until
/// the day turns (PRD FR-MIX-2); the next day's are built from all of them.
/// The owner's player logs every play undated, its clock never having been
/// set, and its mixes changed on a second start the same day (2026-12-19).
pub fn inputs_of(index: &LibIndex, events: &[Event], params: &Params) -> Inputs {
    Inputs {
        library_next_id: index.next_id(),
        library_tracks: index.tracks.iter().filter(|t| !t.missing).count() as u32,
        events: events.iter().filter(|e| !e.clock_untrusted).count() as u64,
        adventurousness: params.adventurousness,
        rules: RULES,
        styles: params.styles.network,
        corrections: Corrections::read(index, events).mark(),
    }
}

/// Builds the mixes for the day `now` falls in.
///
/// `prev` is the last saved result, from any earlier day. Its clusters keep
/// the slots stable and its mixes limit repeats.
///
/// Listening is scored as of the start of the day (04:00), not as of `now`,
/// and plays after that instant are left for tomorrow. So the mixes of a day
/// do not depend on when in the day they are built: building them again
/// later, even after more listening, gives the same mixes (PRD FR-MIX-2).
pub fn build(
    index: &LibIndex,
    events: &[Event],
    prev: Option<&Today>,
    now: u32,
    utc_offset_s: i32,
    params: &Params,
) -> Today {
    let day = local_day(now, utc_offset_s);
    let lib = index.to_rec();
    // A song stored twice is one track to the recommender, and a play of
    // either file is a play of it.
    let copies = index.copies();
    let settled = || events.iter().map(|&e| copies.settle(e));
    let as_of = day_start(day, utc_offset_s).min(now);
    let scores = Scores::compute(&lib, settled(), as_of, &params.score);
    // Tags where there are tags, and what is played together everywhere:
    // a library built from a streaming history has only the second.
    let coplay = CoPlay::compute(&lib, &scores, settled(), &params.coplay);
    let sound = Sound::compute(&lib, params.sounds.numbers, |id| params.sounds.of(id));
    let sim = BlendedSimilarity::new(&lib, &coplay).with_sound(&sound);

    let enough = |songs: &[usize]| enough_for_a_mix(&lib, songs, &params.daily);
    // Not only what was said before today: it holds from the moment it is.
    let corrections = Corrections::read(index, events);
    let kinds = kinds::of_library(
        index,
        &lib,
        &params.sounds,
        &params.styles,
        &corrections,
        enough,
    );

    // A saved result from a later day (the clock went back, or a preview of
    // another date) is not history.
    let prev = prev.filter(|p| p.day <= day);
    let mut prev_state = prev.and_then(|p| cluster_state(p, &lib, &copies));
    // Much more is known of how the music sounds than when it was grouped:
    // it is grouped again, and not only at the end of the week.
    let grouped_by = prev.map_or(0, |p| p.sounds);
    let heard = sound.known() as u32;
    let by_other_rules =
        prev.is_some_and(|p| (p.inputs.rules, p.inputs.styles) != (RULES, params.styles.network));
    // A kind may have got the songs for a mix by what the listener said.
    let corrected = prev.is_some_and(|p| p.inputs.corrections != corrections.mark());
    if (heard > grouped_by + grouped_by / 4 || by_other_rules || corrected)
        && let Some(state) = &mut prev_state
    {
        state.clustered_on = 0;
    }
    let mut past = prev.map_or(Vec::new(), |p| earlier_mixes(p, day, params.recent_mixes));
    for mix in &mut past {
        for track in &mut mix.tracks {
            *track = copies.kept(*track);
        }
    }
    let recent = per_slot(&past);

    let mut asked = params.daily.clone();
    if params.adventurousness != Adventurousness::default() {
        let amount = params.adventurousness.amount();
        asked.mix = asked.mix.with_adventurousness(amount);
    }
    let daily = build_daily(
        &lib,
        &scores,
        &sim,
        &kinds,
        prev_state.as_ref(),
        &recent,
        day,
        &asked,
    );

    // A slot keeps its title between full clusterings while it is true, so a
    // mix does not change its name because a few songs are others.
    let genre_names = index.genre_names();
    let named: Vec<ToName> = daily
        .mixes
        .iter()
        .filter(|mix| mix.slot != dacos_rec::NEW_MUSIC_SLOT)
        .map(|mix| ToName {
            slot: mix.slot,
            kind: daily.kind_of(mix.slot),
            songs: mix
                .picks
                .iter()
                .filter_map(|p| lib.track_ix(p.track))
                .collect(),
        })
        .collect();
    let fresh = names::titles(&lib, &genre_names, daily.state.cold, &named);
    let title_of = |slot: u8| -> String {
        if slot == dacos_rec::NEW_MUSIC_SLOT {
            return names::NEW_MUSIC.to_string();
        }
        let Some(at) = named.iter().position(|m| m.slot == slot) else {
            return names::fallback(slot, daily.state.cold);
        };
        let kept = prev
            .filter(|p| !daily.reclustered && p.cold == daily.state.cold)
            .and_then(|p| p.mix(slot))
            .map(|m| m.title.clone())
            .filter(|t| !t.is_empty() && names::is_true(t, &lib, &genre_names, &named[at]));
        kept.unwrap_or_else(|| fresh[at].clone())
    };

    let by_id: HashMap<TrackId, &LibTrack> = index.tracks.iter().map(|t| (t.id, t)).collect();
    let mixes: Vec<SavedMix> = daily
        .mixes
        .iter()
        .filter(|mix| !mix.picks.is_empty())
        .map(|mix| {
            let artists: Vec<(u32, &str)> = mix
                .picks
                .iter()
                .filter_map(|p| {
                    let ix = lib.track_ix(p.track)?;
                    Some((
                        lib.artist_of(ix) as u32,
                        by_id.get(&p.track)?.artist.as_str(),
                    ))
                })
                .collect();
            SavedMix {
                slot: mix.slot,
                title: title_of(mix.slot),
                subtitle: names::subtitle(&artists),
                picks: mix
                    .picks
                    .iter()
                    .map(|p| SavedPick {
                        track: p.track,
                        pool: p.pool,
                        why: match p.reason {
                            Reason::Familiar => Why::Familiar,
                            Reason::Rediscover { last_played } => Why::Rediscover { last_played },
                            Reason::UnheardArtist { .. } => Why::KnownArtist,
                            Reason::UnheardSimilar { seed } => Why::SimilarTo { seed },
                            Reason::Unheard => Why::New,
                            Reason::Fits => Why::Fits,
                            Reason::Added { added } => Why::Added { added },
                        },
                    })
                    .collect(),
            }
        })
        .collect();

    // One track stands for each album: the lowest id on it.
    let mut first_track: Vec<Option<TrackId>> = vec![None; lib.albums().len()];
    for (ix, track) in lib.tracks().iter().enumerate() {
        first_track[lib.album_of(ix)].get_or_insert(track.id);
    }
    let clusters = daily
        .state
        .slots
        .iter()
        .map(|s| Cluster {
            slot: s.slot,
            anchors: s
                .albums
                .iter()
                .filter_map(|&id| first_track[lib.album_ix(id)?])
                .collect(),
        })
        .collect();
    let left_out = daily
        .state
        .left_out
        .iter()
        .filter_map(|&id| first_track[lib.album_ix(id)?])
        .collect();

    Today {
        day,
        built_at: now,
        cold: daily.state.cold,
        clustered_on: daily.state.clustered_on,
        sounds: if daily.reclustered { heard } else { grouped_by },
        inputs: inputs_of(index, events, params),
        clusters,
        left_out,
        mixes,
        recent: past,
    }
}

/// Yesterday's clusters in today's album numbers. An album is found through
/// the track that was saved for it, so this survives tracks being added,
/// removed or retagged. `None` if nothing of the old clusters is left.
fn cluster_state(prev: &Today, lib: &Library, copies: &Copies) -> Option<ClusterState> {
    let mut taken: HashSet<AlbumId> = HashSet::new();
    let slots: Vec<Slot> = prev
        .clusters
        .iter()
        .filter_map(|c| {
            let mut albums: Vec<AlbumId> = c
                .anchors
                .iter()
                .filter_map(|&track| lib.track_ix(copies.kept(track)))
                .map(|ix| lib.albums()[lib.album_of(ix)].id)
                // Two old albums can have merged into one; it stays in the first slot.
                .filter(|&album| taken.insert(album))
                .collect();
            albums.sort_unstable();
            (!albums.is_empty()).then_some(Slot {
                slot: c.slot,
                albums,
            })
        })
        .collect();
    let mut left_out: Vec<AlbumId> = prev
        .left_out
        .iter()
        .filter_map(|&track| lib.track_ix(copies.kept(track)))
        .map(|ix| lib.albums()[lib.album_of(ix)].id)
        .filter(|&album| taken.insert(album))
        .collect();
    left_out.sort_unstable();
    (!slots.is_empty()).then_some(ClusterState {
        clustered_on: prev.clustered_on,
        cold: prev.cold,
        slots,
        left_out,
    })
}

/// The mixes of days before `day`, newest first, at most `keep` per slot.
fn earlier_mixes(prev: &Today, day: u32, keep: usize) -> Vec<Past> {
    let mut past: Vec<Past> = Vec::new();
    if prev.day < day {
        past.extend(prev.mixes.iter().map(|m| Past {
            day: prev.day,
            slot: m.slot,
            tracks: m.picks.iter().map(|p| p.track).collect(),
        }));
    }
    past.extend(prev.recent.iter().filter(|r| r.day < day).cloned());
    past.sort_by(|a, b| b.day.cmp(&a.day).then(a.slot.cmp(&b.slot)));
    let mut kept: HashMap<u8, usize> = HashMap::new();
    past.retain(|p| {
        let n = kept.entry(p.slot).or_default();
        *n += 1;
        *n <= keep
    });
    past
}

fn per_slot(past: &[Past]) -> Vec<(u8, Vec<TrackId>)> {
    let mut out: Vec<(u8, Vec<TrackId>)> = Vec::new();
    for p in past {
        match out.iter_mut().find(|(slot, _)| *slot == p.slot) {
            Some((_, tracks)) => tracks.extend(&p.tracks),
            None => out.push((p.slot, p.tracks.clone())),
        }
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefreshOptions {
    /// Build again even if the saved mixes are today's.
    pub force: bool,
    /// Write the result back. Turn off to look at another date without
    /// disturbing the saved state.
    pub save: bool,
}

impl Default for RefreshOptions {
    fn default() -> Self {
        RefreshOptions {
            force: false,
            save: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refreshed {
    pub today: Today,
    /// The saved mixes were still good and were used as they are.
    pub loaded: bool,
    /// Something that did not stop the job but should be shown, such as a
    /// saved file that could not be read.
    pub warning: Option<String>,
}

/// Today's mixes: the saved ones if they are for today and were built from
/// the same library, event log and setting, otherwise new ones (saved in their place).
///
/// A saved file that cannot be read never blocks the job: the mixes are built
/// as if there were none, and the problem is reported in
/// [`Refreshed::warning`].
pub fn refresh(
    index: &LibIndex,
    events: &[Event],
    state: Option<&Path>,
    now: u32,
    utc_offset_s: i32,
    params: &Params,
    options: RefreshOptions,
) -> Result<Refreshed, String> {
    let mut warning = None;
    let prev = match state.filter(|path| path.exists()).map(Today::read) {
        Some(Ok(prev)) => Some(prev),
        Some(Err(e)) => {
            warning = Some(format!("ignoring the saved mixes ({e})"));
            None
        }
        None => None,
    };

    let day = local_day(now, utc_offset_s);
    if let Some(prev) = &prev
        && !options.force
        && prev.day == day
        && prev.inputs == inputs_of(index, events, params)
    {
        return Ok(Refreshed {
            today: prev.clone(),
            loaded: true,
            warning,
        });
    }

    let today = build(index, events, prev.as_ref(), now, utc_offset_s, params);
    if options.save
        && let Some(path) = state
    {
        today.write(path)?;
    }
    Ok(Refreshed {
        today,
        loaded: false,
        warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_day_turns_at_four_in_the_morning_local_time() {
        let midnight_utc = 20_000 * DAY;
        assert_eq!(
            local_day(midnight_utc, 0),
            19_999,
            "00:00 is still yesterday"
        );
        assert_eq!(local_day(midnight_utc + 4 * 3600 - 1, 0), 19_999);
        assert_eq!(local_day(midnight_utc + 4 * 3600, 0), 20_000);
        // Two hours east, 02:00 UTC is 04:00 local.
        assert_eq!(local_day(midnight_utc + 2 * 3600, 2 * 3600), 20_000);
        // Five hours west, 09:00 UTC is 04:00 local.
        assert_eq!(local_day(midnight_utc + 9 * 3600 - 1, -5 * 3600), 19_999);
        assert_eq!(local_day(0, -5 * 3600), 0, "never negative");

        for offset in [0, 2 * 3600, -5 * 3600, 19_800] {
            let start = day_start(20_000, offset);
            assert_eq!(local_day(start, offset), 20_000);
            assert_eq!(local_day(start - 1, offset), 19_999);
        }
    }

    #[test]
    fn only_a_slots_newest_few_mixes_are_kept() {
        let past = |day, slot| Past {
            day,
            slot,
            tracks: vec![day * 10 + u32::from(slot)],
        };
        let prev = Today {
            day: 10,
            mixes: vec![SavedMix {
                slot: 0,
                title: String::new(),
                subtitle: String::new(),
                picks: vec![SavedPick {
                    track: 100,
                    pool: dacos_rec::Pool::Familiar,
                    why: Why::Familiar,
                }],
            }],
            recent: vec![past(9, 0), past(9, 1), past(8, 0), past(7, 0), past(6, 1)],
            ..Today::default()
        };
        let kept = earlier_mixes(&prev, 11, 3);
        let days: Vec<(u32, u8)> = kept.iter().map(|p| (p.day, p.slot)).collect();
        assert_eq!(days, [(10, 0), (9, 0), (9, 1), (8, 0), (6, 1)]);
        assert_eq!(per_slot(&kept)[0], (0, vec![100, 90, 80]));

        // Building the same day again must not count today's own mix as history.
        let same_day = earlier_mixes(&prev, 10, 3);
        assert!(same_day.iter().all(|p| p.day < 10));
    }
}
