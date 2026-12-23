//! Turning one play record into evidence.
//!
//! A play is positive (the track was heard), negative (it was rejected early)
//! or neutral (it says nothing). How much a skip counts depends on what was
//! going on around it, so the classifier looks two plays back and two ahead.
//! All weights are starting values to be tuned in replay
//! (docs/recommendation-engine.md §3.1).

use std::collections::VecDeque;

use dacos_events::{Context, Event, Kind};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    /// Heard, with this weight (already scaled by intent and import).
    Positive(f32),
    /// Rejected early, with this weight.
    Negative(f32),
    /// No evidence either way.
    Neutral,
}

/// The evidence one play contributes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reward {
    pub outcome: Outcome,
    /// The user chose this track, album or search result themselves. Plays the
    /// recommender caused (auto-advance inside a mix, radio or shuffle) are not
    /// intentional and must not inflate their own cluster.
    pub intentional: bool,
    /// The play says something about whether the track gets finished. False
    /// for scrobbles: a scrobble exists only because the track was heard, so
    /// it cannot count as evidence that the track is not skipped.
    pub judged: bool,
    /// Skipped while flicking through songs: at once, or in a run of quick
    /// skips. The song was passed on the way to another and not heard, so it
    /// is as fresh as it was before.
    pub skimmed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RewardParams {
    /// Heard at least this fraction: completed.
    pub complete_fraction: f32,
    /// Or heard at least this many seconds: completed, however long the track.
    pub complete_secs: u16,
    /// Heard at least this fraction (but not completed): partial.
    pub partial_fraction: f32,
    pub partial_weight: f32,
    /// A skip only counts as rejection if it came before this many seconds.
    pub early_skip_secs: u16,
    /// Skips faster than this are "flicking through".
    pub flick_secs: u16,
    pub flick_weight: f32,
    /// This many consecutive early skips …
    pub streak_len: usize,
    /// … within this many seconds form a streak.
    pub streak_window_s: u32,
    pub streak_weight: f32,
    /// Skip caused by the user picking something else.
    pub replaced_weight: f32,
    /// Skip during whole-library shuffle.
    pub shuffle_weight: f32,
    /// Multiplier on plays the user did not choose (auto-advance in a mix, radio, shuffle).
    pub passive_multiplier: f32,
    /// Multiplier on history imported from another service.
    pub imported_multiplier: f32,
}

