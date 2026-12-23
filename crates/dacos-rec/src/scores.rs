//! Two scores per track, computed from the whole event log every day.
//!
//! * **Activation**: how much you want the track now. A power-law sum over
//!   past positive plays (ACT-R base-level activation).
//! * **Valuation**: how likely you are to finish it when it plays. A Beta
//!   model whose prior flows artist → album → track.
//!
//! The log is scanned in one pass with constant extra memory; nothing is
//! carried over from yesterday, so there is no incremental state to corrupt.
//! See docs/recommendation-engine.md §3.

use dacos_events::{Event, Kind};

use crate::library::Library;
use crate::reward::{Classifier, Outcome, Reward, RewardParams};

const DAY: f32 = 86_400.0;

#[derive(Debug, Clone, PartialEq)]
pub struct ScoreParams {
    pub reward: RewardParams,
    /// Power-law decay exponent `d` of activation.
    pub decay: f32,
    /// A play never counts as more recent than this many days.
    pub min_age_days: f32,
    /// Half-life of the evidence behind valuation.
    pub valuation_half_life_days: f32,
    /// Added to a liked track's positive evidence; never decays.
    pub like_bonus: f32,
    /// Strength of the global prior on an artist's completion rate.
    pub artist_prior: f32,
    /// Strength of the artist prior on an album's completion rate.
    pub album_prior: f32,
    /// Strength of the album prior on a track's valuation.
    pub track_prior: f32,
    /// Completion rate assumed before there is any history.
    pub base_rate: f32,
    /// Strength of that assumption, in plays.
    pub base_rate_strength: f32,
    /// Age given to plays recorded while the clock was not trusted.
    pub untrusted_age_days: f32,
    /// How long a "not for this mix" keeps a track out of that slot.
    pub not_for_mix_days: f32,
}

impl Default for ScoreParams {
    fn default() -> Self {
        ScoreParams {
            reward: RewardParams::default(),
            decay: 0.5,
            min_age_days: 0.25,
            valuation_half_life_days: 180.0,
            like_bonus: 6.0,
            artist_prior: 5.0,
            album_prior: 4.0,
            track_prior: 3.0,
            base_rate: 0.7,
            base_rate_strength: 10.0,
            untrusted_age_days: 30.0,
            not_for_mix_days: 90.0,
        }
    }
}

/// Everything the log says about one track.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TrackScore {
    /// `Σ w · age^(−d)` over positive plays. Its logarithm is the ACT-R activation.
    pub act: f32,
    /// The part of `act` that came from plays the user chose themselves.
    pub act_intent: f32,
    /// Decayed evidence that the track gets finished. Scrobbles add nothing
    /// here: they show a track was wanted, not that it is never skipped.
    pub pos: f32,
    /// Decayed negative evidence.
    pub neg: f32,
    /// Start time of the latest play that was heard or rejected; 0 if never.
    /// Flicking past a song does not count.
    pub last_play: u32,
    /// Number of plays that were heard or rejected (not neutral ones, and not
    /// the ones flicked past).
    pub exposures: u16,
    /// Number of times it was flicked past. Counts against the song a little,
    /// and does not make it one that was heard.
    pub skims: u16,
    pub liked: bool,
    /// Hidden through a feedback record (the library's own flag is separate).
    pub hidden: bool,
}

/// The result of scanning the log.
#[derive(Debug, Clone)]
pub struct Scores {
    /// Unix seconds the scores were computed for.
    pub now: u32,
    /// One entry per library track, by track index.
    pub tracks: Vec<TrackScore>,
    /// By artist index.
    pub artist_hidden: Vec<bool>,
    /// Activation summed per artist index.
    pub artist_act: Vec<f32>,
    /// `(track index, mix slot)` pairs currently kept apart.
    pub not_for_mix: Vec<(u32, u8)>,
    /// Number of positive plays in the log. Decides cold start.
    pub positive_plays: u32,
    params: ScoreParams,
    global_rate: f32,
    album_rate: Vec<f32>,
}

impl Scores {
    /// Scans `events` (in log order) and scores every track in `lib` as of `now`.
    ///
    /// Records about tracks no longer in the library are skipped. Records dated
    /// after `now` are skipped too, which is what a replay at an earlier date needs.
    pub fn compute(
        lib: &Library,
        events: impl IntoIterator<Item = Event>,
        now: u32,
        params: &ScoreParams,
    ) -> Scores {
        let mut b = Builder::new(lib, now, params);
        for e in events {
            b.push(e);
        }
        b.finish()
    }

