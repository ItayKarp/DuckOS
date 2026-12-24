//! Building the day's mixes.
//!
//! Each cluster becomes one mix drawn from three pools with quotas:
//! **Familiar** (what you play now), **Rediscover** (what you used to finish
//! and have not heard for a while) and **Unheard** (what you own and have
//! barely played). Picks are sampled with date-seeded noise, kept diverse, and
//! capped per artist and album; every pick records why it was chosen.
//! See docs/recommendation-engine.md §4.2–4.5.
//!
//! v0 orders a mix by anchors and artist spacing only. Tempo, energy and key
//! sequencing arrive with the audio features in v1.

use crate::kinds::{Kind, Kinds, NO_KIND};
use crate::library::{ArtistId, Library, TrackId};
use crate::rng::{self, Rng};
use crate::scores::{Scores, TrackScore};
use crate::similarity::Similarity;

const SALT_SEEDS: u64 = 0x5eed;
const SALT_THOMPSON: u64 = 0x7405;
const SALT_GUMBEL: u64 = 0x6b1e;
const SALT_ORDER: u64 = 0x04de;

#[derive(Debug, Clone, PartialEq)]
pub struct MixParams {
    /// Tracks per mix.
    pub size: usize,
    /// Share of the mix from each pool. Familiar gets whatever is left.
    pub rediscover_share: f32,
    pub unheard_share: f32,
    /// The Unheard share never drops below this, whatever the setting.
    pub unheard_floor: f32,
    /// Sharpness of the taste kernel. Lower for coarse tag similarity, about 8 for audio vectors.
    pub kappa: f32,
    /// A candidate must be at least this similar to its closest seed. Keeps
    /// unrelated music out: a thin taste gives a shorter mix rather than
    /// padding. Measured against the closest seed, not the average, because a
    /// cluster can hold several styles and a track only has to fit one.
    pub min_similarity: f32,
    /// … and to so large a share of the seeds, by their weight, that it fits
    /// the mix and not one odd song of it …
    pub min_fit: f32,
    /// … or to this share, if it is of the mix's kind before all others, or
    /// nothing is known of the kinds.
    pub min_fit_of_kind: f32,
    /// Top tracks of a cluster that define its taste.
    pub seeds: usize,
    /// Candidates kept per cluster after ranking by taste: this many heard
    /// tracks and this many unheard ones.
    pub shortlist: usize,
    /// Scale of the date-seeded Gumbel noise that gives daily variety.
    pub noise: f32,
    /// Penalty per unit of similarity to the closest track already picked.
    pub diversity: f32,
    pub max_per_album: usize,
    /// Per-artist cap: the larger of `artist_cap_min` and this share of the mix.
    pub artist_cap_share: f32,
    pub artist_cap_min: usize,
    /// No artist has more than one in this many tracks of the mix as it
    /// comes out, rounded up. The cap above is a share of the planned size,
    /// and says little about a mix that comes out at a third of it.
    pub artist_one_in: usize,
    /// A mix shorter than this is not offered.
    pub min_size: usize,
    /// Drop tracks with valuation below this …
    pub gate_q: f32,
    /// … once they have been played or flicked past this many times.
    pub gate_exposures: u16,
    /// Not eligible this soon after the last play.
    pub rest_days: f32,
    /// Half score until this long after the last play.
    pub tired_days: f32,
    pub rediscover_min_exposures: u16,
    pub rediscover_min_q: f32,
    pub rediscover_min_days: f32,
    /// Days without a play at which a rediscovery is fully "stale".
    pub staleness_days: f32,
    /// Flattens activation inside the Familiar pool: score uses `act^(1/temperature)`.
    pub familiar_temperature: f32,
    /// Largest share of a mix that may repeat this slot's recent mixes.
    pub max_recent_overlap: f32,
    /// The same artist appears at most once in any run of this many tracks.
    pub artist_gap: usize,
    /// How many top-activation tracks open the mix.
    pub anchors: usize,
    /// At most this share of the mix as it comes out is unheard, or heard.
    /// The quotas are shares of the planned size, which a small library never
    /// fills: what it has is all taken, whatever the quotas say. 1.0 leaves it
    /// at that.
    pub unheard_most: f32,
    pub heard_most: f32,
    /// A mix is not made shorter than this to keep to those two.
    pub shares_min_size: usize,
}

