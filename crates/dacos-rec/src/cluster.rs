//! Taste clusters: which albums belong to which Daily Mix.
//!
//! Albums (not tracks) are clustered, deterministically, by average-linkage
//! agglomerative clustering weighted by activation. A full clustering runs
//! weekly; in between, albums are only re-assigned, and only when another
//! cluster is clearly better. Clusters keep their slot number from one day to
//! the next so "Mix 2" stays the same taste.
//! See docs/recommendation-engine.md §4.1.

use crate::library::AlbumId;

#[derive(Debug, Clone, PartialEq)]
pub struct ClusterParams {
    /// Cluster at most this many albums (the strongest by activation).
    pub max_units: usize,
    pub min_clusters: usize,
    pub max_clusters: usize,
    /// A cluster must hold at least this share of total activation to become a mix.
    pub min_mass_share: f32,
    /// How deep the tree may be cut while looking for clusters that pass the mass rule.
    pub max_cut: usize,
    /// Daily re-assignment moves an album only if another cluster is better by this much.
    pub hysteresis: f32,
    /// Days between full clusterings.
    pub recluster_days: u32,
    /// Re-cluster early when this share of activation sits in albums no slot knows.
    pub unseen_mass_share: f32,
    /// Two groups are merged, and an album joins a group, only if they are
    /// at least this alike on average. Below it there is no evidence that
    /// they belong together, and an album that is not this close to any
    /// group is left out of every cluster instead of being put in the least
    /// bad one. Just above what two albums get for their release years alone.
    pub min_link: f32,
    /// If holding to `min_link` would leave less than this share of the mass
    /// in any cluster, it is dropped for that clustering. Mixes are there to
    /// be played: where next to nothing is known to belong together (no
    /// tags, and listening that shows no pattern), a few loose groups of
    /// the listener's music are worth more than a few tiny strict ones.
    pub min_covered_share: f32,
    /// Free slots go to kinds of music with at least this many songs for a
    /// mix, counting no more of an artist than a mix may have …
    pub spare_songs: usize,
    /// … by at least this many artists.
    pub spare_artists: usize,
}

impl Default for ClusterParams {
    fn default() -> Self {
        ClusterParams {
            max_units: 600,
            min_clusters: 3,
            max_clusters: 6,
            min_mass_share: 0.08,
            max_cut: 24,
            hysteresis: 0.05,
            recluster_days: 7,
            unseen_mass_share: 0.25,
            min_link: 0.12,
            min_covered_share: 0.5,
            spare_songs: 20,
            spare_artists: 4,
        }
    }
}

/// One album to cluster, with its weight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Unit {
    pub album_ix: u32,
    pub mass: f32,
    /// The album's artist. Two albums by one artist say nothing about
    /// whether a group is a taste, so cuts are scored without such pairs.
    pub artist: u32,
}

/// One mix's cluster.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    /// Stable slot number, 0-based. Shown to the user as "Daily Mix slot+1".
    pub slot: u8,
    /// Sorted album ids.
    pub albums: Vec<AlbumId>,
}

/// What is remembered between days.
#[derive(Debug, Clone, PartialEq)]
pub struct ClusterState {
    /// Day number of the last full clustering.
    pub clustered_on: u32,
    /// Built without listening history ("Library Mixes").
    pub cold: bool,
    pub slots: Vec<Slot>,
    /// Sorted ids of the albums the last full clustering looked at and put
    /// in no cluster, because nothing was like them. They are not news: they
    /// do not count towards re-clustering early.
    pub left_out: Vec<AlbumId>,
}

/// The albums with positive mass, strongest first, at most `max`.
/// `artist_of` gives the artist of an album index.
pub fn top_units(mass: &[f32], artist_of: impl Fn(usize) -> u32, max: usize) -> Vec<Unit> {
    let mut units: Vec<Unit> = mass
        .iter()
        .enumerate()
        .filter(|&(_, &m)| m > 0.0)
        .map(|(ix, &m)| Unit {
            album_ix: ix as u32,
            mass: m,
            artist: artist_of(ix),
        })
        .collect();
    units.sort_by(|a, b| b.mass.total_cmp(&a.mass).then(a.album_ix.cmp(&b.album_ix)));
    units.truncate(max);
    units
}

