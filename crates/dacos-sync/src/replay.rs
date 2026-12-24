//! Replaying the recommender against past listening.
//!
//! For a series of past dates, everything is fitted on the events before the
//! date, the mixes for that date are generated, and they are compared with
//! what was actually played in the days after.
//!
//! **What this can and cannot tell you** (docs/recommendation-engine.md §7.2).
//! The history was produced by other software choosing what came next, and a
//! track the listener never played afterwards was not necessarily unwanted:
//! it may never have been offered. So replay rewards imitating the past, and
//! tracks the listener has not heard can almost never score. Use it to catch
//! regressions, to compare against the baselines, to check the valuation
//! model and to measure stability. Do not tune the pool quotas on it.

use std::collections::VecDeque;

use dacos_events::Event;
use dacos_rec::mix::Pool;
use dacos_rec::reward::classify_all;
use dacos_rec::rng::{self, Rng};
use dacos_rec::{
    BlendedSimilarity, ClusterState, CoPlay, CoPlayParams, DailyParams, Kinds, Library,
    MetadataSimilarity, Mix, Outcome, ScoreParams, Scores, Similarity, TrackId, build_daily,
};

const DAY: u32 = 86_400;
/// How many of a slot's past mixes count as "recent" for the repeat limit.
const RECENT_MIXES: usize = 3;
const CALIBRATION_BINS: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct ReplayOptions {
    /// Number of evaluation dates.
    pub steps: usize,
    /// Days between evaluation dates.
    pub step_days: u32,
    /// Days after each date that count as "what was played next".
    pub horizon_days: u32,
    /// End of the replay (Unix seconds). Defaults to just after the last event.
    pub end: Option<u32>,
    /// Dates with fewer positive plays than this in their horizon are skipped.
    pub min_truth: usize,
    pub score: ScoreParams,
    pub daily: DailyParams,
}

impl Default for ReplayOptions {
    fn default() -> Self {
        ReplayOptions {
            steps: 52,
            step_days: 7,
            horizon_days: 7,
            end: None,
            min_truth: 5,
            score: ScoreParams::default(),
            daily: DailyParams::default(),
        }
    }
}

/// How well one ranked list predicted what was played. Means over the
/// evaluated dates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ListScore {
    /// Share of the tracks played next that the list contained.
    pub recall: f64,
    /// Share of the list that was played next.
    pub precision: f64,
    /// Like recall, but hits near the top of the list count more.
    pub ndcg: f64,
    /// The same at artist level, which is less sparse.
    pub artist_recall: f64,
    pub artist_ndcg: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Method {
    pub name: &'static str,
    pub score: ListScore,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CalibrationBin {
    /// Mean predicted chance of finishing.
    pub predicted: f64,
    /// Share that was in fact finished.
    pub observed: f64,
    pub count: usize,
}

/// How well valuation (`q`) predicted whether a track that *was* played got
/// finished. This needs no counterfactual, so it tests the skip model directly.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Calibration {
    pub samples: usize,
    /// Lower is better.
    pub log_loss: f64,
    /// Log-loss of always predicting the overall finish rate. `log_loss`
    /// should be below this for valuation to be worth having.
    pub constant_log_loss: f64,
    pub brier: f64,
    /// Samples grouped by predicted value, in five equal ranges.
    pub bins: Vec<CalibrationBin>,
}