impl Default for MixParams {
    fn default() -> Self {
        MixParams {
            size: 50,
            rediscover_share: 0.20,
            unheard_share: 0.25,
            unheard_floor: 0.15,
            kappa: 4.0,
            min_similarity: 0.2,
            min_fit: 0.4,
            min_fit_of_kind: 0.1,
            seeds: 60,
            shortlist: 1500,
            noise: 0.1,
            diversity: 0.3,
            max_per_album: 2,
            artist_cap_share: 0.15,
            artist_cap_min: 3,
            artist_one_in: 3,
            min_size: 5,
            gate_q: 0.35,
            gate_exposures: 4,
            rest_days: 1.0,
            tired_days: 3.0,
            rediscover_min_exposures: 3,
            rediscover_min_q: 0.6,
            rediscover_min_days: 60.0,
            staleness_days: 180.0,
            familiar_temperature: 2.0,
            max_recent_overlap: 0.4,
            artist_gap: 4,
            anchors: 3,
            unheard_most: 1.0,
            heard_most: 1.0,
            shares_min_size: 10,
        }
    }
}

impl MixParams {
    /// Sets the pool shares from the Adventurousness setting, 0.0 (mostly
    /// familiar) to 1.0 (as much new as there is). 0.5 gives the defaults.
    ///
    /// Away from the middle it also limits what a mix that falls short may be
    /// made of: at 0.0 no more than a quarter unheard, at 1.0 no more than
    /// 65% heard, as the quotas there would have it.
    pub fn with_adventurousness(mut self, a: f32) -> Self {
        let a = a.clamp(0.0, 1.0);
        self.unheard_share = 0.15 + 0.20 * a;
        self.rediscover_share = 0.10 + 0.20 * a;
        self.unheard_most = 1.0 - 0.75 * (1.0 - 2.0 * a).max(0.0);
        self.heard_most = 1.0 - 0.35 * (2.0 * a - 1.0).max(0.0);
        self
    }

    /// Tracks to take from (Familiar, Rediscover, Unheard).
    pub fn quotas(&self) -> (usize, usize, usize) {
        let n = self.size as f32;
        let floor = (n * self.unheard_floor).ceil() as usize;
        let unheard = ((n * self.unheard_share).round() as usize)
            .max(floor)
            .min(self.size);
        let rediscover = ((n * self.rediscover_share).round() as usize).min(self.size - unheard);
        (self.size - unheard - rediscover, rediscover, unheard)
    }