    /// Beta parameters `(α, β)` of the track's valuation.
    pub fn alpha_beta(&self, lib: &Library, track_ix: usize) -> (f32, f32) {
        let t = &self.tracks[track_ix];
        let p = &self.params;
        let prior = self.album_rate[lib.album_of(track_ix)];
        let like = if t.liked { p.like_bonus } else { 0.0 };
        (
            p.track_prior * prior + t.pos + like,
            p.track_prior * (1.0 - prior) + t.neg,
        )
    }

    /// Posterior mean of the valuation: the chance the track is finished when it plays.
    pub fn q(&self, lib: &Library, track_ix: usize) -> f32 {
        let (a, b) = self.alpha_beta(lib, track_ix);
        a / (a + b)
    }

    /// Hidden by the library flag, a feedback record, or its artist.
    pub fn is_hidden(&self, lib: &Library, track_ix: usize) -> bool {
        lib.tracks()[track_ix].hidden
            || self.tracks[track_ix].hidden
            || self.artist_hidden[lib.artist_of(track_ix)]
    }

    /// Days since the track was last heard or rejected, if ever.
    pub fn days_since_play(&self, track_ix: usize) -> Option<f32> {
        let last = self.tracks[track_ix].last_play;
        (last != 0).then(|| self.now.saturating_sub(last) as f32 / DAY)
    }

    /// Activation summed per album index, hidden tracks excluded.
    /// With `intentional_only`, counts only plays the user chose themselves.
    pub fn album_mass(&self, lib: &Library, intentional_only: bool) -> Vec<f32> {
        let mut mass = vec![0.0f32; lib.albums().len()];
        for (ix, t) in self.tracks.iter().enumerate() {
            if !self.is_hidden(lib, ix) {
                mass[lib.album_of(ix)] += if intentional_only {
                    t.act_intent
                } else {
                    t.act
                };
            }
        }
        mass
    }

    /// Completion rate across the whole log, smoothed towards the base rate.
    pub fn global_rate(&self) -> f32 {
        self.global_rate
    }
}

struct Builder<'a> {
    lib: &'a Library,
    now: u32,
    params: &'a ScoreParams,
    classifier: Classifier,
    tracks: Vec<TrackScore>,
    artist_hidden: Vec<bool>,
    /// `(track index, slot, time)`, latest record per pair wins.
    not_for_mix: Vec<(u32, u8, u32)>,
    positive_plays: u32,
}

impl<'a> Builder<'a> {
    fn new(lib: &'a Library, now: u32, params: &'a ScoreParams) -> Self {
        Builder {
            lib,
            now,
            params,
            classifier: Classifier::new(params.reward.clone()),
            tracks: vec![TrackScore::default(); lib.len()],
            artist_hidden: vec![false; lib.artists().len()],
            not_for_mix: Vec::new(),
            positive_plays: 0,
        }
    }

    fn push(&mut self, e: Event) {
        if e.time > self.now && !e.clock_untrusted {
            return;
        }
        if e.kind.is_play() {
            // The classifier needs to see every play, including ones for tracks
            // that have since left the library, to judge skip streaks.
            let (lib, now, params) = (self.lib, self.now, self.params);
            let (tracks, positives) = (&mut self.tracks, &mut self.positive_plays);
            self.classifier.push(e, &mut |e, r| {
                apply(lib, now, params, tracks, positives, e, r)
            });
            return;
        }
        match e.kind {
            Kind::HideArtist | Kind::UnhideArtist => {
                // The subject is one of the artist's tracks.
                if let Some(track) = self.lib.track_ix(e.subject) {
                    let ix = self.lib.artist_of(track);
                    self.artist_hidden[ix] = e.kind == Kind::HideArtist;
                }
            }
            Kind::Like | Kind::Unlike | Kind::HideTrack | Kind::UnhideTrack | Kind::NotForMix => {
                let Some(ix) = self.lib.track_ix(e.subject) else {
                    return;
                };
                let t = &mut self.tracks[ix];
                match e.kind {
                    Kind::Like => t.liked = true,
                    Kind::Unlike => t.liked = false,
                    Kind::HideTrack => t.hidden = true,
                    Kind::UnhideTrack => t.hidden = false,
                    _ => {
                        let key = (ix as u32, e.context_id);
                        match self
                            .not_for_mix
                            .iter_mut()
                            .find(|(t, s, _)| (*t, *s) == key)
                        {
                            Some(entry) => entry.2 = entry.2.max(e.time),
                            None => self.not_for_mix.push((key.0, key.1, e.time)),
                        }
                    }
                }
            }
            // Discovery feedback is read by the discovery code, not here.
            _ => {}
        }
    }