/// Properties of the mixes themselves, needing no ground truth.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Structure {
    pub mixes: f64,
    pub mix_size: f64,
    /// Share of picks from each pool.
    pub familiar: f64,
    pub rediscover: f64,
    pub unheard: f64,
    pub filler: f64,
    /// Mean distance between two tracks of the same mix (1 − similarity).
    pub diversity: f64,
    /// Mean overlap (Jaccard) of a slot's artists from one date to the next.
    /// `None` if no slot survived two dates in a row.
    pub slot_stability: Option<f64>,
    /// Share of the library that appeared in at least one mix.
    pub coverage: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Replay {
    /// First and last evaluation date (Unix seconds).
    pub period: (u32, u32),
    /// Dates evaluated, and dates skipped for lack of listening afterwards.
    pub steps: usize,
    pub skipped: usize,
    /// Evaluated dates on which there was too little history for personal mixes.
    pub cold: usize,
    /// Mean length of the recommendation list, and of the "played next" set.
    pub list_len: f64,
    pub truth_len: f64,
    /// The mixes first, then the baselines.
    pub methods: Vec<Method>,
    pub calibration: Calibration,
    pub structure: Structure,
}

fn dcg_position(rank: usize) -> f64 {
    1.0 / ((rank + 2) as f64).log2()
}

/// Recall, precision and NDCG of a ranked list against a set given as a mask.
/// `k` is the list length the method was allowed; a shorter list is penalised.
fn rank_metrics(list: &[usize], truth: &[bool], truth_len: usize, k: usize) -> (f64, f64, f64) {
    if truth_len == 0 || k == 0 {
        return (0.0, 0.0, 0.0);
    }
    let mut hits = 0usize;
    let mut dcg = 0.0;
    for (rank, &item) in list.iter().enumerate() {
        if truth[item] {
            hits += 1;
            dcg += dcg_position(rank);
        }
    }
    let ideal: f64 = (0..truth_len.min(k)).map(dcg_position).sum();
    (
        hits as f64 / truth_len as f64,
        hits as f64 / k as f64,
        dcg / ideal,
    )
}

fn score_list(lib: &Library, list: &[usize], k: usize, truth: &Truth) -> ListScore {
    let (recall, precision, ndcg) = rank_metrics(list, &truth.tracks, truth.track_count, k);
    let mut seen = vec![false; lib.artists().len()];
    let artists: Vec<usize> = list
        .iter()
        .map(|&ix| lib.artist_of(ix))
        .filter(|&a| !std::mem::replace(&mut seen[a], true))
        .collect();
    let (artist_recall, _, artist_ndcg) =
        rank_metrics(&artists, &truth.artists, truth.artist_count, artists.len());
    ListScore {
        recall,
        precision,
        ndcg,
        artist_recall,
        artist_ndcg,
    }
}

struct Truth {
    tracks: Vec<bool>,
    track_count: usize,
    artists: Vec<bool>,
    artist_count: usize,
}

/// Position `i` of every mix, then position `i + 1`: one ranked list.
fn interleave(lib: &Library, mixes: &[Mix]) -> Vec<usize> {
    let longest = mixes.iter().map(|m| m.picks.len()).max().unwrap_or(0);
    let mut list = Vec::new();
    for position in 0..longest {
        for mix in mixes {
            if let Some(ix) = mix.picks.get(position).and_then(|p| lib.track_ix(p.track)) {
                list.push(ix);
            }
        }
    }
    list
}

/// The `k` best tracks by `key`, highest first, among those with a positive key.
fn top_by(candidates: &[usize], k: usize, key: impl Fn(usize) -> f64) -> Vec<usize> {
    let mut ranked: Vec<usize> = candidates
        .iter()
        .copied()
        .filter(|&ix| key(ix) > 0.0)
        .collect();
    ranked.sort_by(|&a, &b| key(b).total_cmp(&key(a)).then(a.cmp(&b)));
    ranked.truncate(k);
    ranked
}

fn jaccard(a: &[usize], b: &[usize]) -> f64 {
    let shared = a.iter().filter(|x| b.contains(x)).count();
    let union = a.len() + b.len() - shared;
    if union == 0 {
        0.0
    } else {
        shared as f64 / union as f64
    }
}