    pub(crate) fn artist_cap(&self) -> usize {
        self.artist_cap_min
            .max((self.size as f32 * self.artist_cap_share) as usize)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pool {
    Familiar,
    Rediscover,
    Unheard,
    /// Heard before but in none of the three pools; used only when they run short.
    Filler,
}

/// Why a track is in a mix. Stored with the pick so the UI can explain it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// "On repeat lately"
    Familiar,
    /// "You haven't played this since …"
    Rediscover { last_played: u32 },
    /// "Unplayed, from an artist you play a lot"
    UnheardArtist { artist: ArtistId },
    /// "Close to *track*", the seed that contributed most to its taste score.
    /// The seed is always a track that has been played.
    UnheardSimilar { seed: TrackId },
    /// "New to you": unplayed, in a cluster where nothing has been played, so
    /// there is no played track to compare it with (a cold start).
    Unheard,
    /// "Fits this mix"
    Fits,
    /// "New · added 21 Dec", in the mix of new music.
    Added { added: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pick {
    pub track: TrackId,
    pub pool: Pool,
    pub reason: Reason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mix {
    pub slot: u8,
    /// In play order.
    pub picks: Vec<Pick>,
}

/// One cluster to build a mix for.
#[derive(Debug, Clone, Copy)]
pub struct ClusterInput<'a> {
    pub slot: u8,
    /// Album indices in the cluster.
    pub albums: &'a [u32],
    /// The kind of music the mix is of, if that is known.
    pub kind: Kind,
}

struct Cand {
    ix: u32,
    pool: Pool,
    /// Pool-normalised score plus noise.
    value: f32,
    /// Similarity to the closest track picked so far.
    nearest: f32,
    best_seed: u32,
    picked: bool,
}

/// Where a track belongs today.
#[derive(Debug, Clone, Copy)]
struct Assigned {
    cluster: u8,
    /// Kernel density of the cluster's seeds at this track.
    taste: f32,
    /// The seed that contributed most to `taste`.
    best_seed: u32,
    /// Similarity to the closest seed.
    nearest: f32,
    /// Share of the seeds it is like, by weight, is large enough.
    fits: bool,
}

const NO_CLUSTER: u8 = u8::MAX;

/// A track with fewer exposures than this, none of them a play that was
/// heard, is "unheard". One skip does not tell what a song is like; one play
/// that was heard does, and calling that song new would not be true.
const UNHEARD_BELOW: u16 = 2;

fn is_unheard(t: &TrackScore) -> bool {
    t.exposures < UNHEARD_BELOW && t.act <= 0.0
}

/// Builds one mix per cluster. No track appears in two mixes.
///
/// `recent` lists, per slot, the tracks of that slot's last few mixes. `day`
/// seeds all randomness: the same inputs on the same day give the same mixes.
#[allow(clippy::too_many_arguments)]
pub fn build_mixes<S: Similarity>(
    lib: &Library,
    scores: &Scores,
    sim: &S,
    kinds: &Kinds,
    clusters: &[ClusterInput<'_>],
    recent: &[(u8, Vec<TrackId>)],
    day: u32,
    params: &MixParams,
) -> Vec<Mix> {
    if clusters.is_empty() || lib.is_empty() {
        return Vec::new();
    }
    let n = lib.len();

    let mut album_cluster = vec![NO_CLUSTER; lib.albums().len()];
    for (c, cluster) in clusters.iter().enumerate() {
        for &album in cluster.albums {
            album_cluster[album as usize] = c as u8;
        }
    }
    let hidden: Vec<bool> = (0..n).map(|ix| scores.is_hidden(lib, ix)).collect();

    // A song may be in a mix of its kind. Of one whose kind is not known the
    // same goes for the mixes of which it is not known either.
    let may_be_in = |ix: usize, kind: Kind| match kind {
        NO_KIND => kinds.song(ix).main == NO_KIND,
        kind => kinds.song(ix).is(kind),
    };

    // 1. Seeds: the tracks that define each cluster's taste, with weights summing to 1.
    let mut members: Vec<Vec<u32>> = vec![Vec::new(); clusters.len()];
    for ix in 0..n {
        let c = album_cluster[lib.album_of(ix)];
        // A song of another kind does not speak for the mix, though its album
        // is in it.
        if c != NO_CLUSTER && !hidden[ix] && may_be_in(ix, clusters[c as usize].kind) {
            members[c as usize].push(ix as u32);
        }
    }
    let seeds: Vec<Vec<(u32, f32)>> = members
        .iter_mut()
        .zip(clusters)
        .map(|(tracks, cluster)| pick_seeds(tracks, scores, day, cluster.slot, params))
        .collect();

    // 2. Taste of every track for every cluster; each track goes to one cluster.
    let lut: Vec<f32> = (0..256)
        .map(|i| (params.kappa * (i as f32 / 255.0 - 1.0)).exp())
        .collect();
    let mut assigned = vec![
        Assigned {
            cluster: NO_CLUSTER,
            taste: 0.0,
            best_seed: 0,
            nearest: 0.0,
            fits: false,
        };
        n
    ];
    let mut options: Vec<Assigned> = Vec::with_capacity(clusters.len());
    for ix in 0..n {
        if hidden[ix] {
            continue;
        }
        // A track on a clustered album stays with its album. A song that may
        // be in mixes of several kinds goes where it fits best of them, and
        // its album only says which of two mixes of one kind it is for.
        let mut home = album_cluster[lib.album_of(ix)];
        if home != NO_CLUSTER && !may_be_in(ix, clusters[home as usize].kind) {
            home = NO_CLUSTER;
        }
        options.clear();
        for (c, cluster_seeds) in seeds.iter().enumerate() {
            let kind = clusters[c].kind;
            let elsewhere = home != NO_CLUSTER
                && home as usize != c
                && (kind == NO_KIND || clusters[home as usize].kind == kind);
            if elsewhere || !may_be_in(ix, kind) {
                continue;
            }
            let mut taste = 0.0f32;
            // The song it is most like by what it is, itself aside: the one to name.
            let mut top = (0u32, -1.0f32);
            let mut nearest = 0.0f32;
            // Weight of the other seeds, and of those among them it is like.
            let (mut others, mut like) = (0.0f32, 0.0f32);
            for &(seed, weight) in cluster_seeds {
                let s = sim.track(ix, seed as usize).clamp(0.0, 1.0);
                let term = weight * lut[(s * 255.0 + 0.5) as usize];
                taste += term;
                nearest = nearest.max(s);
                if seed as usize == ix {
                    continue;
                }
                let alike = sim.alike(ix, seed as usize);
                others += weight;
                if alike >= params.min_similarity {
                    like += weight;
                }
                if alike > top.1 {
                    top = (seed, alike);
                }
            }
            let least = if kinds.song(ix).main == kind {
                params.min_fit_of_kind
            } else {
                params.min_fit
            };
            let said = kinds.song(ix).said;
            if taste > 0.0 {
                options.push(Assigned {
                    cluster: c as u8,
                    taste,
                    best_seed: top.0,
                    nearest: if said { 1.0 } else { nearest },
                    fits: said || like >= least * others,
                });
            }
        }
        if let Some(choice) = choose_cluster(&options, lib.tracks()[ix].id) {
            assigned[ix] = choice;
        }
    }

    // 3–8. One mix per cluster.
    let mut mixes: Vec<Mix> = clusters
        .iter()
        .enumerate()
        .filter_map(|(c, cluster)| {
            let mut recent_tracks: Vec<TrackId> = recent
                .iter()
                .filter(|(slot, _)| *slot == cluster.slot)
                .flat_map(|(_, tracks)| tracks.iter().copied())
                .collect();
            recent_tracks.sort_unstable();
            let picks = build_one(
                lib,
                scores,
                sim,
                &assigned,
                c as u8,
                cluster.slot,
                &recent_tracks,
                day,
                params,
            );
            (!picks.is_empty()).then_some(Mix {
                slot: cluster.slot,
                picks,
            })
        })
        .collect();
    if mixes.is_empty() && (params.artist_one_in > 1 || params.min_size > 1) {
        // Somebody who plays one artist, or owns a handful of songs: a mix
        // that is little varied is better than none.
        let params = MixParams {
            artist_one_in: 1,
            min_size: 1,
            ..params.clone()
        };
        return build_mixes(lib, scores, sim, kinds, clusters, recent, day, &params);
    }
    mixes.sort_by_key(|m| m.slot);
    mixes
}

/// Tastes within this share of the best count as a tie.
const TIE: f32 = 1e-3;

/// The cluster a track fits best. Tracks that fit several clusters equally
/// well are shared out between them by track id.
///
/// With tag-only similarity ties are common: in a library where everything is
/// tagged "Rock", an unplayed rock album is exactly as close to every rock
/// cluster. Giving all such tracks to one cluster would leave the other mixes
/// with nothing unheard to draw on.
fn choose_cluster(options: &[Assigned], track: TrackId) -> Option<Assigned> {
    let best = options.iter().map(|a| a.taste).fold(0.0f32, f32::max);
    let tied = || {
        options
            .iter()
            .filter(move |a| a.taste >= best * (1.0 - TIE))
    };
    let count = tied().count();
    if count == 0 {
        return None;
    }
    tied()
        .nth((rng::mix64(u64::from(track)) % count as u64) as usize)
        .copied()
}

/// The top tracks of a cluster by activation, or a date-seeded sample when
/// nothing in it has been played (cold start).
fn pick_seeds(
    tracks: &mut [u32],
    scores: &Scores,
    day: u32,
    slot: u8,
    params: &MixParams,
) -> Vec<(u32, f32)> {
    let act = |ix: u32| scores.tracks[ix as usize].act;
    tracks.sort_by(|&a, &b| act(b).total_cmp(&act(a)).then(a.cmp(&b)));
    let played = tracks.iter().take_while(|&&ix| act(ix) > 0.0).count();
    if played == 0 {
        Rng::new(rng::seed(day, slot, 0, SALT_SEEDS)).shuffle(tracks);
        let k = tracks.len().min(params.seeds);
        return tracks[..k].iter().map(|&ix| (ix, 1.0 / k as f32)).collect();
    }
    let k = played.min(params.seeds);
    let total: f32 = tracks[..k].iter().map(|&ix| act(ix)).sum();
    tracks[..k]
        .iter()
        .map(|&ix| (ix, act(ix) / total))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_one<S: Similarity>(
    lib: &Library,
    scores: &Scores,
    sim: &S,
    assigned: &[Assigned],
    cluster: u8,
    slot: u8,
    recent: &[TrackId],
    day: u32,
    params: &MixParams,
) -> Vec<Pick> {
    // 3. Candidates: this cluster's tracks that are allowed today, best taste first.
    let shortlist: Vec<(u32, f32, u32)> = assigned
        .iter()
        .enumerate()
        .filter(|&(ix, a)| {
            if a.cluster != cluster || a.nearest < params.min_similarity || !a.fits {
                return false;
            }
            let t = &scores.tracks[ix];
            let tries = t.exposures.saturating_add(t.skims);
            let gated = tries >= params.gate_exposures && scores.q(lib, ix) < params.gate_q;
            let resting = scores
                .days_since_play(ix)
                .is_some_and(|d| d < params.rest_days);
            let excluded = scores.not_for_mix.contains(&(ix as u32, slot));
            !gated && !resting && !excluded
        })
        .map(|(ix, a)| (ix as u32, a.taste, a.best_seed))
        .collect();
    // Shortlist heard and barely-heard tracks separately. One shared list
    // would fill up with the tracks nearest the seeds, which are the ones
    // already played, and leave the Unheard pool empty in a large library.
    let by_taste =
        |a: &(u32, f32, u32), b: &(u32, f32, u32)| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0));
    let (mut shortlist, mut unheard): (Vec<_>, Vec<_>) = shortlist
        .into_iter()
        .partition(|&(ix, _, _)| !is_unheard(&scores.tracks[ix as usize]));
    shortlist.sort_by(by_taste);
    shortlist.truncate(params.shortlist);
    unheard.sort_by(by_taste);
    unheard.truncate(params.shortlist);
    shortlist.append(&mut unheard);
    if shortlist.is_empty() {
        return Vec::new();
    }

    // 4. Pools and scores.
    let mut heard: Vec<f32> = shortlist
        .iter()
        .map(|&(ix, _, _)| &scores.tracks[ix as usize])
        .filter(|t| t.act > 0.0)
        .map(|t| t.act)
        .collect();
    heard.sort_by(f32::total_cmp);
    let median_act = heard.get(heard.len() / 2).copied().unwrap_or(f32::INFINITY);

    let mut raw: Vec<(Pool, f32)> = Vec::with_capacity(shortlist.len());
    for &(ix, taste, _) in &shortlist {
        let ix = ix as usize;
        let t = &scores.tracks[ix];
        let q = scores.q(lib, ix);
        let since = scores.days_since_play(ix);
        let sampled_q = || {
            let (a, b) = scores.alpha_beta(lib, ix);
            let id = lib.tracks()[ix].id;
            Rng::new(rng::seed(day, slot, id, SALT_THOMPSON)).beta(f64::from(a), f64::from(b))
                as f32
        };
        let (pool, mut score) = if is_unheard(t) {
            (Pool::Unheard, taste * sampled_q())
        } else if t.exposures >= params.rediscover_min_exposures
            && q >= params.rediscover_min_q
            && since.is_some_and(|d| d >= params.rediscover_min_days)
        {
            let staleness = (since.unwrap_or(0.0) / params.staleness_days).min(1.0);
            (Pool::Rediscover, taste * sampled_q() * staleness)
        } else if t.act > 0.0 && t.act >= median_act {
            (
                Pool::Familiar,
                taste * t.act.powf(1.0 / params.familiar_temperature) * q,
            )
        } else {
            (Pool::Filler, taste * q)
        };
        if since.is_some_and(|d| d < params.tired_days) {
            score *= 0.5;
        }
        raw.push((pool, score));
    }
    let pool_max = |pool: Pool| {
        raw.iter()
            .filter(|(p, _)| *p == pool)
            .map(|&(_, s)| s)
            .fold(0.0f32, f32::max)
    };
    let maxima = [
        pool_max(Pool::Familiar),
        pool_max(Pool::Rediscover),
        pool_max(Pool::Unheard),
        pool_max(Pool::Filler),
    ];
    let mut cands: Vec<Cand> = shortlist
        .iter()
        .zip(&raw)
        .map(|(&(ix, _, best_seed), &(pool, score))| {
            let max = maxima[pool as usize];
            let id = lib.tracks()[ix as usize].id;
            let noise = Rng::new(rng::seed(day, slot, id, SALT_GUMBEL)).gumbel() as f32;
            Cand {
                ix,
                pool,
                value: (if max > 0.0 { score / max } else { 0.0 }) + params.noise * noise,
                nearest: 0.0,
                best_seed,
                picked: false,
            }
        })
        .collect();

    // 5–6. Select pool by pool, then fill any shortfall.
    let (familiar, rediscover, unheard) = params.quotas();
    let mut sel = Selection {
        lib,
        params,
        recent,
        recent_cap: (params.size as f32 * params.max_recent_overlap) as usize,
        recent_used: 0,
        artist_cap: params.artist_cap(),
        album_cap: params.max_per_album,
        artists: Vec::new(),
        albums: Vec::new(),
        order: Vec::new(),
    };
    sel.take(&mut cands, sim, Pool::Familiar, familiar);
    sel.take(&mut cands, sim, Pool::Rediscover, rediscover);
    sel.take(&mut cands, sim, Pool::Unheard, unheard);

    // A pool that could not fill its quota leaves a shortfall. It is made up
    // from music the listener already knows before any more unheard music is
    // added: first under the normal caps, then with twice as many tracks
    // allowed per album. Only what is still missing after that comes from the
    // Unheard pool beyond its quota. (Found by replay: a listener whose
    // favourites sat on a few albums got mixes that were almost half unheard,
    // because two tracks per album could not fill the Familiar quota.)
    //
    // As a last resort for a thin taste, the artist cap is doubled too. The
    // mix may still come out short. It is never padded with music that does
    // not fit the taste.
    const HEARD: [Pool; 3] = [Pool::Familiar, Pool::Filler, Pool::Rediscover];
    const UNHEARD: [Pool; 1] = [Pool::Unheard];
    let (artist_cap, album_cap) = (sel.artist_cap, sel.album_cap);
    let most = |share: f32| (params.size as f32 * share).round() as usize;
    let most = [most(params.heard_most), most(params.unheard_most)];
    for (pools, caps) in [
        (&HEARD[..], (artist_cap, album_cap)),
        (&HEARD[..], (artist_cap, album_cap * 2)),
        (&UNHEARD[..], (artist_cap, album_cap)),
        (&HEARD[..], (artist_cap * 2, album_cap * 2)),
        (&UNHEARD[..], (artist_cap * 2, album_cap * 2)),
    ] {
        (sel.artist_cap, sel.album_cap) = caps;
        for &pool in pools {
            let new = pool == Pool::Unheard;
            let there = sel.order.iter();
            let there = there.filter(|&&c| (cands[c].pool == Pool::Unheard) == new);
            let missing = params
                .size
                .saturating_sub(sel.order.len())
                .min(most[usize::from(new)].saturating_sub(there.count()));
            sel.take(&mut cands, sim, pool, missing);
        }
    }

    // Each may undo what the other has seen to.
    loop {
        let before = sel.order.len();
        sel.trim_artists(&cands);
        sel.trim_pools(&cands);
        if sel.order.len() == before {
            break;
        }
    }
    if sel.order.len() < params.min_size {
        return Vec::new();
    }

    // 7. Reasons.
    let chosen: Vec<Chosen> = sel
        .order
        .iter()
        .map(|&c| {
            let cand = &cands[c];
            let ix = cand.ix as usize;
            let artist_ix = lib.artist_of(ix);
            let reason = match cand.pool {
                // Heard once is known, but not "on repeat".
                Pool::Familiar if scores.tracks[ix].exposures < 2 => Reason::Fits,
                Pool::Familiar => Reason::Familiar,
                Pool::Rediscover => Reason::Rediscover {
                    last_played: scores.tracks[ix].last_play,
                },
                Pool::Unheard if scores.artist_act[artist_ix] > 0.0 => Reason::UnheardArtist {
                    artist: lib.artists()[artist_ix],
                },
                // Naming a seed only says something if the listener knows
                // it. On a cold start the seeds are a sample of unplayed
                // tracks, the pick itself often among them.
                Pool::Unheard
                    if cand.best_seed as usize != ix
                        && scores.tracks[cand.best_seed as usize].act > 0.0 =>
                {
                    Reason::UnheardSimilar {
                        seed: lib.tracks()[cand.best_seed as usize].id,
                    }
                }
                Pool::Unheard => Reason::Unheard,
                Pool::Filler => Reason::Fits,
            };
            Chosen {
                pick: Pick {
                    track: lib.tracks()[ix].id,
                    pool: cand.pool,
                    reason,
                },
                artist_ix: lib.credited_artist_of(ix) as u32,
                act: scores.tracks[ix].act,
            }
        })
        .collect();

    // 8. Order.
    sequence(chosen, day, slot, params)
}

struct Selection<'a> {
    lib: &'a Library,
    params: &'a MixParams,
    recent: &'a [TrackId],
    recent_cap: usize,
    recent_used: usize,
    artist_cap: usize,
    album_cap: usize,
    /// (artist index, picks so far)
    artists: Vec<(u32, usize)>,
    /// (album index, picks so far)
    albums: Vec<(u32, usize)>,
    /// Candidate indices in the order they were picked.
    order: Vec<usize>,
}

fn count_of(counts: &[(u32, usize)], key: u32) -> usize {
    counts
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(0, |&(_, n)| n)
}

fn bump(counts: &mut Vec<(u32, usize)>, key: u32) {
    match counts.iter_mut().find(|(k, _)| *k == key) {
        Some((_, n)) => *n += 1,
        None => counts.push((key, 1)),
    }
}

impl Selection<'_> {
    fn artist_of(&self, cand: &Cand) -> u32 {
        self.lib.credited_artist_of(cand.ix as usize) as u32
    }

    /// Takes out what one artist has beyond their share of the mix, the last
    /// picked first. The mix gets shorter with each, and the share with it.
    fn trim_artists(&mut self, cands: &[Cand]) {
        loop {
            let most = self.order.len().div_ceil(self.params.artist_one_in);
            let Some(&(artist, _)) = self.artists.iter().find(|&&(_, n)| n > most) else {
                return;
            };
            let of_artist = |&c: &usize| self.artist_of(&cands[c]) == artist;
            if let Some(last) = self.order.iter().rposition(of_artist) {
                self.remove(last, cands);
            }
        }
    }

    /// Takes out what is unheard, or heard, beyond the most the mix may have
    /// of it, the last picked first.
    fn trim_pools(&mut self, cands: &[Cand]) {
        let params = self.params;
        for (is_unheard, most) in [(true, params.unheard_most), (false, params.heard_most)] {
            let of_kind = |&c: &usize| (cands[c].pool == Pool::Unheard) == is_unheard;
            while self.order.len() > params.shares_min_size
                && self.order.iter().filter(|c| of_kind(c)).count()
                    > (self.order.len() as f32 * most).round() as usize
                && let Some(last) = self.order.iter().rposition(of_kind)
            {
                self.remove(last, cands);
            }
        }
    }

    fn remove(&mut self, place: usize, cands: &[Cand]) {
        let gone = self.order.remove(place);
        let artist = self.artist_of(&cands[gone]);
        for (_, n) in self.artists.iter_mut().filter(|(a, _)| *a == artist) {
            *n -= 1;
        }
    }

    fn allowed(&self, cand: &Cand) -> bool {
        let ix = cand.ix as usize;
        let is_recent = self.recent.binary_search(&self.lib.tracks()[ix].id).is_ok();
        count_of(&self.artists, self.artist_of(cand)) < self.artist_cap
            && count_of(&self.albums, self.lib.album_of(ix) as u32) < self.album_cap
            && !(is_recent && self.recent_used >= self.recent_cap)
    }

    /// Picks up to `count` tracks from `pool`: each time the best remaining
    /// candidate, penalised by how close it is to something already in the mix.
    fn take<S: Similarity>(&mut self, cands: &mut [Cand], sim: &S, pool: Pool, count: usize) {
        for _ in 0..count {
            let mut best: Option<(usize, f32)> = None;
            for (c, cand) in cands.iter().enumerate() {
                if cand.picked || cand.pool != pool || !self.allowed(cand) {
                    continue;
                }
                let value = cand.value - self.params.diversity * cand.nearest;
                if best.is_none_or(|(_, b)| value > b) {
                    best = Some((c, value));
                }
            }
            let Some((c, _)) = best else { return };
            cands[c].picked = true;
            let ix = cands[c].ix as usize;
            bump(&mut self.artists, self.lib.credited_artist_of(ix) as u32);
            bump(&mut self.albums, self.lib.album_of(ix) as u32);
            if self.recent.binary_search(&self.lib.tracks()[ix].id).is_ok() {
                self.recent_used += 1;
            }
            self.order.push(c);
            for other in cands.iter_mut().filter(|o| !o.picked) {
                other.nearest = other.nearest.max(sim.track(other.ix as usize, ix));
            }
        }
    }
}

struct Chosen {
    pick: Pick,
    artist_ix: u32,
    act: f32,
}

/// Orders a mix: recognisable anchors first, then the rest shuffled by date,
/// with Unheard tracks spread evenly, the same artist kept apart, and never
/// three Unheard tracks in a row.
fn sequence(mut rest: Vec<Chosen>, day: u32, slot: u8, params: &MixParams) -> Vec<Pick> {
    let mut placed: Vec<Chosen> = Vec::with_capacity(rest.len());

    // Anchors: the highest-activation picks, one per artist.
    let mut by_act: Vec<usize> = (0..rest.len()).filter(|&i| rest[i].act > 0.0).collect();
    by_act.sort_by(|&a, &b| rest[b].act.total_cmp(&rest[a].act).then(a.cmp(&b)));
    let mut anchor_ixs: Vec<usize> = Vec::new();
    for i in by_act {
        if anchor_ixs.len() == params.anchors {
            break;
        }
        if anchor_ixs
            .iter()
            .all(|&a| rest[a].artist_ix != rest[i].artist_ix)
        {
            anchor_ixs.push(i);
        }
    }
    let mut slots: Vec<Option<Chosen>> = rest.drain(..).map(Some).collect();
    for &i in &anchor_ixs {
        placed.push(slots[i].take().expect("each anchor is taken once"));
    }
    let mut rest: Vec<Chosen> = slots.into_iter().flatten().collect();
    Rng::new(rng::seed(day, slot, 0, SALT_ORDER)).shuffle(&mut rest);

    // Unheard tracks are spread evenly through the rest of the mix: position
    // `i` of `total` is meant for one whenever the running share crosses a
    // whole number. Artists are then spaced within that pattern.
    let gap = params.artist_gap.saturating_sub(1);
    let total = rest.len();
    let unheard_total = rest.iter().filter(|c| c.pick.pool == Pool::Unheard).count();
    for i in 0..total {
        let wants_unheard = (i + 1) * unheard_total / total > i * unheard_total / total;
        let recent_artists: Vec<u32> = placed.iter().rev().take(gap).map(|c| c.artist_ix).collect();
        let two_unheard = placed.len() >= 2
            && placed[placed.len() - 2..]
                .iter()
                .all(|c| c.pick.pool == Pool::Unheard);
        let artist_ok = |c: &Chosen| !recent_artists.contains(&c.artist_ix);
        let unheard_ok = |c: &Chosen| !(two_unheard && c.pick.pool == Pool::Unheard);
        let as_planned = |c: &Chosen| (c.pick.pool == Pool::Unheard) == wants_unheard;
        let remaining = |c: &Chosen| rest.iter().filter(|o| o.artist_ix == c.artist_ix).count();

        // Take the first rule that some track satisfies, strictest first. Among
        // the tracks that satisfy it, take the one whose artist has the most
        // tracks left: placing crowded artists early is what keeps the spacing
        // possible at the end.
        let rules: [&dyn Fn(&Chosen) -> bool; 5] = [
            &|c| as_planned(c) && artist_ok(c) && unheard_ok(c),
            &|c| artist_ok(c) && unheard_ok(c),
            &|c| as_planned(c) && unheard_ok(c),
            &|c| unheard_ok(c),
            &|_| true,
        ];
        let next = rules
            .iter()
            .find_map(|rule| {
                let mut best: Option<(usize, usize)> = None;
                for (i, c) in rest.iter().enumerate() {
                    if rule(c) {
                        let left = remaining(c);
                        if best.is_none_or(|(_, b)| left > b) {
                            best = Some((i, left));
                        }
                    }
                }
                best.map(|(i, _)| i)
            })
            .expect("the last rule accepts anything");
        placed.push(rest.remove(next));
    }
    placed.into_iter().map(|c| c.pick).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_quotas_are_55_20_25() {
        assert_eq!(MixParams::default().quotas(), (27, 10, 13));
        let (f, r, u) = MixParams::default().quotas();
        assert_eq!(f + r + u, 50);
    }

    #[test]
    fn adventurousness_moves_the_split_but_never_below_the_floor() {
        let cautious = MixParams::default().with_adventurousness(0.0).quotas();
        let bold = MixParams::default().with_adventurousness(1.0).quotas();
        assert!(cautious.0 > bold.0, "more familiar when cautious");
        assert!(cautious.2 >= 8, "15% of 50, rounded up");
        assert!(bold.2 > cautious.2);
        assert_eq!(
            MixParams::default().with_adventurousness(0.5).quotas(),
            MixParams::default().quotas()
        );

        let zero = MixParams {
            unheard_share: 0.0,
            ..MixParams::default()
        };
        assert_eq!(
            zero.quotas().2,
            8,
            "the floor holds even if the setting says zero"
        );
    }

    #[test]
    fn artist_cap_is_the_larger_of_three_and_fifteen_percent() {
        assert_eq!(MixParams::default().artist_cap(), 7);
        let small = MixParams {
            size: 10,
            ..MixParams::default()
        };
        assert_eq!(small.artist_cap(), 3);
    }

    fn chosen(track: u32, artist: u32, pool: Pool, act: f32) -> Chosen {
        Chosen {
            pick: Pick {
                track,
                pool,
                reason: Reason::Fits,
            },
            artist_ix: artist,
            act,
        }
    }

    #[test]
    fn sequencing_spaces_artists_and_unheard_tracks() {
        // 7 tracks by artist 0 (the cap) among 43 others by 20 artists; 13 unheard.
        let mut picks = Vec::new();
        for i in 0..50u32 {
            let artist = if i < 7 { 0 } else { 1 + i % 20 };
            let pool = if i % 4 == 0 {
                Pool::Unheard
            } else {
                Pool::Familiar
            };
            let act = if pool == Pool::Familiar {
                1.0 + i as f32
            } else {
                0.0
            };
            picks.push(chosen(i, artist, pool, act));
        }
        let artist_of: Vec<u32> = picks.iter().map(|c| c.artist_ix).collect();
        let p = MixParams::default();
        let order = sequence(picks, 20_000, 1, &p);
        assert_eq!(order.len(), 50);

        // Anchors: the three highest activations, in order.
        assert_eq!(order[0].track, 49);
        assert_eq!(order[1].track, 47);
        assert_eq!(order[2].track, 46);

        for w in order.windows(p.artist_gap) {
            let mut artists: Vec<u32> = w
                .iter()
                .map(|pick| artist_of[pick.track as usize])
                .collect();
            artists.sort_unstable();
            artists.dedup();
            assert_eq!(
                artists.len(),
                w.len(),
                "same artist within {} tracks",
                p.artist_gap
            );
        }
        for w in order.windows(3) {
            assert!(
                !w.iter().all(|pick| pick.pool == Pool::Unheard),
                "three unheard in a row"
            );
        }
    }

    #[test]
    fn sequencing_is_deterministic_per_day_and_differs_across_days() {
        let make = || {
            (0..30u32)
                .map(|i| chosen(i, i % 10, Pool::Familiar, 0.0))
                .collect::<Vec<_>>()
        };
        let p = MixParams::default();
        let a = sequence(make(), 1, 0, &p);
        let b = sequence(make(), 1, 0, &p);
        let c = sequence(make(), 2, 0, &p);
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