impl Default for RewardParams {
    fn default() -> Self {
        RewardParams {
            complete_fraction: 0.8,
            complete_secs: 240,
            partial_fraction: 0.3,
            partial_weight: 0.3,
            early_skip_secs: 30,
            flick_secs: 2,
            flick_weight: 0.1,
            streak_len: 3,
            streak_window_s: 60,
            streak_weight: 0.3,
            replaced_weight: 0.3,
            shuffle_weight: 0.5,
            passive_multiplier: 0.5,
            imported_multiplier: 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Base {
    Complete,
    Partial,
    EarlySkip,
    Neutral,
}

fn base(e: &Event, p: &RewardParams) -> Base {
    if !e.kind.is_play() || matches!(e.kind, Kind::Failed | Kind::Unknown(_)) {
        return Base::Neutral;
    }
    if e.kind == Kind::Scrobbled {
        // Heard, by definition; how much of it is not recorded.
        return Base::Complete;
    }
    let r = e.fraction();
    if e.listened_s >= p.complete_secs || (e.duration_s > 0 && r >= p.complete_fraction) {
        Base::Complete
    } else if e.duration_s > 0 && r >= p.partial_fraction {
        Base::Partial
    } else if matches!(e.kind, Kind::Skipped | Kind::Replaced) && e.listened_s < p.early_skip_secs {
        // Stopped (pause, power off, end of session) is censored, not a skip.
        Base::EarlySkip
    } else {
        Base::Neutral
    }
}

/// True if the user chose this play themselves.
pub fn is_intentional(e: &Event) -> bool {
    e.user_started
        || !matches!(
            e.context,
            Context::Mix | Context::Radio | Context::ShuffleAll
        )
}

/// Classifies plays in log order.
///
/// Feed it every play record with [`push`](Self::push); it calls `emit` for
/// each record once the two following plays are known. Call
/// [`finish`](Self::finish) to flush the last records.
#[derive(Debug)]
pub struct Classifier {
    params: RewardParams,
    /// Up to two already-emitted predecessors, then the records still waiting.
    window: VecDeque<Event>,
    /// How many records at the front of `window` have been emitted.
    emitted: usize,
}

const LOOK: usize = 2;

impl Classifier {
    pub fn new(params: RewardParams) -> Classifier {
        Classifier {
            params,
            window: VecDeque::with_capacity(2 * LOOK + 2),
            emitted: 0,
        }
    }

    pub fn push(&mut self, e: Event, emit: &mut impl FnMut(&Event, Reward)) {
        self.window.push_back(e);
        while self.window.len() - self.emitted > LOOK {
            self.emit_next(emit);
        }
    }

    pub fn finish(&mut self, emit: &mut impl FnMut(&Event, Reward)) {
        while self.emitted < self.window.len() {
            self.emit_next(emit);
        }
        self.window.clear();
        self.emitted = 0;
    }

    fn emit_next(&mut self, emit: &mut impl FnMut(&Event, Reward)) {
        let i = self.emitted;
        let reward = self.classify(i);
        emit(&self.window[i], reward);
        self.emitted += 1;
        if self.emitted > LOOK {
            self.window.pop_front();
            self.emitted -= 1;
        }
    }

    fn classify(&self, i: usize) -> Reward {
        let p = &self.params;
        let e = &self.window[i];
        let intentional = is_intentional(e);
        let mut scale = if intentional {
            1.0
        } else {
            p.passive_multiplier
        };
        if e.imported {
            scale *= p.imported_multiplier;
        }
        let mut skimmed = false;
        let outcome = match base(e, p) {
            Base::Complete => Outcome::Positive(scale),
            Base::Partial => Outcome::Positive(p.partial_weight * scale),
            Base::Neutral => Outcome::Neutral,
            Base::EarlySkip => {
                let mut c = 1.0f32;
                if e.listened_s < p.flick_secs {
                    c = c.min(p.flick_weight);
                    skimmed = true;
                }
                if self.in_streak(i) {
                    c = c.min(p.streak_weight);
                    skimmed = true;
                }
                if e.kind == Kind::Replaced {
                    c = c.min(p.replaced_weight);
                }
                if e.context == Context::ShuffleAll {
                    c = c.min(p.shuffle_weight);
                }
                if e.imported {
                    // A skip inside another service's playlist is weak evidence here.
                    c *= p.imported_multiplier;
                }
                Outcome::Negative(c)
            }
        };
        Reward {
            outcome,
            intentional,
            judged: e.kind != Kind::Scrobbled,
            skimmed,
        }
    }

    /// True if `i` sits in a run of `streak_len` consecutive early skips whose
    /// start times span at most `streak_window_s`.
    fn in_streak(&self, i: usize) -> bool {
        let p = &self.params;
        let n = p.streak_len;
        if n < 2 {
            return true;
        }
        let first_start = i.saturating_sub(n - 1);
        (first_start..=i).any(|start| {
            let end = start + n;
            if end > self.window.len() {
                return false;
            }
            let run = self.window.range(start..end);
            let mut lo = u32::MAX;
            let mut hi = 0u32;
            for e in run {
                if base(e, p) != Base::EarlySkip {
                    return false;
                }
                lo = lo.min(e.time);
                hi = hi.max(e.time);
            }
            hi - lo <= p.streak_window_s
        })
    }
}

/// Classifies a whole slice of play records. Convenient for tests and tools.
pub fn classify_all(events: &[Event], params: &RewardParams) -> Vec<Reward> {
    let mut out = Vec::with_capacity(events.len());
    let mut c = Classifier::new(params.clone());
    let mut emit = |_: &Event, r: Reward| out.push(r);
    for e in events {
        c.push(*e, &mut emit);
    }
    c.finish(&mut emit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(time: u32, listened: u16, duration: u16, kind: Kind) -> Event {
        let mut e = Event::play(1, time, listened, duration, kind);
        e.context = Context::Album;
        e
    }

    fn one(e: Event) -> Reward {
        classify_all(&[e], &RewardParams::default())[0]
    }

    #[test]
    fn completed_partial_neutral_and_skip() {
        assert_eq!(
            one(play(0, 200, 240, Kind::Finished)).outcome,
            Outcome::Positive(1.0)
        );
        // A skip at 90% is still a completion.
        assert_eq!(
            one(play(0, 220, 240, Kind::Skipped)).outcome,
            Outcome::Positive(1.0)
        );
        // Four minutes of a twenty-minute piece counts as heard.
        assert_eq!(
            one(play(0, 240, 1200, Kind::Skipped)).outcome,
            Outcome::Positive(1.0)
        );
        assert_eq!(
            one(play(0, 100, 240, Kind::Skipped)).outcome,
            Outcome::Positive(0.3)
        );
        // 60 s of a long track, then skipped: neither heard nor rejected early.
        assert_eq!(
            one(play(0, 60, 600, Kind::Skipped)).outcome,
            Outcome::Neutral
        );
        assert_eq!(
            one(play(0, 10, 240, Kind::Skipped)).outcome,
            Outcome::Negative(1.0)
        );
    }

    #[test]
    fn stopping_is_censored_not_a_skip() {
        assert_eq!(
            one(play(0, 10, 240, Kind::Stopped)).outcome,
            Outcome::Neutral
        );
        assert_eq!(
            one(play(0, 10, 240, Kind::Failed)).outcome,
            Outcome::Neutral
        );
        assert_eq!(
            one(play(0, 10, 240, Kind::Unknown(9))).outcome,
            Outcome::Neutral
        );
    }

    #[test]
    fn a_scrobble_is_heard_but_says_nothing_about_finishing() {
        // Scrobbles carry no listening time; even with none recorded they count as heard.
        let mut e = play(0, 0, 0, Kind::Scrobbled);
        e.imported = true;
        let r = one(e);
        assert_eq!(r.outcome, Outcome::Positive(0.5));
        assert!(!r.judged);
        assert!(one(play(0, 240, 240, Kind::Finished)).judged);
        assert!(one(play(0, 10, 240, Kind::Skipped)).judged);
    }

    #[test]
    fn feedback_records_are_neutral() {
        assert_eq!(
            one(Event::feedback(1, 0, Kind::Like)).outcome,
            Outcome::Neutral
        );
    }

    #[test]
    fn skip_context_lowers_the_weight() {
        assert_eq!(
            one(play(0, 1, 240, Kind::Skipped)).outcome,
            Outcome::Negative(0.1)
        );
        assert_eq!(
            one(play(0, 10, 240, Kind::Replaced)).outcome,
            Outcome::Negative(0.3)
        );
        let mut shuffled = play(0, 10, 240, Kind::Skipped);
        shuffled.context = Context::ShuffleAll;
        shuffled.user_started = true;
        assert_eq!(one(shuffled).outcome, Outcome::Negative(0.5));
    }

    #[test]
    fn three_quick_skips_form_a_streak_but_spread_out_skips_do_not() {
        let p = RewardParams::default();
        let quick: Vec<Event> = (0..4)
            .map(|i| play(i * 12, 10, 240, Kind::Skipped))
            .collect();
        for r in classify_all(&quick, &p) {
            assert_eq!(r.outcome, Outcome::Negative(0.3));
        }
        let slow: Vec<Event> = (0..4)
            .map(|i| play(i * 300, 10, 240, Kind::Skipped))
            .collect();
        for r in classify_all(&slow, &p) {
            assert_eq!(r.outcome, Outcome::Negative(1.0));
        }
        // Two skips, then a full listen: no streak.
        let broken = [
            play(0, 10, 240, Kind::Skipped),
            play(12, 10, 240, Kind::Skipped),
            play(24, 240, 240, Kind::Finished),
        ];
        let got = classify_all(&broken, &p);
        assert_eq!(got[0].outcome, Outcome::Negative(1.0));
        assert_eq!(got[1].outcome, Outcome::Negative(1.0));
        assert_eq!(got[2].outcome, Outcome::Positive(1.0));
    }

    #[test]
    fn songs_flicked_past_are_told_from_songs_turned_down() {
        assert!(one(play(0, 1, 240, Kind::Skipped)).skimmed, "at once");
        assert!(!one(play(0, 10, 240, Kind::Skipped)).skimmed);
        assert!(!one(play(0, 240, 240, Kind::Finished)).skimmed);
        assert!(!one(play(0, 1, 240, Kind::Stopped)).skimmed, "not a skip");
        let p = RewardParams::default();
        let run: Vec<Event> = (0..3)
            .map(|i| play(i * 12, 10, 240, Kind::Skipped))
            .collect();
        assert!(classify_all(&run, &p).iter().all(|r| r.skimmed));
    }

    #[test]
    fn passive_and_imported_plays_count_less() {
        let mut in_mix = play(0, 240, 240, Kind::Finished);
        in_mix.context = Context::Mix;
        let r = one(in_mix);
        assert_eq!(r.outcome, Outcome::Positive(0.5));
        assert!(!r.intentional);

        in_mix.user_started = true;
        let r = one(in_mix);
        assert_eq!(r.outcome, Outcome::Positive(1.0));
        assert!(r.intentional);

        let mut imported = play(0, 240, 240, Kind::Finished);
        imported.imported = true;
        assert_eq!(one(imported).outcome, Outcome::Positive(0.5));

        let mut imported_skip = play(0, 10, 240, Kind::Skipped);
        imported_skip.imported = true;
        assert_eq!(one(imported_skip).outcome, Outcome::Negative(0.5));
    }
}
