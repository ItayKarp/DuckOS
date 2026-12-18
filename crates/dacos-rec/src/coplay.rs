//! Which artists are played together.
//!
//! Tags are the only thing v0's similarity can read from a library, and a
//! library built from a streaming history has none. What such a library does
//! have is the listening itself: artists that keep turning up in the same
//! sitting belong to the same taste, whatever they are tagged.
//!
//! One pass over the event log cuts it into **sessions** (a gap of half an
//! hour ends one) and counts, for each pair of artists, the sessions that
//! held both. The similarity of two artists is how far that count is above
//! what chance alone would give, as a share of how far it could be:
//!
//! ```text
//! chance    = n_a·n_b / N
//! sim(a, b) = max(0, both − chance) / (√(n_a·n_b) − chance + shrink)
//! ```
//!
//! where `n_a` is the number of sessions with artist `a` and `N` the number
//! of sessions. It is 0 for two artists who meet only as often as chance
//! would have it, so an artist who is in every session is related to no one
//! in particular, and it approaches 1 for two who are always heard together.
//! `shrink` keeps two artists seen once, together, from looking inseparable.
//!
//! Counted at artist level, not album level as first planned
//! (docs/recommendation-engine.md §3.5): one listener's album pairs are too
//! sparse, and two albums by one artist are already close. Only the most
//! active artists are tracked, which bounds the table to a few hundred
//! kilobytes on the player.

use dacos_events::{Context, Event, Kind};

use crate::library::Library;
use crate::scores::Scores;

#[derive(Debug, Clone, PartialEq)]
pub struct CoPlayParams {
    /// Only the artists with the most activation are tracked. The table needs
    /// two bytes per pair: 512 artists is about 260 KB.
    pub max_artists: usize,
    /// Silence longer than this, between the end of one play and the start of
    /// the next, ends a session.
    pub session_gap_s: u32,
    /// A session is closed once it holds this many tracked artists, so one
    /// very long shuffle does not tie everything to everything.
    pub max_session_artists: usize,
    /// A play counts if this much of it was heard …
    pub min_listened_s: u16,
    /// … or this share of the track.
    pub min_fraction: f32,
    /// Added to the denominator: pulls thin evidence towards zero.
    pub shrink: f32,
    /// An artist needs this many sessions before saying anything.
    pub min_sessions: u32,
    /// At this many sessions (geometric mean of the two artists) the evidence
    /// counts in full; below it, in proportion.
    pub full_confidence_sessions: f32,
}

impl Default for CoPlayParams {
    fn default() -> Self {
        CoPlayParams {
            max_artists: 512,
            session_gap_s: 30 * 60,
            max_session_artists: 32,
            min_listened_s: 30,
            min_fraction: 0.5,
            shrink: 3.0,
            min_sessions: 2,
            full_confidence_sessions: 8.0,
        }
    }
}

const UNTRACKED: u16 = u16::MAX;
/// A play dated this far before the previous one means the clock was reset,
/// not that two sources overlap by a few minutes.
const CLOCK_JUMP_S: u32 = 12 * 3600;

/// Session counts for the tracked artists and for every pair of them.
#[derive(Debug, Clone)]
pub struct CoPlay {
    /// Artist index → row in the table, or [`UNTRACKED`].
    slot_of: Vec<u16>,
    /// Sessions each tracked artist appeared in.
    sessions_with: Vec<u32>,
    /// Sessions each pair appeared in together: the strict upper triangle, row by row.
    together: Vec<u16>,
    /// Sessions with at least one counted play, tracked artist or not.
    sessions: u32,
    shrink: f32,
    min_sessions: u32,
    full_confidence_sessions: f32,
}

impl CoPlay {
    /// No evidence about anyone.
    pub fn none(lib: &Library) -> CoPlay {
        CoPlay {
            slot_of: vec![UNTRACKED; lib.artists().len()],
            sessions_with: Vec::new(),
            together: Vec::new(),
            sessions: 0,
            shrink: 0.0,
            min_sessions: u32::MAX,
            full_confidence_sessions: 1.0,
        }
    }

