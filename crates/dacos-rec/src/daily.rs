//! The daily job: scores in, clusters and mixes out.

use crate::cluster::{self, ClusterParams, ClusterState, Slot, Unit};
use crate::fresh::{self, FreshParams};
use crate::library::{AlbumId, Library, TrackId};
use crate::mix::{self, ClusterInput, Mix, MixParams};
use crate::scores::Scores;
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
}

/// Builds today's mixes.
///
/// * `prev` is yesterday's [`Daily::state`], if any.
/// * `recent` lists, per slot, the tracks of that slot's last few mixes.
/// * `day` is the local day number. It seeds all randomness, so calling this
///   twice on the same day with the same inputs gives the same result.
pub fn build_daily<S: Similarity>(
    lib: &Library,
    scores: &Scores,
    sim: &S,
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
    let album_sim = |a: u32, b: u32| sim.album(a as usize, b as usize);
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
        let groups: Vec<Vec<AlbumId>> = cluster::agglomerate(&units, album_sim, &params.cluster)
            .into_iter()
            .map(|group| {
                // Album indices are sorted and ids rise with index, so this stays sorted.
                group.into_iter().map(album_id).collect()
            })
            .collect();
        let mass_of = |id: AlbumId| lib.album_ix(id).map_or(0.0, |ix| mass[ix]);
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
        })
        .collect();
    // Before there is anything known, nothing can be kept to what is.
    let no_most = MixParams {
        unheard_most: 1.0,
        heard_most: 1.0,
        ..params.mix.clone()
    };
    let mix_params = if cold { &no_most } else { &params.mix };
    let mut mixes = mix::build_mixes(lib, scores, sim, &inputs, recent, day, mix_params);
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
    }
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
