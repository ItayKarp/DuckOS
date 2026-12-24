//! What an event log says, without running the recommender.
//!
//! This is the on-device evaluation of docs/recommendation-engine.md §7.4,
//! computed on the Mac from a copy of the log: how often mix tracks are
//! skipped, how much listening happens in mixes, and how experiment variants
//! compare.

use std::collections::BTreeMap;

use dacos_events::{Context, Event, Kind, Route};
use dacos_rec::reward::classify_all;
use dacos_rec::{Outcome, Reward, RewardParams};

/// Plays grouped under one heading.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Group {
    pub plays: usize,
    /// Heard (completed or partly), where a skip would have been recorded too.
    pub positive: usize,
    /// Known only from scrobbles, which never record skips. Left out of the
    /// skip rates.
    pub scrobbled: usize,
    /// Rejected early.
    pub negative: usize,
    /// Sum of the skips' context weights: a flick through counts less than a
    /// deliberate skip.
    pub negative_weight: f64,
    pub listened_s: u64,
}

impl Group {
    /// Early skips as a share of plays that were heard or skipped.
    pub fn skip_rate(&self) -> Option<f64> {
        let judged = self.positive + self.negative;
        (judged > 0).then(|| self.negative as f64 / judged as f64)
    }

    /// The same with each skip counted by its context weight. This is the
    /// number the design's "under 25% inside mixes" target refers to.
    pub fn weighted_skip_rate(&self) -> Option<f64> {
        let judged = self.positive as f64 + self.negative_weight;
        (judged > 0.0).then(|| self.negative_weight / judged)
    }

    fn add(&mut self, event: &Event, reward: Reward) {
        self.plays += 1;
        self.listened_s += u64::from(event.listened_s);
        if !reward.judged {
            self.scrobbled += 1;
            return;
        }
        match reward.outcome {
            Outcome::Positive(_) => self.positive += 1,
            Outcome::Negative(weight) => {
                self.negative += 1;
                self.negative_weight += f64::from(weight);
            }
            Outcome::Neutral => {}
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogReport {
    pub events: usize,
    pub imported: usize,
    pub period: Option<(u32, u32)>,
    pub all: Group,
    pub by_context: BTreeMap<&'static str, Group>,
    pub by_route: BTreeMap<&'static str, Group>,
    /// Inside mixes only, by experiment variant (0 = none).
    pub by_variant: BTreeMap<u8, Group>,
    pub feedback: BTreeMap<&'static str, usize>,
}

fn context_name(context: Context) -> &'static str {
    match context {
        Context::None => "unspecified",
        Context::Mix => "mix",
        Context::Album => "album",
        Context::Artist => "artist",
        Context::Search => "search",
        Context::ShuffleAll => "shuffle",
        Context::Playlist => "playlist",
        Context::Discover => "discover",
        Context::Radio => "radio",
        Context::Folder => "folder",
        Context::Queue => "queue",
        Context::Unknown(_) => "other",
    }
}

fn route_name(route: Route) -> &'static str {
    match route {
        Route::SingleEnded => "3.5 mm",
        Route::Balanced => "4.4 mm",
        Route::Bluetooth => "Bluetooth",
        Route::Other => "other",
    }
}

fn feedback_name(kind: Kind) -> Option<&'static str> {
    Some(match kind {
        Kind::Like => "like",
        Kind::Unlike => "unlike",
        Kind::HideTrack => "hide track",
        Kind::UnhideTrack => "unhide track",
        Kind::HideArtist => "hide artist",
        Kind::UnhideArtist => "unhide artist",
        Kind::NotForMix => "not for this mix",
        Kind::SongIs => "kind of a song",
        Kind::ArtistIs => "kind of an artist",
        Kind::DiscoverSave => "discover: save",
        Kind::DiscoverDismiss => "discover: not for me",
        Kind::DiscoverGet => "discover: get it",
        Kind::DiscoverAcquired => "discover: acquired",
        _ => return None,
    })
}

