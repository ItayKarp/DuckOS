//! Settings, About: which DACOS this is, what music there is, how full the
//! card is, and the battery.

use crate::battery::Charge;
use crate::nav::{Row, fact};

/// How much room a card has, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    pub free: u64,
    pub all: u64,
}

pub(crate) struct Facts<'a> {
    pub version: &'a str,
    /// Songs, albums and artists.
    pub music: [usize; 3],
    pub space: Option<Space>,
    pub charge: Option<Charge>,
}

impl Facts<'_> {
    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        if !self.version.is_empty() {
            rows.push(fact("DACOS", self.version.to_string()));
        }
        if let Some(space) = self.space.filter(|space| space.all > 0) {
            let mut r = fact("Card", room(space));
            let used = space.all - space.free.min(space.all);
            r.progress = Some((u128::from(used) * 100 / u128::from(space.all)) as u8);
            rows.push(r);
        }
        if let Some(charge) = self.charge {
            let charging = if charge.plugged { ", charging" } else { "" };
            rows.push(fact("Battery", format!("{}%{charging}", charge.percent)));
        }
        for (title, many) in ["Songs", "Albums", "Artists"].into_iter().zip(self.music) {
            rows.push(fact(title, count(many)));
        }
        rows
    }
}

/// `1,204`
fn count(many: usize) -> String {
    let digits = many.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// `74 of 256 GB free`, or `900 MB of 256 GB free`.
fn room(space: Space) -> String {
    let (free, all) = (size(space.free), size(space.all));
    let unit = &all[all.len() - 3..];
    format!("{} of {all} free", free.strip_suffix(unit).unwrap_or(&free))
}

/// Counted in thousands, as it is written on cards.
fn size(bytes: u64) -> String {
    let tenths = |unit: u64| (bytes + unit / 20) / (unit / 10);
    match bytes {
        999_500_000_000.. => {
            let t = tenths(1_000_000_000_000);
            format!("{}.{} TB", t / 10, t % 10)
        }
        9_950_000_000.. => format!("{} GB", (bytes + 500_000_000) / 1_000_000_000),
        999_500_000.. => {
            let t = tenths(1_000_000_000);
            format!("{}.{} GB", t / 10, t % 10)
        }
        _ => format!("{} MB", (bytes + 500_000) / 1_000_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_said_as_people_say_them() {
        assert_eq!(
            [0, 999, 1_204, 1_000_000].map(count),
            ["0", "999", "1,204", "1,000,000"]
        );
        for (bytes, says) in [
            (0, "0 MB"),
            (740_400_000, "740 MB"),
            (999_600_000, "1.0 GB"),
            (7_449_000_000, "7.4 GB"),
            (9_960_000_000, "10 GB"),
            (255_800_000_000, "256 GB"),
            (999_600_000_000, "1.0 TB"),
            (1_536_000_000_000, "1.5 TB"),
        ] {
            assert_eq!(size(bytes), says);
        }
    }
}