/// Runs the replay. `events` may be in any order.
pub fn replay(lib: &Library, events: &[Event], options: &ReplayOptions) -> Result<Replay, String> {
    let mut events: Vec<Event> = events
        .iter()
        .filter(|e| !e.clock_untrusted)
        .copied()
        .collect();
    events.sort_by_key(|e| e.time);
    let (Some(first), Some(last)) = (events.first(), events.last()) else {
        return Err("there are no events to replay".to_string());
    };
    if lib.is_empty() {
        return Err("the library is empty".to_string());
    }
    let step = options.step_days.max(1) * DAY;
    let horizon = options.horizon_days.max(1) * DAY;
    let end = options.end.unwrap_or(last.time.saturating_add(1));
    let dates: Vec<u32> = (0..options.steps)
        .rev()
        .filter_map(|back| end.checked_sub(horizon)?.checked_sub(back as u32 * step))
        .filter(|&date| date > first.time)
        .collect();
    if dates.is_empty() {
        return Err(format!(
            "the history is too short: it must cover more than {} days",
            options.horizon_days
        ));
    }

    // Diversity is always measured on tags alone, so the figure means the
    // same whatever the mixes were built with.
    let tag_sim = MetadataSimilarity::new(lib);
    let reward = &options.score.reward;
    let before = |time: u32| events.partition_point(|e| e.time < time);
    let visible: Vec<usize> = (0..lib.len()).collect();

    const NAMES: [&str; 5] = [
        "DACOS mixes",
        "Activation only",
        "Most recent",
        "Top played",
        "Random",
    ];
    let mut totals = [ListScore::default(); 5];
    let mut play_counts = vec![0.0f64; lib.len()];
    let mut counted_until = 0usize;

    let mut state: Option<ClusterState> = None;
    let mut recent: Vec<(u8, VecDeque<Vec<TrackId>>)> = Vec::new();
    let mut previous_artists: Vec<(u8, Vec<usize>)> = Vec::new();
    let mut ever_recommended = vec![false; lib.len()];

    let (mut steps, mut skipped, mut cold) = (0usize, 0usize, 0usize);
    let (mut list_len, mut truth_len) = (0.0f64, 0.0f64);
    let mut structure = Structure::default();
    let (mut stability_sum, mut stability_n) = (0.0f64, 0usize);
    let mut samples: Vec<(f64, bool)> = Vec::new();

    for &date in &dates {
        let train_end = before(date);
        let scores = Scores::compute(
            lib,
            events[..train_end].iter().copied(),
            date,
            &options.score,
        );

        // All-time positive play counts, kept up to date for the baseline.
        let new_plays: Vec<Event> = events[counted_until..train_end]
            .iter()
            .filter(|e| e.kind.is_play())
            .copied()
            .collect();
        for (e, r) in new_plays.iter().zip(classify_all(&new_plays, reward)) {
            if let (Outcome::Positive(_), Some(ix)) = (r.outcome, lib.track_ix(e.subject)) {
                play_counts[ix] += 1.0;
            }
        }
        counted_until = train_end;

        // Today's mixes, carrying yesterday's clusters and recent mixes along.
        let recent_flat: Vec<(u8, Vec<TrackId>)> = recent
            .iter()
            .map(|(slot, mixes)| (*slot, mixes.iter().flatten().copied().collect()))
            .collect();
        // Co-play is fitted on the past only, like the scores.
        let coplay = CoPlay::compute(
            lib,
            &scores,
            events[..train_end].iter().copied(),
            &CoPlayParams::default(),
        );
        let sim = BlendedSimilarity::new(lib, &coplay);
        let daily = build_daily(
            lib,
            &scores,
            &sim,
            &Kinds::none(),
            state.as_ref(),
            &recent_flat,
            date / DAY,
            &options.daily,
        );
        for mix in &daily.mixes {
            let tracks: Vec<TrackId> = mix.picks.iter().map(|p| p.track).collect();
            match recent.iter_mut().find(|(slot, _)| *slot == mix.slot) {
                Some((_, mixes)) => {
                    mixes.push_back(tracks);
                    if mixes.len() > RECENT_MIXES {
                        mixes.pop_front();
                    }
                }
                None => recent.push((mix.slot, VecDeque::from([tracks]))),
            }
        }
        let slot_artists: Vec<(u8, Vec<usize>)> = daily
            .mixes
            .iter()
            .map(|mix| {
                let mut artists: Vec<usize> = mix
                    .picks
                    .iter()
                    .filter_map(|p| lib.track_ix(p.track))
                    .map(|ix| lib.artist_of(ix))
                    .collect();
                artists.sort_unstable();
                artists.dedup();
                (mix.slot, artists)
            })
            .collect();
        for (slot, artists) in &slot_artists {
            if let Some((_, before)) = previous_artists.iter().find(|(s, _)| s == slot) {
                stability_sum += jaccard(artists, before);
                stability_n += 1;
            }
        }
        previous_artists = slot_artists;
        state = Some(daily.state.clone());

        // What was played in the days after.
        let window: Vec<Event> = events[train_end..before(date.saturating_add(horizon))]
            .iter()
            .filter(|e| e.kind.is_play())
            .copied()
            .collect();
        let mut truth = Truth {
            tracks: vec![false; lib.len()],
            track_count: 0,
            artists: vec![false; lib.artists().len()],
            artist_count: 0,
        };
        let mut step_samples = Vec::new();
        for (e, r) in window.iter().zip(classify_all(&window, reward)) {
            let Some(ix) = lib.track_ix(e.subject) else {
                continue;
            };
            let finished = match r.outcome {
                Outcome::Positive(_) => true,
                Outcome::Negative(_) => false,
                Outcome::Neutral => continue,
            };
            // A scrobble exists only because the track was heard, so it cannot
            // test a prediction about finishing.
            if r.judged {
                step_samples.push((f64::from(scores.q(lib, ix)), finished));
            }
            if finished && !std::mem::replace(&mut truth.tracks[ix], true) {
                truth.track_count += 1;
                if !std::mem::replace(&mut truth.artists[lib.artist_of(ix)], true) {
                    truth.artist_count += 1;
                }
            }
        }

        let mix_list = interleave(lib, &daily.mixes);
        let k = mix_list.len();
        if truth.track_count < options.min_truth || k == 0 {
            skipped += 1;
            continue;
        }
        steps += 1;
        cold += usize::from(daily.state.cold);
        list_len += k as f64;
        truth_len += truth.track_count as f64;
        samples.extend(step_samples);

        let eligible: Vec<usize> = visible
            .iter()
            .copied()
            .filter(|&ix| !scores.is_hidden(lib, ix))
            .collect();
        let mut shuffled = eligible.clone();
        Rng::new(rng::seed(date / DAY, 0xff, 0, 0x7a2d)).shuffle(&mut shuffled);
        shuffled.truncate(k);
        let lists = [
            mix_list,
            top_by(&eligible, k, |ix| f64::from(scores.tracks[ix].act)),
            top_by(&eligible, k, |ix| f64::from(scores.tracks[ix].last_play)),
            top_by(&eligible, k, |ix| play_counts[ix]),
            shuffled,
        ];
        for (total, list) in totals.iter_mut().zip(&lists) {
            let s = score_list(lib, list, k, &truth);
            total.recall += s.recall;
            total.precision += s.precision;
            total.ndcg += s.ndcg;
            total.artist_recall += s.artist_recall;
            total.artist_ndcg += s.artist_ndcg;
        }

        // Structure of the mixes.
        structure.mixes += daily.mixes.len() as f64;
        structure.mix_size += k as f64 / daily.mixes.len() as f64;
        let mut diversity = 0.0;
        for mix in &daily.mixes {
            let ixs: Vec<usize> = mix
                .picks
                .iter()
                .filter_map(|p| lib.track_ix(p.track))
                .collect();
            let (mut distance, mut pairs) = (0.0f64, 0usize);
            for (i, &a) in ixs.iter().enumerate() {
                ever_recommended[a] = true;
                for &b in &ixs[i + 1..] {
                    distance += 1.0 - f64::from(tag_sim.track(a, b));
                    pairs += 1;
                }
            }
            diversity += if pairs == 0 {
                0.0
            } else {
                distance / pairs as f64
            };
            for pick in &mix.picks {
                let share = 1.0 / k as f64;
                match pick.pool {
                    Pool::Familiar => structure.familiar += share,
                    Pool::Rediscover => structure.rediscover += share,
                    Pool::Unheard => structure.unheard += share,
                    Pool::Filler => structure.filler += share,
                }
            }
        }
        structure.diversity += diversity / daily.mixes.len() as f64;
    }

    if steps == 0 {
        return Err(format!(
            "no date had at least {} plays in the following {} days",
            options.min_truth, options.horizon_days
        ));
    }
    let n = steps as f64;
    let mean = |s: ListScore| ListScore {
        recall: s.recall / n,
        precision: s.precision / n,
        ndcg: s.ndcg / n,
        artist_recall: s.artist_recall / n,
        artist_ndcg: s.artist_ndcg / n,
    };
    structure = Structure {
        mixes: structure.mixes / n,
        mix_size: structure.mix_size / n,
        familiar: structure.familiar / n,
        rediscover: structure.rediscover / n,
        unheard: structure.unheard / n,
        filler: structure.filler / n,
        diversity: structure.diversity / n,
        slot_stability: (stability_n > 0).then(|| stability_sum / stability_n as f64),
        coverage: ever_recommended.iter().filter(|&&r| r).count() as f64 / lib.len() as f64,
    };

    Ok(Replay {
        period: (dates[0], *dates.last().expect("dates is not empty")),
        steps,
        skipped,
        cold,
        list_len: list_len / n,
        truth_len: truth_len / n,
        methods: NAMES
            .iter()
            .zip(totals)
            .map(|(&name, total)| Method {
                name,
                score: mean(total),
            })
            .collect(),
        calibration: calibrate(&samples),
        structure,
    })
}

