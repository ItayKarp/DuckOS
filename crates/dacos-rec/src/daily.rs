//! The daily job: scores in, clusters and mixes out.

use crate::cluster::{self, ClusterParams, ClusterState, Slot, Unit};
use crate::fresh::{self, FreshParams};
use crate::kinds::{Kind, Kinds, NO_KIND};
use crate::library::{AlbumId, Library, TrackId};
use crate::mix::{self, ClusterInput, Mix, MixParams};
use crate::scores::{Scores, TrackScore};
use crate::similarity::Similarity;

#[derive(Debug, Clone, PartialEq)]
pub struct DailyParams {
    pub cluster: ClusterParams,
    pub mix: MixParams,
    pub fresh: FreshParams,
    /// Below this many positive plays the mixes are "Library Mixes": built from
    /// the whole collection instead of from listening history.
    pub cold_start_plays: u32,
}

impl Default for DailyParams {
    fn default() -> Self {
        DailyParams {
            cluster: ClusterParams::default(),
            mix: MixParams::default(),
            fresh: FreshParams::default(),
            cold_start_plays: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Daily {
    /// To be stored and passed back tomorrow.
    pub state: ClusterState,
    /// One mix per slot, ordered by slot; New Music, if there is any, last.
    pub mixes: Vec<Mix>,
    /// A full clustering ran today (as opposed to the daily re-assignment).
    pub reclustered: bool,
    /// The kind of music of each slot's mix.
    pub kinds: Vec<(u8, Kind)>,
}

impl Daily {
    /// The kind of music a slot's mix is of, or [`NO_KIND`].
    pub fn kind_of(&self, slot: u8) -> Kind {
        let of = self.kinds.iter().find(|(s, _)| *s == slot);
        of.map_or(NO_KIND, |&(_, kind)| kind)
    }
}

/// Builds today's mixes.
///
/// * `kinds` says what kind of music each song is, as far as that is known.
///   A mix is of one kind.
/// * `prev` is yesterday's [`Daily::state`], if any.
/// * `recent` lists, per slot, the tracks of that slot's last few mixes.
/// * `day` is the local day number. It seeds all randomness, so calling this
///   twice on the same day with the same inputs gives the same result.
#[allow(clippy::too_many_arguments)]
pub fn build_daily<S: Similarity>(
    lib: &Library,
    scores: &Scores,
    sim: &S,
    kinds: &Kinds,
    prev: Option<&ClusterState>,
    recent: &[(u8, Vec<TrackId>)],
    day: u32,
    params: &DailyParams,
) -> Daily {
    let mut mass = scores.album_mass(lib, false);
    let cold = scores.positive_plays < params.cold_start_plays || mass.iter().all(|&m| m <= 0.0);
    if cold {
        // No usable history: every visible track weighs the same.
        mass = vec![0.0; lib.albums().len()];
        for ix in 0..lib.len() {
            if !scores.is_hidden(lib, ix) {
                mass[lib.album_of(ix)] += 1.0;
            }
        }
    }
    let units = cluster::top_units(
        &mass,
        |album| lib.albums()[album].artist_ix,
        params.cluster.max_units,
    );
    // Albums of two kinds are never put together, whatever else they share.
    // Two of one kind have that in common already.
    let album_sim = |a: u32, b: u32| {
        let (a, b) = (a as usize, b as usize);
        match (kinds.album(a), kinds.album(b)) {
            (NO_KIND, NO_KIND) => sim.album(a, b),
            (x, y) if x != y => OTHER_KIND,
            _ => ONE_KIND + (1.0 - ONE_KIND) * sim.album(a, b),
        }
    };
    let album_id = |ix: u32| lib.albums()[ix as usize].id;

    let recluster = match prev {
        None => true,
        Some(p) => {
            p.cold != cold
                || p.slots.is_empty()
                || day.saturating_sub(p.clustered_on) >= params.cluster.recluster_days
                || unseen_share(&units, p, &album_id) > params.cluster.unseen_mass_share
        }
    };

    let state = if recluster {
        let mut groups = cluster::agglomerate(&units, album_sim, &params.cluster);
        for group in &mut groups {
            keep_to_one_kind(group, kinds, &mass);
        }
        spare_kinds(lib, scores, kinds, &mass, &mut groups, params);
        let groups: Vec<Vec<AlbumId>> = groups
            .into_iter()
            .map(|group| {
                // Album indices are sorted and ids rise with index, so this stays sorted.
                group.into_iter().map(album_id).collect()
            })
            .collect();
        // Albums that were never played keep their slot by their number.
        let mass_of = |id: AlbumId| {
            let ix = lib.album_ix(id);
            ix.map_or(0.0, |ix| {
                mass[ix] + 1e-6 * lib.albums()[ix].track_count as f32
            })
        };
        let slots = cluster::assign_slots(
            groups,
            mass_of,
            prev.map(|p| p.slots.as_slice()),
            params.cluster.max_clusters,
        );
        // What was looked at and fits nowhere, so that it is not taken for
        // new music tomorrow.
        let mut left_out: Vec<AlbumId> = units
            .iter()
            .map(|u| album_id(u.album_ix))
            .filter(|&id| slot_of(&slots, id).is_none())
            .collect();
        left_out.sort_unstable();
        ClusterState {
            clustered_on: day,
            cold,
            slots,
            left_out,
        }
    } else {
        let p = prev.expect("recluster is true without a previous state");
        let prev_slot: Vec<Option<u8>> = units
            .iter()
            .map(|u| slot_of(&p.slots, album_id(u.album_ix)))
            .collect();
        let new_slot = cluster::reassign(&units, &prev_slot, album_sim, &params.cluster);
        let mut slots: Vec<Slot> = p
            .slots
            .iter()
            .map(|s| Slot {
                slot: s.slot,
                albums: Vec::new(),
            })
            .collect();
        for (unit, slot) in units.iter().zip(new_slot) {
            if let Some(s) = slot.and_then(|slot| slots.iter_mut().find(|s| s.slot == slot)) {
                s.albums.push(album_id(unit.album_ix));
            }
        }
        // Albums of the slot that are not played, and so not among the units.
        for (slot, was) in slots.iter_mut().zip(&p.slots) {
            let played = |id: AlbumId| units.iter().any(|u| album_id(u.album_ix) == id);
            let still = was.albums.iter().copied();
            let still = still.filter(|&id| lib.album_ix(id).is_some() && !played(id));
            slot.albums.extend(still);
        }
        // More may be known of the kinds than when they were grouped.
        for slot in &mut slots {
            let ixs = slot.albums.iter().filter_map(|&id| lib.album_ix(id));
            let mut group: Vec<u32> = ixs.map(|ix| ix as u32).collect();
            keep_to_one_kind(&mut group, kinds, &mass);
            slot.albums = group.into_iter().map(album_id).collect();
        }
        slots.retain(|s| !s.albums.is_empty());
        for s in &mut slots {
            s.albums.sort_unstable();
        }
        ClusterState {
            clustered_on: p.clustered_on,
            cold,
            slots,
            left_out: p.left_out.clone(),
        }
    };

    let album_ixs: Vec<Vec<u32>> = state
        .slots
        .iter()
        .map(|s| {
            s.albums
                .iter()
                .filter_map(|&id| lib.album_ix(id).map(|ix| ix as u32))
                .collect()
        })
        .collect();
    let inputs: Vec<ClusterInput<'_>> = state
        .slots
        .iter()
        .zip(&album_ixs)
        .map(|(s, albums)| ClusterInput {
            slot: s.slot,
            albums,
            kind: kind_of(albums, kinds, &mass),
        })
        .collect();
    // Before there is anything known, nothing can be kept to what is.
    let no_most = MixParams {
        unheard_most: 1.0,
        heard_most: 1.0,
        ..params.mix.clone()
    };
    let mix_params = if cold { &no_most } else { &params.mix };
    let mut mixes = mix::build_mixes(lib, scores, sim, kinds, &inputs, recent, day, mix_params);
    mixes.extend(fresh::build(
        lib,
        scores,
        &mixes,
        recent,
        day,
        &params.fresh,
        &params.mix,
    ));

    Daily {
        state,
        mixes,
        reclustered: recluster,
        kinds: inputs.iter().map(|c| (c.slot, c.kind)).collect(),
    }
}

/// How alike two albums of different kinds are: less than nothing, so that
/// they are not put together where "nothing in common" would be good enough.
const OTHER_KIND: f32 = -1.0;
/// The least two albums of one kind are alike.
const ONE_KIND: f32 = 0.3;

/// How many plays the listener's usual is worth against those of one kind.
const USUAL: f32 = 5.0;
/// A kind whose songs are finished less often than this share of the usual is
/// not liked.
const NOT_LIKED: f32 = 0.75;
/// A kind heard less than this share of what would be chance is not wanted …
const NOT_WANTED: f32 = 0.5;
/// … once chance would be well over this many plays.
const CHANCE: f32 = 20.0;

/// The kind of a group of albums: that of most of its listening. With no
/// listening, of most of its albums.
pub(crate) fn kind_of(albums: &[u32], kinds: &Kinds, mass: &[f32]) -> Kind {
    let mut of: Vec<(Kind, f32)> = Vec::new();
    for &album in albums {
        let (kind, m) = (
            kinds.album(album as usize),
            mass[album as usize].max(0.0) + 1e-6,
        );
        match of.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, sum)) => *sum += m,
            None => of.push((kind, m)),
        }
    }
    let first = of.into_iter().reduce(|a, b| if b.1 > a.1 { b } else { a });
    first.map_or(NO_KIND, |(kind, _)| kind)
}

