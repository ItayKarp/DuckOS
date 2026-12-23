//! "New Music": one mix of what was added to the library lately and has
//! hardly been played.
//!
//! The other mixes are tastes, and music unlike anything played yet is in
//! none of them. This one asks only when a song came. Its artists take turns,
//! because new music comes an album at a time and the rule of the other mixes,
//! no artist on more than a third, would often leave nothing.
//! See docs/recommendation-engine.md §4.9.

use crate::library::{Library, TrackId};
use crate::mix::{Mix, MixParams, Pick, Pool, Reason};
use crate::rng::{self, Rng};
use crate::scores::Scores;

/// The slot of this mix: the first after those of the tastes, always the same.
pub const NEW_MUSIC_SLOT: u8 = 6;

const SALT_FRESH: u64 = 0xf4e5;
const DAY: u32 = 86_400;

#[derive(Debug, Clone, PartialEq)]
pub struct FreshParams {
    /// A song is new for this many days after it was added.
    pub days: u32,
    /// Songs in the mix at most, and of one artist.
    pub size: usize,
    pub per_artist: usize,
    /// A mix shorter than this is not offered.
    pub min_size: usize,
    /// A song heard or turned down this often is not new any more.
    pub max_exposures: u16,
    /// When more than this share of the library is new, the library itself
    /// is (a card just filled), and there is no such mix.
    pub max_share: f32,
}

impl Default for FreshParams {
    fn default() -> Self {
        FreshParams {
            days: 30,
            size: 25,
            per_artist: 10,
            min_size: 5,
            max_exposures: 2,
            max_share: 0.5,
        }
    }
}

/// The mix of new music, or `None` if too little is new. `used` are the
/// tracks of the day's other mixes, `recent` those of this mix's last few days.
pub fn build(
    lib: &Library,
    scores: &Scores,
    used: &[Mix],
    recent: &[(u8, Vec<TrackId>)],
    day: u32,
    params: &FreshParams,
    mix: &MixParams,
) -> Option<Mix> {
    let slot = NEW_MUSIC_SLOT;
    // The scores are those of the start of the day; a song that came since
    // then is new too. A date further ahead is a clock that was wrong.
    let is_new = |added: u32| {
        added != 0
            && added <= scores.now.saturating_add(DAY)
            && scores.now.saturating_sub(added) < params.days * DAY
    };
    let present = lib.tracks().iter().filter(|t| !t.hidden);
    let new = present.clone().filter(|t| is_new(t.added)).count();
    if new as f32 > present.count() as f32 * params.max_share {
        return None;
    }

    let used: Vec<TrackId> = used
        .iter()
        .flat_map(|m| m.picks.iter().map(|p| p.track))
        .collect();
    let was_recent = |id: TrackId| {
        let mut own = recent.iter().filter(|(s, _)| *s == slot);
        own.any(|(_, tracks)| tracks.contains(&id))
    };
    // Per artist, the best first: not in the last few of these mixes, then
    // the later added, with enough chance in it that the days differ.
    let mut artists: Vec<(usize, Vec<(f64, usize)>)> = Vec::new();
    for (ix, track) in lib.tracks().iter().enumerate() {
        let score = &scores.tracks[ix];
        let resting = scores
            .days_since_play(ix)
            .is_some_and(|d| d < mix.rest_days);
        let flicked = score.skims >= mix.gate_exposures && scores.q(lib, ix) < mix.gate_q;
        if !is_new(track.added)
            || scores.is_hidden(lib, ix)
            || score.exposures >= params.max_exposures
            || resting
            || flicked
            || scores.not_for_mix.contains(&(ix as u32, slot))
            || used.contains(&track.id)
        {
            continue;
        }
        let age = f64::from(scores.now.saturating_sub(track.added)) / f64::from(params.days * DAY);
        let chance = Rng::new(rng::seed(day, slot, track.id, SALT_FRESH)).unit();
        let key = age + chance + if was_recent(track.id) { 2.0 } else { 0.0 };
        let artist = lib.credited_artist_of(ix);
        match artists.iter_mut().find(|(a, _)| *a == artist) {
            Some((_, songs)) => songs.push((key, ix)),
            None => artists.push((artist, vec![(key, ix)])),
        }
    }
    for (_, songs) in &mut artists {
        songs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        songs.truncate(params.per_artist);
    }
    artists.sort_by(|a, b| a.1[0].0.total_cmp(&b.1[0].0).then(a.0.cmp(&b.0)));

    let turns = (0..params.per_artist).flat_map(|turn| {
        let artists = artists.iter();
        artists.filter_map(move |(artist, songs)| songs.get(turn).map(|&(_, ix)| (*artist, ix)))
    });
    let chosen: Vec<(usize, usize)> = turns.take(params.size).collect();
    if chosen.len() < params.min_size {
        return None;
    }
    // Each artist's songs are spread evenly over the mix.
    let of_artist = |artist: usize| chosen.iter().filter(move |&&(a, _)| a == artist);
    let mut order: Vec<(f32, usize)> = Vec::with_capacity(chosen.len());
    for (artist, _) in &artists {
        let count = of_artist(*artist).count() as f32;
        let songs = of_artist(*artist).enumerate();
        order.extend(songs.map(|(n, &(_, ix))| ((n as f32 + 0.5) / count, ix)));
    }
    // Stable: at the same place, the artists keep their order.
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let picks = order.into_iter().map(|(_, ix)| {
        let track = &lib.tracks()[ix];
        Pick {
            track: track.id,
            pool: Pool::Unheard,
            reason: Reason::Added { added: track.added },
        }
    });
    Some(Mix {
        slot,
        picks: picks.collect(),
    })
}