fn log_loss(predicted: f64, outcome: bool) -> f64 {
    let p = predicted.clamp(1e-6, 1.0 - 1e-6);
    if outcome { -p.ln() } else { -(1.0 - p).ln() }
}

fn calibrate(samples: &[(f64, bool)]) -> Calibration {
    if samples.is_empty() {
        return Calibration::default();
    }
    let n = samples.len() as f64;
    let rate = samples.iter().filter(|s| s.1).count() as f64 / n;
    let mut bins = vec![(0.0f64, 0usize, 0usize); CALIBRATION_BINS];
    for &(p, outcome) in samples {
        let bin = ((p * CALIBRATION_BINS as f64) as usize).min(CALIBRATION_BINS - 1);
        bins[bin].0 += p;
        bins[bin].1 += usize::from(outcome);
        bins[bin].2 += 1;
    }
    Calibration {
        samples: samples.len(),
        log_loss: samples.iter().map(|&(p, o)| log_loss(p, o)).sum::<f64>() / n,
        constant_log_loss: samples.iter().map(|&(_, o)| log_loss(rate, o)).sum::<f64>() / n,
        brier: samples
            .iter()
            .map(|&(p, o)| (p - f64::from(u8::from(o))).powi(2))
            .sum::<f64>()
            / n,
        bins: bins
            .into_iter()
            .map(|(sum, hits, count)| CalibrationBin {
                predicted: if count == 0 { 0.0 } else { sum / count as f64 },
                observed: if count == 0 {
                    0.0
                } else {
                    hits as f64 / count as f64
                },
                count,
            })
            .collect(),
    }
}