    /// Scans `events` (in log order) up to the instant `scores` was computed for.
    ///
    /// Which plays count:
    /// * heard for at least [`CoPlayParams::min_listened_s`] or half the track, so not an early skip;
    /// * of a track in the library;
    /// * chosen by the listener. On the player, plays from a Daily Mix, a
    ///   radio, Discover or whole-library shuffle are left out: the
    ///   recommender put those artists side by side, and counting them would
    ///   let it confirm its own grouping. Imported history is counted whatever
    ///   its context, since it is all there is and the recommender had no hand in it.
    pub fn compute(
        lib: &Library,
        scores: &Scores,
        events: impl IntoIterator<Item = Event>,
        params: &CoPlayParams,
    ) -> CoPlay {
        // Track the most active artists; ties go to the lower index.
        let mut ranked: Vec<usize> = (0..lib.artists().len())
            .filter(|&a| scores.artist_act.get(a).is_some_and(|&act| act > 0.0))
            .collect();
        ranked.sort_by(|&a, &b| {
            scores.artist_act[b]
                .total_cmp(&scores.artist_act[a])
                .then(a.cmp(&b))
        });
        ranked.truncate(params.max_artists.min(usize::from(UNTRACKED)));
        let n = ranked.len();
        let mut slot_of = vec![UNTRACKED; lib.artists().len()];
        for (slot, &artist) in ranked.iter().enumerate() {
            slot_of[artist] = slot as u16;
        }

        let mut out = CoPlay {
            slot_of,
            sessions_with: vec![0; n],
            together: vec![0; n * n.saturating_sub(1) / 2],
            sessions: 0,
            shrink: params.shrink,
            min_sessions: params.min_sessions,
            full_confidence_sessions: params.full_confidence_sessions.max(1.0),
        };

        // The session being read: its tracked artists, and whether anything counted.
        let mut present: Vec<u16> = Vec::with_capacity(params.max_session_artists);
        let mut open = false;
        let mut ends_at = 0u32;
        for e in events {
            if e.time > scores.now || !e.kind.is_play() || e.kind == Kind::Failed {
                continue;
            }
            // Silence starts a new session, and so does a clock that jumped far
            // back. Every play moves the clock, counted or not: a run of skips
            // is still part of the sitting.
            let silence = e.time > ends_at.saturating_add(params.session_gap_s);
            let clock_went_back = e.time.saturating_add(CLOCK_JUMP_S) < ends_at;
            if open && (silence || clock_went_back) {
                out.close(&mut present);
                open = false;
            }
            ends_at = e.time.saturating_add(u32::from(e.listened_s));

            let heard_enough = e.listened_s >= params.min_listened_s
                || (e.duration_s > 0 && e.fraction() >= params.min_fraction);
            let own_choice = e.imported
                || !matches!(
                    e.context,
                    Context::Mix | Context::Radio | Context::Discover | Context::ShuffleAll
                );
            let Some(track) = lib.track_ix(e.subject) else {
                continue;
            };
            if !heard_enough || !own_choice {
                continue;
            }
            open = true;
            let slot = out.slot_of[lib.artist_of(track)];
            if slot != UNTRACKED && !present.contains(&slot) {
                present.push(slot);
                if present.len() >= params.max_session_artists {
                    out.close(&mut present);
                    open = false;
                }
            }
        }
        if open {
            out.close(&mut present);
        }
        out
    }

    /// Counts one finished session and empties `present`.
    fn close(&mut self, present: &mut Vec<u16>) {
        self.sessions += 1;
        for (i, &a) in present.iter().enumerate() {
            self.sessions_with[usize::from(a)] += 1;
            for &b in &present[i + 1..] {
                let at = self.pair(usize::from(a), usize::from(b));
                self.together[at] = self.together[at].saturating_add(1);
            }
        }
        present.clear();
    }

    /// Position of the pair in `together`. `a != b`.
    fn pair(&self, a: usize, b: usize) -> usize {
        let (lo, hi) = if a < b { (a, b) } else { (b, a) };
        let n = self.sessions_with.len();
        lo * (2 * n - lo - 1) / 2 + (hi - lo - 1)
    }

    /// Number of sessions found.
    pub fn sessions(&self) -> u32 {
        self.sessions
    }

    /// Number of artists with enough sessions to say something.
    pub fn informed_artists(&self) -> usize {
        self.sessions_with
            .iter()
            .filter(|&&n| n >= self.min_sessions)
            .count()
    }