/// Where too little is known to belong together, everything is grouped as
/// well as it can be. Not across kinds.
fn keep_to_one_kind(group: &mut Vec<u32>, kinds: &Kinds, mass: &[f32]) {
    let kind = kind_of(group, kinds, mass);
    group.retain(|&album| kinds.album(album as usize) == kind);
}

/// Whether these songs can fill a mix of their own: enough of them, by enough
/// artists.
pub fn enough_for_a_mix(lib: &Library, songs: &[usize], params: &DailyParams) -> bool {
    let (artists, songs) = by_artist(lib, songs, params);
    artists >= params.cluster.spare_artists && songs >= params.cluster.spare_songs
}

/// By how many artists the songs are, and how many of them there are when no
/// artist has more than they may have in a mix.
fn by_artist(lib: &Library, songs: &[usize], params: &DailyParams) -> (usize, usize) {
    let mut artists: Vec<(usize, usize)> = Vec::new();
    for &ix in songs {
        let artist = lib.credited_artist_of(ix);
        match artists.iter_mut().find(|(a, _)| *a == artist) {
            Some((_, n)) => *n += 1,
            None => artists.push((artist, 1)),
        }
    }
    let most = params.mix.artist_cap();
    let songs = artists.iter().map(|&(_, n)| n.min(most)).sum();
    (artists.len(), songs)
}