/// Upper-triangular matrix without the diagonal.
struct Tri<T> {
    n: usize,
    data: Vec<T>,
}

impl<T: Copy + Default> Tri<T> {
    fn new(n: usize) -> Self {
        Tri {
            n,
            data: vec![T::default(); n * n.saturating_sub(1) / 2],
        }
    }

    fn at(&self, a: usize, b: usize) -> usize {
        let (i, j) = if a < b { (a, b) } else { (b, a) };
        debug_assert!(i != j && j < self.n);
        i * self.n - i * (i + 1) / 2 + (j - i - 1)
    }

    fn get(&self, a: usize, b: usize) -> T {
        self.data[self.at(a, b)]
    }

    fn set(&mut self, a: usize, b: usize, v: T) {
        let ix = self.at(a, b);
        self.data[ix] = v;
    }
}

fn quantise(s: f32) -> u8 {
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// A unit that is in no group.
const NO_GROUP: usize = usize::MAX;

/// Clusters `units` into groups of album indices.
///
/// `sim(a, b)` is the similarity of two album indices in 0..=1. The result is
/// ordered by mass, heaviest first; each group is sorted. There are between
/// `min_clusters` and `max_clusters` groups whenever the data allows it, and
/// fewer when it does not (for example a library with two albums, or one
/// whose albums have nothing in common).
///
/// Not every unit ends up in a group. Groups are only merged while they are
/// at least `min_link` alike, and a unit whose group is too small to be a mix
/// joins another only if it is that close to it. The rest are left out,
/// unless that would be most of the mass (`min_covered_share`): then
/// everything is grouped as well as it can be.
pub fn agglomerate(
    units: &[Unit],
    sim: impl Fn(u32, u32) -> f32,
    params: &ClusterParams,
) -> Vec<Vec<u32>> {
    let strict = agglomerate_at(units, &sim, params, params.min_link);
    let mass_of = |album: u32| {
        units
            .iter()
            .find(|u| u.album_ix == album)
            .map_or(0.0, |u| u.mass)
    };
    let total: f32 = units.iter().map(|u| u.mass).sum();
    let covered: f32 = strict.iter().flatten().map(|&album| mass_of(album)).sum();
    if params.min_link <= 0.0 || covered >= params.min_covered_share * total {
        strict
    } else {
        agglomerate_at(units, &sim, params, 0.0)
    }
}

fn agglomerate_at(
    units: &[Unit],
    sim: &impl Fn(u32, u32) -> f32,
    params: &ClusterParams,
    min_link: f32,
) -> Vec<Vec<u32>> {
    let n = units.len();
    if n == 0 {
        return Vec::new();
    }

    // Working similarities (averaged as clusters merge) and a compact copy of
    // the originals for scoring the cuts.
    let mut work: Tri<f32> = Tri::new(n);
    let mut orig: Tri<u8> = Tri::new(n);
    for i in 0..n {
        for j in i + 1..n {
            let s = sim(units[i].album_ix, units[j].album_ix);
            work.set(i, j, s);
            orig.set(i, j, quantise(s));
        }
    }

    // Average linkage, weighted by mass. Each merge absorbs `j` into `i`.
    let mut mass: Vec<f32> = units
        .iter()
        .map(|u| u.mass.max(f32::MIN_POSITIVE))
        .collect();
    let mut active: Vec<usize> = (0..n).collect();
    let mut merges: Vec<(usize, usize)> = Vec::with_capacity(n.saturating_sub(1));
    while active.len() > 1 {
        let mut best = (active[0], active[1], f32::NEG_INFINITY);
        for (p, &i) in active.iter().enumerate() {
            for &j in &active[p + 1..] {
                let s = work.get(i, j);
                if s > best.2 {
                    best = (i, j, s);
                }
            }
        }
        let (i, j, link) = best;
        if link < min_link {
            // What is left has nothing in common. It stays apart.
            break;
        }
        for &k in &active {
            if k != i && k != j {
                let merged =
                    (mass[i] * work.get(i, k) + mass[j] * work.get(j, k)) / (mass[i] + mass[j]);
                work.set(i, k, merged);
            }
        }
        mass[i] += mass[j];
        active.retain(|&k| k != j);
        merges.push((i, j));
    }

    // Try every cut of the tree and keep the best one that passes the mass rule.
    let unit_mass: Vec<f32> = units
        .iter()
        .map(|u| u.mass.max(f32::MIN_POSITIVE))
        .collect();
    let artist: Vec<u32> = units.iter().map(|u| u.artist).collect();
    let mut best: Option<(bool, usize, f32, Vec<usize>)> = None;
    // The tree stops at `roots` groups, so there is no shallower cut than that.
    let roots = active.len();
    for k in (roots..=n.min(params.max_cut).max(roots)).rev() {
        let labels = cut(n, &merges, k);
        let labels = enforce_mass_rule(labels, &unit_mass, &orig, params, min_link);
        let count = distinct(&labels);
        if count > params.max_clusters {
            continue;
        }
        let in_range = count >= params.min_clusters;
        let score = separation(&labels, &unit_mass, &artist, &orig);
        // Prefer a cluster count in range; then the better separation; with no
        // cut in range, the most clusters. Ties keep the earlier (deeper) cut.
        let better = match &best {
            None => true,
            Some((b_in_range, b_count, b_score, _)) => match (in_range, *b_in_range) {
                (true, false) => true,
                (false, true) => false,
                (true, true) => score > *b_score,
                (false, false) => count > *b_count || (count == *b_count && score > *b_score),
            },
        };
        if better {
            best = Some((in_range, count, score, labels));
        }
    }
    let labels = best.map(|b| b.3).unwrap_or_else(|| {
        // Every cut has more groups than there may be mixes: more unrelated
        // tastes than slots. The heaviest get the slots and the rest get
        // none, which is better than two tastes sharing a mix.
        let labels = enforce_mass_rule(cut(n, &merges, roots), &unit_mass, &orig, params, min_link);
        keep_heaviest(labels, &unit_mass, params.max_clusters)
    });

    // Turn labels into groups of album indices, heaviest first.
    let mut groups: Vec<(f32, Vec<u32>)> = Vec::new();
    let mut seen: Vec<usize> = Vec::new();
    for (u, &label) in labels.iter().enumerate() {
        if label == NO_GROUP {
            continue;
        }
        let g = match seen.iter().position(|&l| l == label) {
            Some(g) => g,
            None => {
                seen.push(label);
                groups.push((0.0, Vec::new()));
                groups.len() - 1
            }
        };
        groups[g].0 += unit_mass[u];
        groups[g].1.push(units[u].album_ix);
    }
    for (_, albums) in &mut groups {
        albums.sort_unstable();
    }
    groups.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1[0].cmp(&b.1[0])));
    groups.into_iter().map(|(_, albums)| albums).collect()
}