    fn finish(mut self) -> Scores {
        let (lib, now, params) = (self.lib, self.now, self.params);
        let (tracks, positives) = (&mut self.tracks, &mut self.positive_plays);
        self.classifier
            .finish(&mut |e, r| apply(lib, now, params, tracks, positives, e, r));

        // Completion rates, smoothed from the top down.
        let mut artist = vec![(0.0f32, 0.0f32); lib.artists().len()];
        let mut album = vec![(0.0f32, 0.0f32); lib.albums().len()];
        let mut artist_act = vec![0.0f32; lib.artists().len()];
        let mut global = (0.0f32, 0.0f32);
        for (ix, t) in self.tracks.iter().enumerate() {
            let seen = t.pos + t.neg;
            let a = &mut artist[lib.artist_of(ix)];
            a.0 += t.pos;
            a.1 += seen;
            let b = &mut album[lib.album_of(ix)];
            b.0 += t.pos;
            b.1 += seen;
            global.0 += t.pos;
            global.1 += seen;
            artist_act[lib.artist_of(ix)] += t.act;
        }
        let p = params;
        let global_rate =
            (global.0 + p.base_rate * p.base_rate_strength) / (global.1 + p.base_rate_strength);
        let artist_rate: Vec<f32> = artist
            .iter()
            .map(|&(c, n)| (c + p.artist_prior * global_rate) / (n + p.artist_prior))
            .collect();
        let album_rate: Vec<f32> = album
            .iter()
            .enumerate()
            .map(|(ix, &(c, n))| {
                let parent = artist_rate[lib.albums()[ix].artist_ix as usize];
                (c + p.album_prior * parent) / (n + p.album_prior)
            })
            .collect();

        let horizon = (p.not_for_mix_days * DAY) as u32;
        let not_for_mix = self
            .not_for_mix
            .iter()
            .filter(|&&(_, _, time)| now.saturating_sub(time) <= horizon)
            .map(|&(track, slot, _)| (track, slot))
            .collect();

        Scores {
            now,
            tracks: self.tracks,
            artist_hidden: self.artist_hidden,
            artist_act,
            not_for_mix,
            positive_plays: self.positive_plays,
            params: params.clone(),
            global_rate,
            album_rate,
        }
    }
}