    /// What the listening says about two artists (by artist index):
    /// `(similarity, confidence)`, both in 0..=1.
    ///
    /// `None` when there is nothing to go on: the same artist twice, or an
    /// artist that is not tracked or has too few sessions. A similarity of 0
    /// with high confidence is evidence too: two artists heard often and
    /// never in the same sitting.
    pub fn artists(&self, a: usize, b: usize) -> Option<(f32, f32)> {
        if a == b {
            return None;
        }
        let (sa, sb) = (*self.slot_of.get(a)?, *self.slot_of.get(b)?);
        if sa == UNTRACKED || sb == UNTRACKED {
            return None;
        }
        let (na, nb) = (
            self.sessions_with[usize::from(sa)],
            self.sessions_with[usize::from(sb)],
        );
        if na < self.min_sessions || nb < self.min_sessions {
            return None;
        }
        let both = f32::from(self.together[self.pair(usize::from(sa), usize::from(sb))]);
        let (na, nb) = (na as f32, nb as f32);
        let by_chance = na * nb / self.sessions.max(1) as f32;
        let size = (na * nb).sqrt();
        // `size` is never below `by_chance`, because neither count exceeds `sessions`.
        let room = (size - by_chance).max(0.0) + self.shrink;
        let similarity = ((both - by_chance).max(0.0) / room).min(1.0);
        let confidence = (size / self.full_confidence_sessions).min(1.0);
        Some((similarity, confidence))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Track;
    use crate::scores::ScoreParams;

    const NOW: u32 = 1_800_000_000;
    const HOUR: u32 = 3600;

    /// `artists` artists with ten tracks each: track id = artist × 10 + 1..=10.
    fn lib(artists: u32) -> Library {
        Library::new(
            (0..artists * 10)
                .map(|i| Track {
                    id: i + 1,
                    artist: i / 10,
                    album: i / 10,
                    genres: [0; 3],
                    year: 0,
                    duration_s: 200,
                    added: 0,
                    hidden: false,
                })
                .collect(),
        )
    }

    fn play(artist: u32, time: u32) -> Event {
        Event::play(artist * 10 + 1 + time % 10, time, 200, 200, Kind::Finished)
    }

    /// One session per entry, a day apart: each lists the artists played, in order.
    fn sessions(list: &[&[u32]]) -> Vec<Event> {
        let mut events = Vec::new();
        for (n, artists) in list.iter().enumerate() {
            let start = NOW - (list.len() - n) as u32 * 24 * HOUR;
            for (k, &artist) in artists.iter().enumerate() {
                events.push(play(artist, start + k as u32 * 210));
            }
        }
        events
    }

    fn coplay(lib: &Library, events: &[Event], params: &CoPlayParams) -> CoPlay {
        let scores = Scores::compute(lib, events.iter().copied(), NOW, &ScoreParams::default());
        CoPlay::compute(lib, &scores, events.iter().copied(), params)
    }

    fn sim(c: &CoPlay, a: usize, b: usize) -> f32 {
        c.artists(a, b).map_or(-1.0, |(s, _)| s)
    }

    #[test]
    fn artists_played_in_the_same_sittings_are_alike_and_others_are_not() {
        let l = lib(4);
        // 0 and 1 always together, 2 and 3 always together, never across.
        let mut list: Vec<&[u32]> = Vec::new();
        for _ in 0..10 {
            list.push(&[0, 1, 0, 1]);
            list.push(&[2, 3, 3, 2]);
        }
        let c = coplay(&l, &sessions(&list), &CoPlayParams::default());
        assert_eq!(c.sessions(), 20);
        assert_eq!(c.informed_artists(), 4);
        let (together, confidence) = c.artists(0, 1).unwrap();
        // both = 10, chance = 10·10/20 = 5, size = 10: (10 − 5) / (10 − 5 + 3).
        assert!((together - 5.0 / 8.0).abs() < 1e-6, "{together}");
        assert_eq!(confidence, 1.0);
        assert_eq!(
            c.artists(0, 2),
            Some((0.0, 1.0)),
            "never together, and sure of it"
        );
        assert_eq!(c.artists(1, 0), c.artists(0, 1), "symmetric");
        assert_eq!(c.artists(0, 0), None);
    }

    #[test]
    fn an_artist_in_every_session_is_related_to_no_one_in_particular() {
        let l = lib(5);
        // Artist 0 is in every session; 1+2 and 3+4 alternate.
        let mut list: Vec<&[u32]> = Vec::new();
        for _ in 0..12 {
            list.push(&[0, 1, 2]);
            list.push(&[0, 3, 4]);
        }
        let c = coplay(&l, &sessions(&list), &CoPlayParams::default());
        assert_eq!(sim(&c, 0, 1), 0.0, "together only as often as chance");
        assert_eq!(sim(&c, 0, 3), 0.0);
        assert!(sim(&c, 1, 2) > 0.3);
        assert_eq!(sim(&c, 1, 3), 0.0);
    }

    #[test]
    fn thin_evidence_is_shrunk_and_marked_uncertain() {
        let l = lib(6);
        let mut list: Vec<&[u32]> = vec![&[0, 1], &[0, 1]];
        for _ in 0..20 {
            list.push(&[2, 3]);
            list.push(&[4, 5]);
        }
        let c = coplay(&l, &sessions(&list), &CoPlayParams::default());
        let (thin, thin_confidence) = c.artists(0, 1).unwrap();
        let (thick, thick_confidence) = c.artists(2, 3).unwrap();
        assert!(thin < thick, "{thin} against {thick}");
        assert!((thin_confidence - 2.0 / 8.0).abs() < 1e-6);
        assert_eq!(thick_confidence, 1.0);

        // One session each is not evidence at all.
        let c = coplay(
            &l,
            &sessions(&[&[0, 1], &[2, 3], &[2, 3]]),
            &CoPlayParams::default(),
        );
        assert_eq!(c.artists(0, 1), None);
        assert!(c.artists(2, 3).is_some());
        assert_eq!(c.artists(0, 2), None);
    }

    #[test]
    fn half_an_hour_of_silence_ends_a_session() {
        let l = lib(3);
        let params = CoPlayParams::default();
        let gap = |seconds: u32| {
            let mut events = Vec::new();
            for day in 1..=6u32 {
                let start = NOW - day * 24 * HOUR;
                events.push(play(0, start));
                // The first play lasts 200 s; the second starts `seconds` after it ends.
                events.push(play(1, start + 200 + seconds));
                // Someone else, at another time of day.
                events.push(play(2, start + 10 * HOUR));
            }
            events.sort_by_key(|e| e.time);
            coplay(&l, &events, &params)
        };
        let close = gap(29 * 60);
        assert_eq!(close.sessions(), 12);
        assert!(sim(&close, 0, 1) > 0.0);
        let apart = gap(31 * 60);
        assert_eq!(apart.sessions(), 18);
        assert_eq!(sim(&apart, 0, 1), 0.0);
    }

    #[test]
    fn overlapping_sources_stay_one_session_and_a_reset_clock_starts_another() {
        let l = lib(3);
        let mut events = Vec::new();
        for day in 1..=6u32 {
            let start = NOW - day * 24 * HOUR;
            events.push(play(0, start));
            // Dated a minute before the previous play ended: two sources merged.
            events.push(play(1, start + 140));
            events.push(play(2, start + 10 * HOUR));
        }
        let c = coplay(&l, &events, &CoPlayParams::default());
        assert_eq!(c.sessions(), 12);
        assert!(sim(&c, 0, 1) > 0.0);

        // The same listening logged with a clock that fell back a year each time.
        let mut reset = Vec::new();
        for day in 1..=6u32 {
            reset.push(play(0, NOW - day * 24 * HOUR));
            reset.push(play(1, NOW - (400 + day) * 24 * HOUR));
        }
        let c = coplay(&l, &reset, &CoPlayParams::default());
        assert_eq!(c.sessions(), 12, "each play is its own sitting");
        assert_eq!(sim(&c, 0, 1), 0.0);
    }

    #[test]
    fn skips_and_the_recommenders_own_mixes_do_not_count() {
        let l = lib(4);
        let mut list: Vec<&[u32]> = Vec::new();
        for _ in 0..10 {
            list.push(&[0, 1]);
            list.push(&[2, 3]);
        }
        let base = sessions(&list);
        let params = CoPlayParams::default();

        // Artist 1 is always skipped after a few seconds.
        let mut skipped = base.clone();
        for e in skipped.iter_mut().filter(|e| (e.subject - 1) / 10 == 1) {
            e.kind = Kind::Skipped;
            e.listened_s = 6;
        }
        let c = coplay(&l, &skipped, &params);
        assert_eq!(c.artists(0, 1), None, "artist 1 was never really heard");
        assert!(sim(&c, 2, 3) > 0.0);

        // Played from a Daily Mix on the player: the pairing was not the listener's.
        let mut from_mix = base.clone();
        for e in &mut from_mix {
            e.context = Context::Mix;
        }
        let c = coplay(&l, &from_mix, &params);
        assert_eq!(c.sessions(), 0);
        assert_eq!(c.artists(2, 3), None);

        // The same plays imported from another service are all there is, and count.
        for e in &mut from_mix {
            e.context = Context::ShuffleAll;
            e.imported = true;
        }
        let c = coplay(&l, &from_mix, &params);
        assert_eq!(c.sessions(), 20);
        assert!(sim(&c, 2, 3) > 0.0);

        // An album chosen on the player counts.
        let mut chosen = base;
        for e in &mut chosen {
            e.context = Context::Album;
        }
        assert!(sim(&coplay(&l, &chosen, &params), 0, 1) > 0.0);
    }

    #[test]
    fn nothing_after_the_scoring_instant_is_read() {
        let l = lib(2);
        let mut events = sessions(&[&[0], &[1], &[0], &[1], &[0], &[1]]);
        // Later, they are played together a lot.
        for day in 1..=10u32 {
            events.push(play(0, NOW + day * 24 * HOUR));
            events.push(play(1, NOW + day * 24 * HOUR + 210));
        }
        let c = coplay(&l, &events, &CoPlayParams::default());
        assert_eq!(c.sessions(), 6);
        assert_eq!(sim(&c, 0, 1), 0.0);
    }

    #[test]
    fn only_the_most_active_artists_are_tracked() {
        let l = lib(6);
        // Artists 0..4 are played daily; artist 5 only once, long ago.
        let mut list: Vec<&[u32]> = vec![&[5, 0]];
        for _ in 0..10 {
            list.push(&[0, 1, 2, 3, 4]);
        }
        let params = CoPlayParams {
            max_artists: 3,
            ..CoPlayParams::default()
        };
        let c = coplay(&l, &sessions(&list), &params);
        let tracked: Vec<usize> = (0..6).filter(|&a| c.slot_of[a] != UNTRACKED).collect();
        assert_eq!(tracked.len(), 3);
        assert!(!tracked.contains(&5));
        assert_eq!(c.together.len(), 3, "three pairs for three artists");
        assert_eq!(c.artists(tracked[0], 5), None);
    }

    #[test]
    fn a_very_long_session_is_cut_into_pieces() {
        let l = lib(40);
        // One sitting through forty artists, three days running.
        let all: Vec<u32> = (0..40).collect();
        let c = coplay(&l, &sessions(&[&all, &all, &all]), &CoPlayParams::default());
        assert_eq!(
            c.sessions(),
            6,
            "each sitting is closed at 32 artists and goes on"
        );
        assert!(sim(&c, 0, 31) > 0.0);
        assert_eq!(
            sim(&c, 0, 39),
            0.0,
            "the two ends of the sitting are not tied"
        );
    }

    #[test]
    fn no_evidence_is_safe_to_ask() {
        let l = lib(3);
        let none = CoPlay::none(&l);
        assert_eq!(none.artists(0, 1), None);
        assert_eq!(
            none.artists(0, 99),
            None,
            "an index out of range is not a panic"
        );
        assert_eq!(none.informed_artists(), 0);
        let empty = coplay(&l, &[], &CoPlayParams::default());
        assert_eq!(empty.sessions(), 0);
        assert_eq!(empty.artists(0, 1), None);
        let _ = CoPlay::compute(
            &Library::new(Vec::new()),
            &Scores::compute(&Library::new(Vec::new()), [], NOW, &ScoreParams::default()),
            [],
            &CoPlayParams::default(),
        );
    }
}