/// Summarises a log. `events` may be in any order.
pub fn summarize(events: &[Event], reward: &RewardParams) -> LogReport {
    let mut sorted: Vec<Event> = events.to_vec();
    sorted.sort_by_key(|e| e.time);
    let mut report = LogReport {
        events: sorted.len(),
        imported: sorted.iter().filter(|e| e.imported).count(),
        period: sorted
            .first()
            .zip(sorted.last())
            .map(|(a, b)| (a.time, b.time)),
        ..LogReport::default()
    };
    for e in &sorted {
        if let Some(name) = feedback_name(e.kind) {
            *report.feedback.entry(name).or_default() += 1;
        }
    }
    let plays: Vec<Event> = sorted.into_iter().filter(|e| e.kind.is_play()).collect();
    for (e, r) in plays.iter().zip(classify_all(&plays, reward)) {
        report.all.add(e, r);
        report
            .by_context
            .entry(context_name(e.context))
            .or_default()
            .add(e, r);
        if !e.imported {
            report
                .by_route
                .entry(route_name(e.route))
                .or_default()
                .add(e, r);
        }
        if e.context == Context::Mix {
            report.by_variant.entry(e.variant).or_default().add(e, r);
        }
    }
    report
}

impl LogReport {
    pub fn to_text(&self) -> String {
        use crate::timeutil::format_date;
        use std::fmt::Write;
        let mut out = String::new();
        let pct = |x: Option<f64>| x.map_or("–".to_string(), |x| format!("{:.1}%", x * 100.0));
        let hours = |s: u64| format!("{:.1} h", s as f64 / 3600.0);
        let Some((first, last)) = self.period else {
            return "The log is empty.\n".to_string();
        };
        let _ = writeln!(
            out,
            "{} events from {} to {} ({} imported from other services)",
            self.events,
            format_date(i64::from(first)),
            format_date(i64::from(last)),
            self.imported
        );
        let _ = writeln!(
            out,
            "{} plays: {} heard, {} skipped early, {} from scrobbles (no skip data), {} neither; {} of listening\n",
            self.all.plays,
            self.all.positive,
            self.all.negative,
            self.all.scrobbled,
            self.all.plays - self.all.positive - self.all.negative - self.all.scrobbled,
            hours(self.all.listened_s)
        );

        let table = |out: &mut String, title: &str, rows: Vec<(String, &Group)>| {
            if rows.is_empty() {
                return;
            }
            let _ = writeln!(out, "{title}");
            let _ = writeln!(
                out,
                "  {:<14}{:>8}{:>12}{:>12}{:>16}{:>12}",
                "", "plays", "listening", "skip rate", "weighted skips", "share"
            );
            for (name, g) in rows {
                let share = if self.all.listened_s == 0 {
                    None
                } else {
                    Some(g.listened_s as f64 / self.all.listened_s as f64)
                };
                let _ = writeln!(
                    out,
                    "  {:<14}{:>8}{:>12}{:>12}{:>16}{:>12}",
                    name,
                    g.plays,
                    hours(g.listened_s),
                    pct(g.skip_rate()),
                    pct(g.weighted_skip_rate()),
                    pct(share)
                );
            }
            out.push('\n');
        };
        table(
            &mut out,
            "By where it was played from",
            self.by_context
                .iter()
                .map(|(k, g)| (k.to_string(), g))
                .collect(),
        );
        table(
            &mut out,
            "By output (on-device plays only)",
            self.by_route
                .iter()
                .map(|(k, g)| (k.to_string(), g))
                .collect(),
        );
        if self.by_variant.len() > 1 {
            let rows = self
                .by_variant
                .iter()
                .map(|(v, g)| {
                    (
                        if *v == 0 {
                            "no variant".to_string()
                        } else {
                            format!("variant {v}")
                        },
                        g,
                    )
                })
                .collect();
            table(&mut out, "Inside mixes, by experiment variant", rows);
        }
        if let Some(mix) = self.by_context.get("mix") {
            let _ = writeln!(
                out,
                "Weighted early-skip rate inside mixes: {} (target: under 25%)\n",
                pct(mix.weighted_skip_rate())
            );
        }
        if !self.feedback.is_empty() {
            let _ = writeln!(out, "Feedback");
            for (name, count) in &self.feedback {
                let _ = writeln!(out, "  {name:<24}{count:>6}");
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(time: u32, listened: u16, kind: Kind, context: Context) -> Event {
        let mut e = Event::play(1, time, listened, 240, kind);
        e.context = context;
        e
    }

    #[test]
    fn groups_plays_by_context_route_and_variant() {
        let mut events = vec![
            play(1_000, 240, Kind::Finished, Context::Mix),
            play(2_000, 240, Kind::Finished, Context::Mix),
            play(3_000, 10, Kind::Skipped, Context::Mix),
            play(4_000, 1, Kind::Skipped, Context::Mix), // a flick: weight 0.1
            play(5_000, 240, Kind::Finished, Context::Album),
            play(6_000, 60, Kind::Stopped, Context::Album), // neither heard nor skipped
            Event::feedback(1, 7_000, Kind::Like),
            Event::feedback(1, 8_000, Kind::NotForMix),
        ];
        events[1].variant = 1;
        events[2].variant = 2;
        events[4].route = Route::Bluetooth;
        events[5].imported = true;
        events.reverse(); // order must not matter

        let r = summarize(&events, &RewardParams::default());
        assert_eq!(r.events, 8);
        assert_eq!(r.imported, 1);
        assert_eq!(r.period, Some((1_000, 8_000)));
        assert_eq!((r.all.plays, r.all.positive, r.all.negative), (6, 3, 2));

        let mix = r.by_context["mix"];
        assert_eq!((mix.plays, mix.positive, mix.negative), (4, 2, 2));
        assert_eq!(mix.skip_rate(), Some(0.5));
        let weighted = mix.weighted_skip_rate().unwrap();
        assert!(
            (weighted - 1.1 / 3.1).abs() < 1e-6,
            "one full skip and one flick: {weighted}"
        );
        assert_eq!(r.by_context["album"].skip_rate(), Some(0.0));

        assert_eq!(r.by_route["Bluetooth"].plays, 1);
        assert_eq!(
            r.by_route.values().map(|g| g.plays).sum::<usize>(),
            5,
            "imported plays have no route"
        );
        assert_eq!(r.by_variant[&1].positive, 1);
        assert_eq!(r.by_variant[&2].negative, 1);
        assert_eq!(r.feedback["like"], 1);
        assert_eq!(r.feedback["not for this mix"], 1);

        let text = r.to_text();
        assert!(
            text.contains("Weighted early-skip rate inside mixes: 35.5%"),
            "{text}"
        );
        assert!(text.contains("variant 2"));
    }

    #[test]
    fn scrobbles_are_counted_apart_and_left_out_of_skip_rates() {
        let mut events: Vec<Event> = (0..8)
            .map(|i| play(1_000 * (i + 1), 240, Kind::Scrobbled, Context::None))
            .collect();
        events.push(play(20_000, 240, Kind::Finished, Context::None));
        events.push(play(21_000, 10, Kind::Skipped, Context::None));
        let r = summarize(&events, &RewardParams::default());
        assert_eq!(
            (r.all.plays, r.all.scrobbled, r.all.positive, r.all.negative),
            (10, 8, 1, 1)
        );
        assert_eq!(
            r.all.skip_rate(),
            Some(0.5),
            "one of the two plays that could have been skipped"
        );
        assert!(r.to_text().contains("8 from scrobbles"));
    }

    #[test]
    fn an_empty_log_is_reported_as_such() {
        let r = summarize(&[], &RewardParams::default());
        assert_eq!(r.to_text(), "The log is empty.\n");
        assert_eq!(Group::default().skip_rate(), None);
    }
}