/// Labels after applying all but the last `k - 1` merges: `k` groups.
/// A unit's label is the index of the unit its group was merged into.
fn cut(n: usize, merges: &[(usize, usize)], k: usize) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..n).collect();
    for &(i, j) in &merges[..n - k] {
        parent[j] = i;
    }
    (0..n)
        .map(|mut u| {
            while parent[u] != u {
                u = parent[u];
            }
            u
        })
        .collect()
}

fn distinct(labels: &[usize]) -> usize {
    let mut seen: Vec<usize> = labels.iter().copied().filter(|&l| l != NO_GROUP).collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

fn group_masses(labels: &[usize], mass: &[f32]) -> Vec<f32> {
    let mut by_label = vec![0.0f32; labels.len()];
    for (u, &l) in labels.iter().enumerate() {
        by_label[l] += mass[u];
    }
    by_label
}

/// Mass-weighted mean similarity of unit `u` to the other members of group `label`.
fn mean_to_group(u: usize, label: usize, labels: &[usize], mass: &[f32], orig: &Tri<u8>) -> f32 {
    let (mut num, mut den) = (0.0f32, 0.0f32);
    for (v, &l) in labels.iter().enumerate() {
        if l == label && v != u {
            num += mass[v] * f32::from(orig.get(u, v));
            den += mass[v];
        }
    }
    if den > 0.0 { num / den / 255.0 } else { 0.0 }
}

/// Dissolves groups below the minimum mass share. Each of their units joins
/// the surviving group it is most like, if it is at least `min_link` like it,
/// and is otherwise left in no group.
fn enforce_mass_rule(
    mut labels: Vec<usize>,
    mass: &[f32],
    orig: &Tri<u8>,
    params: &ClusterParams,
    min_link: f32,
) -> Vec<usize> {
    let by_label = group_masses(&labels, mass);
    let total: f32 = mass.iter().sum();
    let mut survives: Vec<bool> = by_label
        .iter()
        .map(|&m| m > 0.0 && m >= params.min_mass_share * total)
        .collect();
    if !survives.iter().any(|&s| s) {
        // Nothing passes: keep the heaviest group so there is always one.
        let heaviest = (0..by_label.len())
            .max_by(|&a, &b| by_label[a].total_cmp(&by_label[b]).then(b.cmp(&a)))
            .expect("at least one unit");
        survives[heaviest] = true;
    }
    let frozen = labels.clone();
    for u in 0..labels.len() {
        if survives[frozen[u]] {
            continue;
        }
        let mut best = (usize::MAX, f32::NEG_INFINITY);
        for (label, &ok) in survives.iter().enumerate() {
            if ok {
                let s = mean_to_group(u, label, &frozen, mass, orig);
                if s > best.1 {
                    best = (label, s);
                }
            }
        }
        labels[u] = if best.1 >= min_link { best.0 } else { NO_GROUP };
    }
    labels
}

/// Leaves only the `keep` heaviest groups; the units of the others go to no group.
fn keep_heaviest(mut labels: Vec<usize>, mass: &[f32], keep: usize) -> Vec<usize> {
    let mut by_label: Vec<(usize, f32)> = Vec::new();
    for (u, &l) in labels.iter().enumerate() {
        if l == NO_GROUP {
            continue;
        }
        match by_label.iter_mut().find(|(label, _)| *label == l) {
            Some((_, m)) => *m += mass[u],
            None => by_label.push((l, mass[u])),
        }
    }
    by_label.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    for l in &mut labels {
        if !by_label.iter().take(keep).any(|(label, _)| label == l) {
            *l = NO_GROUP;
        }
    }
    labels
}

/// How well a grouping separates the units: the mass-weighted mean, over
/// units, of (similarity to the rest of its own group) minus (similarity to the
/// nearest other group).
///
/// Similarity to the own group alone would always favour more, smaller groups,
/// because sub-groups of one taste are tighter than the taste as a whole. The
/// subtraction makes splitting a taste in two cost more than it gains: the
/// other half becomes a very close "nearest other group". A unit alone in its
/// group has nothing to be similar to, so one-album clusters score badly.
///
/// Pairs of albums by one artist are left out altogether. They are always
/// very alike, and counting them makes "one artist" look like the best-
/// separated group there is, most of all in a library without tags, where
/// nothing else comes close. A group of one artist therefore scores like a
/// group of one album: it is not a taste.
///
/// A unit in no group scores zero and still counts in the mean, so a cut is
/// not better for leaving more out.
fn separation(labels: &[usize], mass: &[f32], artist: &[u32], orig: &Tri<u8>) -> f32 {
    // Compact the labels to 0..groups.
    let mut ids: Vec<usize> = labels.iter().copied().filter(|&l| l != NO_GROUP).collect();
    ids.sort_unstable();
    ids.dedup();
    let group: Vec<usize> = labels
        .iter()
        .map(|l| ids.binary_search(l).unwrap_or(NO_GROUP))
        .collect();

    let mut sums = vec![(0.0f32, 0.0f32); ids.len()];
    let (mut num, mut den) = (0.0f32, 0.0f32);
    for u in 0..labels.len() {
        den += mass[u];
        if group[u] == NO_GROUP {
            continue;
        }
        sums.fill((0.0, 0.0));
        for v in 0..labels.len() {
            if v != u && group[v] != NO_GROUP && artist[v] != artist[u] {
                sums[group[v]].0 += mass[v] * f32::from(orig.get(u, v));
                sums[group[v]].1 += mass[v];
            }
        }
        let mean = |g: usize| {
            if sums[g].1 > 0.0 {
                sums[g].0 / sums[g].1 / 255.0
            } else {
                0.0
            }
        };
        let own = mean(group[u]);
        let nearest_other = (0..ids.len())
            .filter(|&g| g != group[u])
            .map(mean)
            .fold(0.0f32, f32::max);
        num += mass[u] * (own - nearest_other);
    }
    if den > 0.0 { num / den } else { 0.0 }
}

/// Gives each new group a slot number, keeping yesterday's numbers where the
/// albums overlap most.
///
/// `groups` are sorted album ids, heaviest group first. With no previous state
/// the heaviest group takes slot 0. With one, every way of placing the groups
/// into the slots is tried (at most 720) and the placement with the largest
/// shared activation mass wins; a brand-new cluster takes the lowest free slot.
pub fn assign_slots(
    groups: Vec<Vec<AlbumId>>,
    mass_of: impl Fn(AlbumId) -> f32,
    prev: Option<&[Slot]>,
    max_slots: usize,
) -> Vec<Slot> {
    let groups: Vec<Vec<AlbumId>> = groups.into_iter().take(max_slots).collect();
    let k = groups.len();
    let mut overlap = vec![vec![0.0f32; max_slots]; k];
    if let Some(prev) = prev {
        for slot in prev.iter().filter(|s| usize::from(s.slot) < max_slots) {
            for (g, albums) in groups.iter().enumerate() {
                overlap[g][usize::from(slot.slot)] = albums
                    .iter()
                    .filter(|a| slot.albums.binary_search(a).is_ok())
                    .map(|&a| mass_of(a))
                    .sum();
            }
        }
    }

    fn search(
        g: usize,
        overlap: &[Vec<f32>],
        used: &mut Vec<bool>,
        current: &mut Vec<usize>,
        total: f32,
        best: &mut (f32, Vec<usize>),
    ) {
        if g == overlap.len() {
            // Strictly greater: the first placement found wins ties, and slots
            // are tried in ascending order, so ties go to the lowest slots.
            if total > best.0 {
                *best = (total, current.clone());
            }
            return;
        }
        for s in 0..used.len() {
            if !used[s] {
                used[s] = true;
                current.push(s);
                search(g + 1, overlap, used, current, total + overlap[g][s], best);
                current.pop();
                used[s] = false;
            }
        }
    }

    let mut best = (f32::NEG_INFINITY, Vec::new());
    search(
        0,
        &overlap,
        &mut vec![false; max_slots],
        &mut Vec::with_capacity(k),
        0.0,
        &mut best,
    );

    let mut slots: Vec<Slot> = groups
        .into_iter()
        .zip(best.1)
        .map(|(albums, s)| Slot {
            slot: s as u8,
            albums,
        })
        .collect();
    slots.sort_by_key(|s| s.slot);
    slots
}

/// Daily update between full clusterings.
///
/// `units` are today's strongest albums and `prev_slot[i]` is the slot unit `i`
/// was in yesterday, if any. An album stays where it was unless another
/// cluster is better by the hysteresis margin; an album no slot knows joins
/// its best cluster if it is at least `min_link` like it, and otherwise stays
/// out. All decisions are made against yesterday's membership, so the order
/// of `units` does not matter. Returns the new slot of every unit.
pub fn reassign(
    units: &[Unit],
    prev_slot: &[Option<u8>],
    sim: impl Fn(u32, u32) -> f32,
    params: &ClusterParams,
) -> Vec<Option<u8>> {
    let mut slots: Vec<u8> = prev_slot.iter().flatten().copied().collect();
    slots.sort_unstable();
    slots.dedup();
    if slots.is_empty() {
        return vec![None; units.len()];
    }
    units
        .iter()
        .enumerate()
        .map(|(u, unit)| {
            let mut mean = vec![(0.0f32, 0.0f32); slots.len()];
            for (v, other) in units.iter().enumerate() {
                if v == u {
                    continue;
                }
                if let Some(s) = prev_slot[v] {
                    let ix = slots.binary_search(&s).expect("slot was collected");
                    let m = other.mass.max(f32::MIN_POSITIVE);
                    mean[ix].0 += m * sim(unit.album_ix, other.album_ix);
                    mean[ix].1 += m;
                }
            }
            let score = |ix: usize| {
                if mean[ix].1 > 0.0 {
                    mean[ix].0 / mean[ix].1
                } else {
                    0.0
                }
            };
            let mut best = 0;
            for ix in 1..slots.len() {
                if score(ix) > score(best) {
                    best = ix;
                }
            }
            match prev_slot[u] {
                None => (score(best) >= params.min_link).then_some(slots[best]),
                Some(current) => {
                    let cur = slots.binary_search(&current).expect("slot was collected");
                    if score(best) > score(cur) + params.hysteresis {
                        Some(slots[best])
                    } else {
                        Some(current)
                    }
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Albums 0..n in `groups` equal blocks: high similarity inside a block, low across.
    fn block_sim(block: u32) -> impl Fn(u32, u32) -> f32 {
        move |a, b| if a / block == b / block { 0.9 } else { 0.1 }
    }

    fn units(n: u32, mass: impl Fn(u32) -> f32) -> Vec<Unit> {
        (0..n)
            .map(|ix| Unit {
                album_ix: ix,
                mass: mass(ix),
                // Every album its own artist, unless a test says otherwise.
                artist: ix,
            })
            .collect()
    }

    #[test]
    fn one_artists_albums_are_not_a_taste_of_their_own() {
        // Two tastes of three artists, two albums each: album = taste·6 + artist·2 + n.
        // Albums by one artist are identical; other albums of the taste are
        // only fairly alike, as with co-play and no tags.
        let sim = |a: u32, b: u32| {
            if a / 2 == b / 2 {
                1.0
            } else if a / 6 == b / 6 {
                0.35
            } else {
                0.0
            }
        };
        let mut twelve = units(12, |_| 1.0);
        for unit in &mut twelve {
            unit.artist = unit.album_ix / 2;
        }
        let params = ClusterParams {
            min_clusters: 1,
            ..ClusterParams::default()
        };
        let groups = agglomerate(&twelve, sim, &params);
        assert_eq!(
            groups,
            vec![vec![0, 1, 2, 3, 4, 5], vec![6, 7, 8, 9, 10, 11]]
        );

        // Scored with every album its own artist, the same data falls apart
        // into one group per artist: the behaviour this rule exists to stop.
        let groups = agglomerate(&units(12, |_| 1.0), sim, &params);
        assert_eq!(groups.len(), 6);
    }

    #[test]
    fn top_units_sorts_by_mass_and_drops_zero() {
        let got = top_units(&[0.0, 3.0, 1.0, 3.0, 0.5], |ix| ix as u32, 3);
        assert_eq!(
            got.iter().map(|u| u.album_ix).collect::<Vec<_>>(),
            [1, 3, 2]
        );
    }

    #[test]
    fn recovers_planted_blocks() {
        // 4 blocks of 10 albums.
        let groups = agglomerate(
            &units(40, |_| 1.0),
            block_sim(10),
            &ClusterParams::default(),
        );
        assert_eq!(groups.len(), 4);
        for g in &groups {
            assert_eq!(g.len(), 10);
            assert!(g.iter().all(|&a| a / 10 == g[0] / 10), "{g:?}");
        }
    }

    /// Like [`block_sim`], with a chosen likeness across blocks.
    fn blocks(block: u32, across: f32) -> impl Fn(u32, u32) -> f32 {
        move |a, b| if a / block == b / block { 0.9 } else { across }
    }

    #[test]
    fn never_more_than_max_clusters() {
        // 9 equal blocks that are somewhat alike: only 6 mixes are allowed,
        // so some blocks share.
        let groups = agglomerate(
            &units(90, |_| 1.0),
            blocks(10, 0.3),
            &ClusterParams::default(),
        );
        assert!(groups.len() <= 6 && groups.len() >= 3, "{}", groups.len());
        assert_eq!(groups.iter().map(Vec::len).sum::<usize>(), 90);
    }

    #[test]
    fn more_unrelated_tastes_than_slots_leaves_the_lightest_without_a_mix() {
        // 9 blocks with nothing in common, block b weighing b + 1. Putting
        // two in one mix would make it a mix of nothing in particular.
        let groups = agglomerate(
            &units(90, |ix| (ix / 10 + 1) as f32),
            block_sim(10),
            &ClusterParams::default(),
        );
        assert_eq!(groups.len(), 6);
        for g in &groups {
            assert_eq!(g.len(), 10);
            assert!(g.iter().all(|&a| a / 10 == g[0] / 10), "{g:?}");
            assert!(g[0] / 10 >= 3, "the three lightest blocks are out: {g:?}");
        }
    }

    #[test]
    fn small_tastes_below_the_mass_rule_are_absorbed_by_what_they_are_like() {
        // Blocks 0-2 are heavy; block 3 has 2% of the mass and is a little
        // like the others.
        let mass = |ix: u32| if ix / 10 == 3 { 0.06 } else { 1.0 };
        let groups = agglomerate(&units(40, mass), blocks(10, 0.3), &ClusterParams::default());
        assert_eq!(groups.len(), 3);
        assert_eq!(
            groups.iter().map(Vec::len).sum::<usize>(),
            40,
            "no album is lost"
        );
    }

    #[test]
    fn albums_that_are_like_nothing_else_are_left_out() {
        // The same, but block 3 has nothing in common with the others: only
        // what two albums get for their release years. Before this rule its
        // albums were put in whichever mix was least unlike them.
        let mass = |ix: u32| if ix / 10 == 3 { 0.06 } else { 1.0 };
        let groups = agglomerate(&units(40, mass), block_sim(10), &ClusterParams::default());
        assert_eq!(groups.len(), 3);
        for g in &groups {
            assert_eq!(g.len(), 10);
            assert!(g.iter().all(|&a| a / 10 == g[0] / 10 && a < 30), "{g:?}");
        }
    }

    #[test]
    fn when_nothing_is_like_anything_everything_is_grouped_anyway() {
        // Holding to the rule here would leave one album in one group and no
        // mixes worth the name. Loose groups of everything are better.
        let nothing = |a: u32, b: u32| 0.01 + ((a * 7 + b * 7) % 5) as f32 * 0.01;
        let groups = agglomerate(&units(30, |_| 1.0), nothing, &ClusterParams::default());
        assert!((3..=6).contains(&groups.len()), "{groups:?}");
        assert_eq!(groups.iter().map(Vec::len).sum::<usize>(), 30);

        // Held to regardless when told to.
        let params = ClusterParams {
            min_covered_share: 0.0,
            ..ClusterParams::default()
        };
        let strict = agglomerate(&units(30, |_| 1.0), nothing, &params);
        assert_eq!(strict.iter().map(Vec::len).sum::<usize>(), 1);
    }

    #[test]
    fn one_replayed_album_does_not_become_a_cluster_by_itself_when_it_has_neighbours() {
        // Album 0 has huge mass; it still belongs with its block.
        let mass = |ix: u32| if ix == 0 { 30.0 } else { 1.0 };
        let groups = agglomerate(&units(40, mass), block_sim(10), &ClusterParams::default());
        let home = groups.iter().find(|g| g.contains(&0)).unwrap();
        assert_eq!(home.len(), 10);
    }

    #[test]
    fn tiny_libraries_do_not_panic() {
        let p = ClusterParams::default();
        assert!(agglomerate(&[], block_sim(10), &p).is_empty());
        assert_eq!(
            agglomerate(&units(1, |_| 1.0), block_sim(10), &p),
            vec![vec![0]]
        );
        let two = agglomerate(&units(2, |_| 1.0), |_, _| 0.0, &p);
        assert_eq!(two.iter().map(Vec::len).sum::<usize>(), 2);
    }

    #[test]
    fn result_is_deterministic_and_order_independent_of_ties() {
        let p = ClusterParams::default();
        let a = agglomerate(&units(60, |ix| 1.0 + (ix % 7) as f32), block_sim(12), &p);
        let b = agglomerate(&units(60, |ix| 1.0 + (ix % 7) as f32), block_sim(12), &p);
        assert_eq!(a, b);
    }

    #[test]
    fn first_clustering_numbers_slots_by_mass() {
        let slots = assign_slots(vec![vec![5, 6], vec![1], vec![9]], |_| 1.0, None, 6);
        assert_eq!(slots.iter().map(|s| s.slot).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(slots[0].albums, [5, 6]);
    }

    #[test]
    fn slots_follow_their_albums() {
        let prev = [
            Slot {
                slot: 0,
                albums: vec![1, 2, 3],
            },
            Slot {
                slot: 1,
                albums: vec![10, 11],
            },
            Slot {
                slot: 2,
                albums: vec![20, 21],
            },
        ];
        // Today the jazz cluster (10, 11) is the heaviest, but it stays in slot 1.
        let slots = assign_slots(
            vec![vec![10, 11, 12], vec![20, 21], vec![1, 2, 3]],
            |_| 1.0,
            Some(&prev),
            6,
        );
        let slot_of = |album: u32| {
            slots
                .iter()
                .find(|s| s.albums.contains(&album))
                .unwrap()
                .slot
        };
        assert_eq!(slot_of(10), 1);
        assert_eq!(slot_of(20), 2);
        assert_eq!(slot_of(1), 0);
    }

    #[test]
    fn a_new_cluster_takes_the_lowest_free_slot_and_dead_slots_are_freed() {
        let prev = [
            Slot {
                slot: 0,
                albums: vec![1, 2],
            },
            Slot {
                slot: 1,
                albums: vec![10, 11],
            },
            Slot {
                slot: 2,
                albums: vec![20, 21],
            },
        ];
        // Slot 0's cluster is gone; a brand-new one (30, 31) appeared.
        let slots = assign_slots(
            vec![vec![30, 31], vec![20, 21], vec![10, 11]],
            |_| 1.0,
            Some(&prev),
            6,
        );
        let slot_of = |album: u32| {
            slots
                .iter()
                .find(|s| s.albums.contains(&album))
                .unwrap()
                .slot
        };
        assert_eq!(slot_of(10), 1);
        assert_eq!(slot_of(20), 2);
        assert_eq!(slot_of(30), 0);
    }

    #[test]
    fn reassign_has_hysteresis() {
        // Units 0-2 in slot 0, 3-5 in slot 1. Unit 2 is slightly closer to slot 1.
        let u = units(7, |_| 1.0);
        let prev = [Some(0), Some(0), Some(0), Some(1), Some(1), Some(1), None];
        let sim = |a: u32, b: u32| {
            let (a, b) = (a.min(b), a.max(b));
            match (a, b) {
                (2, 3..=5) => 0.52, // unit 2 → slot 1
                (0..=1, 2) => 0.50, // unit 2 → slot 0: only 0.02 worse
                (0..=2, 6) => 0.2,  // new unit 6 clearly belongs to slot 1
                (3..=5, 6) => 0.8,
                (0..=2, 0..=2) => 0.9,
                (3..=5, 3..=5) => 0.9,
                _ => 0.1,
            }
        };
        let p = ClusterParams::default();
        let got = reassign(&u, &prev, sim, &p);
        assert_eq!(got[2], Some(0), "0.02 is inside the margin: it stays");
        assert_eq!(
            got[6],
            Some(1),
            "an album no slot knows joins its best cluster"
        );
        assert_eq!(&got[..2], &[Some(0), Some(0)]);

        // Past the margin it moves.
        let strong = |a: u32, b: u32| {
            let (lo, hi) = (a.min(b), a.max(b));
            if lo == 2 && (3..=5).contains(&hi) {
                0.7
            } else {
                sim(a, b)
            }
        };
        assert_eq!(reassign(&u, &prev, strong, &p)[2], Some(1));
    }

    #[test]
    fn reassign_leaves_out_an_album_that_is_like_no_cluster() {
        // Units 0-1 in slot 0, 2-3 in slot 1; unit 4 is new and has only its
        // release year in common with either.
        let u = units(5, |_| 1.0);
        let prev = [Some(0), Some(0), Some(1), Some(1), None];
        let sim = |a: u32, b: u32| {
            let (a, b) = (a.min(b), a.max(b));
            match (a, b) {
                (0, 1) | (2, 3) => 0.9,
                (_, 4) => 0.1,
                _ => 0.0,
            }
        };
        let got = reassign(&u, &prev, sim, &ClusterParams::default());
        assert_eq!(got, vec![Some(0), Some(0), Some(1), Some(1), None]);
    }

    #[test]
    fn reassign_without_any_slots_assigns_nothing() {
        let got = reassign(
            &units(3, |_| 1.0),
            &[None, None, None],
            |_, _| 0.5,
            &ClusterParams::default(),
        );
        assert_eq!(got, vec![None, None, None]);
    }
}