/// Adds one classified play to its track's sums.
fn apply(
    lib: &Library,
    now: u32,
    p: &ScoreParams,
    tracks: &mut [TrackScore],
    positive_plays: &mut u32,
    e: &Event,
    reward: Reward,
) {
    let Some(ix) = lib.track_ix(e.subject) else {
        return;
    };
    let t = &mut tracks[ix];
    let age_days = if e.clock_untrusted {
        p.untrusted_age_days
    } else {
        (now.saturating_sub(e.time) as f32 / DAY).max(p.min_age_days)
    };
    let evidence_decay = 0.5f32.powf(age_days / p.valuation_half_life_days);
    match reward.outcome {
        Outcome::Neutral => return,
        Outcome::Positive(w) => {
            let a = w * age_days.powf(-p.decay);
            t.act += a;
            if reward.intentional {
                t.act_intent += a;
            }
            if reward.judged {
                t.pos += w * evidence_decay;
            }
            *positive_plays += 1;
        }
        Outcome::Negative(c) => t.neg += c * evidence_decay,
    }
    if reward.skimmed {
        t.skims = t.skims.saturating_add(1);
        return;
    }
    t.exposures = t.exposures.saturating_add(1);
    if !e.clock_untrusted {
        t.last_play = t.last_play.max(e.time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Track;
    use dacos_events::Context;

    const NOW: u32 = 1_800_000_000;
    const D: u32 = 86_400;

    fn lib() -> Library {
        // Artist 1: albums 10 (tracks 1, 2) and 11 (track 3). Artist 2: album 20 (track 4).
        let t = |id, artist, album| Track {
            id,
            artist,
            album,
            genres: [0; 3],
            year: 2000,
            duration_s: 240,
            added: 0,
            hidden: false,
        };
        Library::new(vec![t(1, 1, 10), t(2, 1, 10), t(3, 1, 11), t(4, 2, 20)])
    }

    fn full(track: u32, days_ago: u32) -> Event {
        let mut e = Event::play(track, NOW - days_ago * D, 240, 240, Kind::Finished);
        e.context = Context::Album;
        e
    }

    fn skip(track: u32, days_ago: u32) -> Event {
        let mut e = Event::play(track, NOW - days_ago * D, 10, 240, Kind::Skipped);
        e.context = Context::Album;
        e
    }

    fn scores(events: Vec<Event>) -> Scores {
        Scores::compute(&lib(), events, NOW, &ScoreParams::default())
    }

    #[test]
    fn activation_follows_a_power_law() {
        let s = scores(vec![full(1, 1), full(2, 90), full(3, 180)]);
        assert!((s.tracks[0].act - 1.0).abs() < 1e-4);
        // The reason for the power law: an album loved last spring is still there.
        assert!(
            (s.tracks[1].act - 0.1054).abs() < 1e-3,
            "90 days keeps about 10.5%"
        );
        assert!(
            (s.tracks[2].act - 0.0745).abs() < 1e-3,
            "180 days keeps about 7.5%"
        );
        assert_eq!(s.tracks[3].act, 0.0);
        assert_eq!(s.positive_plays, 3);
    }

    #[test]
    fn very_recent_plays_are_capped() {
        let mut e = full(1, 0);
        e.time = NOW - 60;
        let s = scores(vec![e]);
        assert!((s.tracks[0].act - 2.0).abs() < 1e-4, "0.25 days ^ -0.5 = 2");
    }

    #[test]
    fn how_much_and_how_well_are_separate() {
        // Track 1: played 10 times, never skipped. Track 2: played 10 times, skipped 10 times.
        let mut events = Vec::new();
        for d in 1..=10 {
            events.push(full(1, d * 3));
            events.push(full(2, d * 3));
            events.push(skip(2, d * 3 + 1));
        }
        let s = scores(events);
        let l = lib();
        assert!(
            (s.tracks[0].act - s.tracks[1].act).abs() < 1e-4,
            "same activation"
        );
        assert!(s.q(&l, 0) > 0.85);
        assert!(s.q(&l, 1) < 0.6, "but very different valuation");
        assert_eq!(s.tracks[0].exposures, 10);
        assert_eq!(s.tracks[1].exposures, 20);
    }

    #[test]
    fn priors_flow_from_artist_to_album_to_track() {
        // Artist 1's album 10 gets skipped a lot through track 1. Track 2 (same
        // album) and track 3 (same artist, other album) have no plays of their own.
        let events: Vec<Event> = (1..=12).map(|d| skip(1, d * 10)).collect();
        let s = scores(events);
        let l = lib();
        let (same_album, same_artist, other_artist) = (s.q(&l, 1), s.q(&l, 2), s.q(&l, 3));
        assert!(same_album < same_artist, "{same_album} < {same_artist}");
        assert!(same_artist < other_artist, "{same_artist} < {other_artist}");
        assert!(other_artist < 0.7, "the global rate dropped too");
    }

    #[test]
    fn scrobbles_raise_activation_but_not_valuation() {
        let scrobble = |track, days_ago: u32| {
            let mut e = Event::play(track, NOW - days_ago * D, 240, 240, Kind::Scrobbled);
            e.imported = true;
            e
        };
        // Track 1 was scrobbled forty times; nothing is known about skips.
        let s = scores((1..=40).map(|d| scrobble(1, d * 3)).collect());
        let l = lib();
        assert!(s.tracks[0].act > 1.0, "it was clearly wanted");
        assert_eq!(s.tracks[0].exposures, 40, "and it is not \"unheard\"");
        assert_eq!(s.positive_plays, 40);
        assert_eq!(s.tracks[0].pos, 0.0);
        assert!(
            (s.q(&l, 0) - 0.7).abs() < 1e-5,
            "valuation stays at the base rate: {}",
            s.q(&l, 0)
        );

        // With real plays beside the scrobbles, only the real plays move it.
        let mut events: Vec<Event> = (1..=40).map(|d| scrobble(1, d * 3)).collect();
        events.extend((1..=10).map(|d| skip(1, d * 2)));
        let s = scores(events);
        assert!(
            s.q(&l, 0) < 0.3,
            "ten skips and no observed finishes: {}",
            s.q(&l, 0)
        );
    }

    #[test]
    fn no_history_gives_the_base_rate() {
        let s = scores(vec![]);
        let l = lib();
        for ix in 0..l.len() {
            assert!((s.q(&l, ix) - 0.7).abs() < 1e-5);
            assert_eq!(s.days_since_play(ix), None);
        }
        assert_eq!(s.positive_plays, 0);
    }

    #[test]
    fn like_and_hide_feedback() {
        let events = vec![
            Event::feedback(1, NOW - 5 * D, Kind::Like),
            Event::feedback(2, NOW - 5 * D, Kind::HideTrack),
            Event::feedback(3, NOW - 5 * D, Kind::HideTrack),
            Event::feedback(3, NOW - 4 * D, Kind::UnhideTrack),
            Event::feedback(4, NOW - 5 * D, Kind::HideArtist), // track 4 is artist 2's
        ];
        let s = scores(events);
        let l = lib();
        assert!(s.tracks[0].liked);
        assert!(s.q(&l, 0) > 0.85, "a like is strong positive evidence");
        assert!(s.is_hidden(&l, 1));
        assert!(!s.is_hidden(&l, 2), "unhidden again");
        assert!(s.is_hidden(&l, 3), "its artist is hidden");
        assert!(!s.is_hidden(&l, 0));
    }

    #[test]
    fn not_for_mix_expires() {
        let mut recent = Event::feedback(1, NOW - 10 * D, Kind::NotForMix);
        recent.context_id = 2;
        let mut old = Event::feedback(4, NOW - 200 * D, Kind::NotForMix);
        old.context_id = 0;
        let s = scores(vec![old, recent]);
        assert_eq!(s.not_for_mix, vec![(0, 2)]);
    }

    #[test]
    fn passive_plays_do_not_count_as_intentional() {
        let mut in_mix = full(1, 2);
        in_mix.context = Context::Mix;
        let s = scores(vec![in_mix, full(2, 2)]);
        assert!(s.tracks[0].act > 0.0);
        assert_eq!(s.tracks[0].act_intent, 0.0);
        assert!(
            (s.tracks[0].act * 2.0 - s.tracks[1].act).abs() < 1e-4,
            "half weight"
        );
        assert_eq!(s.tracks[1].act, s.tracks[1].act_intent);
        let l = lib();
        let all = s.album_mass(&l, false);
        let chosen = s.album_mass(&l, true);
        assert!(all[0] > chosen[0]);
    }

    #[test]
    fn untrusted_clock_plays_get_a_nominal_age_and_no_last_play() {
        let mut e = full(1, 0);
        e.time = 12; // the clock had reset to 1970
        e.clock_untrusted = true;
        let s = scores(vec![e]);
        assert!((s.tracks[0].act - 30f32.powf(-0.5)).abs() < 1e-4);
        assert_eq!(s.tracks[0].last_play, 0);
        assert_eq!(s.tracks[0].exposures, 1);
    }

    #[test]
    fn events_after_now_and_unknown_tracks_are_skipped() {
        let mut future = full(1, 0);
        future.time = NOW + 3 * D;
        let s = scores(vec![future, full(999, 3)]);
        assert_eq!(s.positive_plays, 0);
        assert!(s.tracks.iter().all(|t| t.exposures == 0));
    }

    #[test]
    fn last_play_tracks_the_latest_exposure() {
        let s = scores(vec![full(1, 9), skip(1, 2), full(1, 5)]);
        assert_eq!(s.tracks[0].last_play, NOW - 2 * D);
        assert!((s.days_since_play(0).unwrap() - 2.0).abs() < 1e-4);
    }

    #[test]
    fn a_song_flicked_past_is_as_fresh_as_before_and_a_little_less_liked() {
        let mut flick = skip(1, 0);
        flick.listened_s = 1;
        let s = scores(vec![full(1, 9), flick]);
        assert_eq!(s.tracks[0].last_play, NOW - 9 * D, "heard nine days ago");
        assert_eq!((s.tracks[0].exposures, s.tracks[0].skims), (1, 1));
        let without = scores(vec![full(1, 9)]);
        assert!(s.q(&lib(), 0) < without.q(&lib(), 0));
    }
}