/// Gives the free slots to kinds that are in no group yet and have enough
/// songs for a mix. Those that would fill one best come first, and those
/// that are played: a tenth of the listening is worth half a mix.
///
/// A kind that was tried and not liked gets none, nor one that has been there
/// for a long time and was never chosen: that it is in no group is no
/// oversight. (The trial with invented listeners: with those two in, half of
/// the songs were ones they did not like.)
fn spare_kinds(
    lib: &Library,
    scores: &Scores,
    kinds: &Kinds,
    mass: &[f32],
    groups: &mut Vec<Vec<u32>>,
    params: &DailyParams,
) {
    let taken: Vec<Kind> = groups.iter().map(|g| kind_of(g, kinds, mass)).collect();
    let all: f32 = mass.iter().sum();
    let finished = |songs: &[usize], usual: f32| {
        let of = |part: fn(&TrackScore) -> f32| -> f32 {
            songs.iter().map(|&ix| part(&scores.tracks[ix])).sum()
        };
        let (pos, neg) = (of(|t| t.pos), of(|t| t.neg));
        (pos + USUAL * usual) / (pos + neg + USUAL)
    };
    let usual = finished(&(0..lib.len()).collect::<Vec<_>>(), 0.5);
    let heard = |songs: &[usize]| -> f32 {
        let times = songs.iter().map(|&ix| scores.tracks[ix].exposures);
        times.map(f32::from).sum()
    };
    let heard_of_each = heard(&(0..lib.len()).collect::<Vec<_>>()) / lib.len().max(1) as f32;
    let mut spare: Vec<(f32, Vec<u32>)> = Vec::new();
    for kind in (1..=crate::kinds::MOST_KINDS).filter(|kind| !taken.contains(kind)) {
        let is_it = |&ix: &usize| kinds.song(ix).main == kind && !scores.is_hidden(lib, ix);
        let songs: Vec<usize> = (0..lib.len()).filter(is_it).collect();
        let albums = (0..lib.albums().len()).filter(|&ix| kinds.album(ix) == kind);
        let albums: Vec<u32> = albums.map(|ix| ix as u32).collect();
        let liked = finished(&songs, usual) >= NOT_LIKED * usual;
        let chance = heard_of_each * songs.len() as f32;
        let wanted = heard(&songs) + CHANCE >= NOT_WANTED * (chance + CHANCE);
        if liked && wanted && !albums.is_empty() && enough_for_a_mix(lib, &songs, params) {
            let played: f32 = albums.iter().map(|&ix| mass[ix as usize]).sum();
            let full = by_artist(lib, &songs, params).1.min(params.mix.size);
            let full = full as f32 / params.mix.size as f32;
            spare.push((full + 5.0 * played / all.max(f32::MIN_POSITIVE), albums));
        }
    }
    spare.sort_by(|a, b| b.0.total_cmp(&a.0));
    let free = params.cluster.max_clusters.saturating_sub(groups.len());
    groups.extend(spare.into_iter().take(free).map(|(_, albums)| albums));
}

fn slot_of(slots: &[Slot], album: AlbumId) -> Option<u8> {
    slots
        .iter()
        .find(|s| s.albums.binary_search(&album).is_ok())
        .map(|s| s.slot)
}

/// Share of today's activation that sits in albums the last clustering did
/// not see: in no slot, and not among those it left out.
fn unseen_share(units: &[Unit], prev: &ClusterState, album_id: &impl Fn(u32) -> AlbumId) -> f32 {
    let total: f32 = units.iter().map(|u| u.mass).sum();
    if total <= 0.0 {
        return 0.0;
    }
    let unseen: f32 = units
        .iter()
        .filter(|u| {
            let id = album_id(u.album_ix);
            slot_of(&prev.slots, id).is_none() && prev.left_out.binary_search(&id).is_err()
        })
        .map(|u| u.mass)
        .sum();
    unseen / total
}