impl Replay {
    /// The results as plain text tables.
    pub fn to_text(&self) -> String {
        use crate::timeutil::format_date;
        use std::fmt::Write;
        let mut out = String::new();
        let pct = |x: f64| format!("{:.1}%", x * 100.0);
        let _ = writeln!(
            out,
            "Replay from {} to {}: {} dates evaluated, {} skipped (too little listening afterwards)",
            format_date(i64::from(self.period.0)),
            format_date(i64::from(self.period.1)),
            self.steps,
            self.skipped
        );
        if self.cold > 0 {
            let _ = writeln!(
                out,
                "On {} of them there was too little history for personal mixes.",
                self.cold
            );
        }
        let _ = writeln!(
            out,
            "Each list had {:.0} tracks on average; {:.0} distinct tracks were played in the days after.\n",
            self.list_len, self.truth_len
        );

        let _ = writeln!(out, "What was played next (higher is better)");
        let _ = writeln!(
            out,
            "  {:<18}{:>9}{:>11}{:>8}{:>15}{:>13}",
            "", "recall", "precision", "NDCG", "artist recall", "artist NDCG"
        );
        for m in &self.methods {
            let s = m.score;
            let _ = writeln!(
                out,
                "  {:<18}{:>9}{:>11}{:>8.3}{:>15}{:>13.3}",
                m.name,
                pct(s.recall),
                pct(s.precision),
                s.ndcg,
                pct(s.artist_recall),
                s.artist_ndcg
            );
        }
        let _ = writeln!(
            out,
            "  The baselines are not held to the mixes' rules (artist caps, resting just-played\n  \
             tracks, the unheard quota), so matching them is not the goal; falling far below\n  \
             \"Activation only\" would be a warning."
        );

        let c = &self.calibration;
        let _ = writeln!(
            out,
            "\nValuation: did tracks that were played get finished? ({} plays)",
            c.samples
        );
        if c.samples > 0 {
            let _ = writeln!(
                out,
                "  log-loss {:.3} (always guessing the average: {:.3}; lower is better), Brier {:.3}",
                c.log_loss, c.constant_log_loss, c.brier
            );
            let _ = writeln!(
                out,
                "  {:<14}{:>10}{:>10}{:>8}",
                "predicted", "mean", "finished", "plays"
            );
            for (i, bin) in c.bins.iter().enumerate().filter(|(_, b)| b.count > 0) {
                let range = format!(
                    "{}–{}%",
                    i * 100 / c.bins.len(),
                    (i + 1) * 100 / c.bins.len()
                );
                let _ = writeln!(
                    out,
                    "  {:<14}{:>10}{:>10}{:>8}",
                    range,
                    pct(bin.predicted),
                    pct(bin.observed),
                    bin.count
                );
            }
        }

        let s = &self.structure;
        let _ = writeln!(out, "\nThe mixes themselves");
        let _ = writeln!(
            out,
            "  {:.1} mixes per date, {:.0} tracks each",
            s.mixes, s.mix_size
        );
        let _ = writeln!(
            out,
            "  pools: {} familiar, {} rediscover, {} unheard, {} filler",
            pct(s.familiar),
            pct(s.rediscover),
            pct(s.unheard),
            pct(s.filler)
        );
        let _ = writeln!(
            out,
            "  diversity inside a mix: {:.2} (0 = all one album, 1 = nothing in common)",
            s.diversity
        );
        match s.slot_stability {
            Some(j) => {
                let _ = writeln!(
                    out,
                    "  a slot keeps {} of its artists from one date to the next",
                    pct(j)
                );
            }
            None => {
                let _ = writeln!(out, "  slot stability: not enough consecutive dates");
            }
        }
        let _ = writeln!(
            out,
            "  {} of the library appeared in at least one mix",
            pct(s.coverage)
        );
        out
    }

    /// The results as JSON, for keeping and comparing runs.
    pub fn to_json(&self) -> serde_json::Value {
        let s = &self.structure;
        serde_json::json!({
            "period": { "first": self.period.0, "last": self.period.1 },
            "steps": self.steps,
            "skipped": self.skipped,
            "cold": self.cold,
            "list_len": self.list_len,
            "truth_len": self.truth_len,
            "methods": self.methods.iter().map(|m| serde_json::json!({
                "name": m.name,
                "recall": m.score.recall,
                "precision": m.score.precision,
                "ndcg": m.score.ndcg,
                "artist_recall": m.score.artist_recall,
                "artist_ndcg": m.score.artist_ndcg,
            })).collect::<Vec<_>>(),
            "calibration": {
                "samples": self.calibration.samples,
                "log_loss": self.calibration.log_loss,
                "constant_log_loss": self.calibration.constant_log_loss,
                "brier": self.calibration.brier,
                "bins": self.calibration.bins.iter().map(|b| serde_json::json!({
                    "predicted": b.predicted, "observed": b.observed, "count": b.count,
                })).collect::<Vec<_>>(),
            },
            "structure": {
                "mixes": s.mixes, "mix_size": s.mix_size,
                "familiar": s.familiar, "rediscover": s.rediscover, "unheard": s.unheard, "filler": s.filler,
                "diversity": s.diversity, "slot_stability": s.slot_stability, "coverage": s.coverage,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_metrics_on_a_known_list() {
        // Truth = {0, 2, 5}; the list finds 0 at rank 0 and 2 at rank 2.
        let truth = [true, false, true, false, false, true];
        let (recall, precision, ndcg) = rank_metrics(&[0, 1, 2, 3], &truth, 3, 4);
        assert!((recall - 2.0 / 3.0).abs() < 1e-9);
        assert!((precision - 0.5).abs() < 1e-9);
        let dcg = 1.0 + 0.5;
        let ideal = 1.0 + 1.0 / 3f64.log2() + 0.5;
        assert!((ndcg - dcg / ideal).abs() < 1e-9);
    }

    #[test]
    fn a_perfect_list_scores_one_and_a_short_list_is_penalised() {
        let truth = [true, true, false, false];
        assert_eq!(rank_metrics(&[0, 1], &truth, 2, 2), (1.0, 1.0, 1.0));
        // Allowed four, offered one: precision is out of four.
        let (recall, precision, _) = rank_metrics(&[0], &truth, 2, 4);
        assert_eq!((recall, precision), (0.5, 0.25));
        assert_eq!(rank_metrics(&[], &truth, 0, 4), (0.0, 0.0, 0.0));
    }

    #[test]
    fn calibration_of_perfect_and_useless_predictions() {
        let perfect: Vec<(f64, bool)> = (0..100)
            .map(|i| (if i % 2 == 0 { 0.99 } else { 0.01 }, i % 2 == 0))
            .collect();
        let c = calibrate(&perfect);
        assert!(c.log_loss < 0.02);
        assert!(
            (c.constant_log_loss - 2f64.ln()).abs() < 1e-6,
            "a coin flip"
        );
        assert!(c.log_loss < c.constant_log_loss);
        assert_eq!(c.bins[0].count + c.bins[4].count, 100);
        assert!(c.bins[4].observed > 0.99);

        let useless: Vec<(f64, bool)> = (0..100).map(|i| (0.9, i % 2 == 0)).collect();
        let c = calibrate(&useless);
        assert!(
            c.log_loss > c.constant_log_loss,
            "confidently wrong half the time"
        );
        assert_eq!(calibrate(&[]), Calibration::default());
    }

    #[test]
    fn jaccard_overlap() {
        assert_eq!(jaccard(&[1, 2, 3], &[2, 3, 4]), 0.5);
        assert_eq!(jaccard(&[], &[]), 0.0);
        assert_eq!(jaccard(&[1], &[1]), 1.0);
    }

    #[test]
    fn top_by_ranks_and_drops_zero() {
        let key = |ix: usize| [0.0, 3.0, 1.0, 3.0][ix];
        assert_eq!(top_by(&[0, 1, 2, 3], 2, key), vec![1, 3]);
        assert_eq!(top_by(&[0, 1, 2, 3], 9, key), vec![1, 3, 2]);
    }
}
