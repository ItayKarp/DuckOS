//! The equaliser: how much louder or quieter each part of the sound is, the
//! presets that come with DACOS, and the ones its owner made and named.

/// How far a band goes up and down, in decibels.
pub const MOST: i8 = 6;
/// The longest name of a preset, in characters.
pub const NAME: usize = 20;
/// This many presets of one's own.
pub const OWN: usize = 20;

/// The middles of the bands, in Hz.
const FIVE: [u16; 5] = [60, 230, 910, 3_600, 14_000];
const TEN: [u16; 10] = [31, 62, 125, 250, 500, 1_000, 2_000, 4_000, 8_000, 16_000];

/// How loud each band is: five of them, or ten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Curve {
    ten: bool,
    /// In decibels. With five bands the rest are 0.
    levels: [i8; 10],
}

impl Curve {
    pub const FLAT: Curve = Curve::five([0; 5]);

    const fn five(five: [i8; 5]) -> Curve {
        let [a, b, c, d, e] = five;
        Curve {
            ten: false,
            levels: [a, b, c, d, e, 0, 0, 0, 0, 0],
        }
    }

    pub fn is_ten(&self) -> bool {
        self.ten
    }

    pub fn levels(&self) -> &[i8] {
        &self.levels[..self.bands().len()]
    }

    /// The middle of each band, in Hz.
    pub fn bands(&self) -> &'static [u16] {
        if self.ten { &TEN } else { &FIVE }
    }

    /// Sets one band. Returns true if that is another level than it had.
    pub fn set(&mut self, band: usize, level: i8) -> bool {
        let level = level.clamp(-MOST, MOST);
        if band >= self.bands().len() || self.levels[band] == level {
            return false;
        }
        self.levels[band] = level;
        true
    }

    /// As many bands, all in the middle.
    pub fn flat(&self) -> Curve {
        Curve {
            ten: self.ten,
            levels: [0; 10],
        }
    }

    /// The same shape with ten bands instead of five, or five instead of
    /// ten, as near as those can come to it.
    pub fn other(&self) -> Curve {
        let mut other = Curve {
            ten: !self.ten,
            levels: [0; 10],
        };
        for (n, &hz) in other.bands().iter().enumerate() {
            other.levels[n] = self.at(hz).round() as i8;
        }
        other
    }

    /// The level at a pitch: on the straight line between two bands.
    fn at(&self, hz: u16) -> f32 {
        let (bands, levels) = (self.bands(), self.levels());
        let above = bands.iter().position(|&band| band >= hz);
        match above {
            Some(0) => f32::from(levels[0]),
            None => f32::from(levels[levels.len() - 1]),
            Some(n) => {
                let [low, here, high] = [bands[n - 1], hz, bands[n]].map(|hz| f32::from(hz).log2());
                let way = (here - low) / (high - low);
                f32::from(levels[n - 1]) * (1.0 - way) + f32::from(levels[n]) * way
            }
        }
    }
}

/// The presets that are there from the start.
const READY: [(&str, Curve); 4] = [
    ("Bass Boost", Curve::five([5, 2, 0, 0, 0])),
    ("Less Bass", Curve::five([-5, -2, 0, 0, 0])),
    ("Clearer Voices", Curve::five([-2, -1, 2, 3, 0])),
    ("Softer Treble", Curve::five([0, 0, 0, -2, -4])),
];

/// What the list calls having none, and making one.
pub const OFF: &str = "Off";
pub const NEW: &str = "New Preset";

/// All presets, and the one that is on.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Equalizer {
    /// Counted through the ready ones and then one's own.
    chosen: Option<usize>,
    own: Vec<(String, Curve)>,
}

impl Equalizer {
    /// Their names, in the order of the list.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let ready = READY.iter().map(|(name, _)| *name);
        ready.chain(self.own.iter().map(|(name, _)| name.as_str()))
    }

    pub fn chosen(&self) -> Option<usize> {
        self.chosen
    }

    /// Whether a preset is one's own, which can be changed.
    pub fn is_own(&self, preset: usize) -> bool {
        (READY.len()..READY.len() + self.own.len()).contains(&preset)
    }

    /// The name of the one that is on.
    pub fn name(&self) -> &str {
        self.chosen.and_then(|n| self.names().nth(n)).unwrap_or(OFF)
    }

    /// What is done to the sound. Nothing at all when it is off.
    pub fn curve(&self) -> Option<Curve> {
        let n = self.chosen?;
        let ready = READY.get(n).map(|(_, curve)| *curve);
        ready.or_else(|| self.own.get(n - READY.len()).map(|(_, curve)| *curve))
    }

    /// Returns true if that is another than was on.
    pub fn choose(&mut self, preset: Option<usize>) -> bool {
        let there = preset.is_none_or(|n| n < READY.len() + self.own.len());
        let new = there && self.chosen != preset;
        if new {
            self.chosen = preset;
        }
        new
    }

    /// The one that is on, if it can be changed.
    fn mine(&mut self) -> Option<&mut (String, Curve)> {
        let n = self.chosen?.checked_sub(READY.len())?;
        self.own.get_mut(n)
    }

    /// Changes the one that is on, if it is one's own.
    pub fn change(&mut self, change: impl FnOnce(&mut Curve) -> bool) -> bool {
        self.mine().is_some_and(|(_, curve)| change(curve))
    }

    pub fn has_room(&self) -> bool {
        self.own.len() < OWN
    }

    /// Whether a new preset can be called this. Two that differ only in
    /// capitals could not be told apart.
    pub fn is_free(&self, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        let taken = |other: &str| other.to_lowercase() == name;
        !name.is_empty() && !taken(OFF) && !taken(NEW) && !self.names().any(taken)
    }

    /// Makes a preset out of the one that is on, and puts it on.
    pub fn add(&mut self, name: &str) -> bool {
        let new = self.has_room() && self.is_free(name);
        if new {
            let curve = self.curve().unwrap_or(Curve::FLAT);
            self.own.push((tidy(name), curve));
            self.chosen = Some(READY.len() + self.own.len() - 1);
        }
        new
    }

    /// Gives the one that is on another name.
    pub fn rename(&mut self, name: &str) -> bool {
        // Its own name in other capitals is free to it.
        let same = self.name().to_lowercase() == name.trim().to_lowercase();
        if !same && !self.is_free(name) {
            return false;
        }
        self.mine().map(|mine| mine.0 = tidy(name)).is_some()
    }

    /// Takes away the one that is on. Then none is.
    pub fn delete(&mut self) -> bool {
        let Some(n) = self.chosen.and_then(|n| n.checked_sub(READY.len())) else {
            return false;
        };
        self.own.remove(n);
        self.chosen = None;
        true
    }

    /// As it is kept: the name of the one that is on, and a line for each of
    /// one's own.
    pub fn to_text(&self) -> String {
        let mut text = format!("{}\n", self.name());
        for (name, curve) in &self.own {
            let levels: Vec<String> = curve.levels().iter().map(i8::to_string).collect();
            text += &format!("{}\t{name}\n", levels.join(" "));
        }
        text
    }

    /// What was kept. A line that makes no sense is left out.
    pub fn from_text(text: &str) -> Equalizer {
        let mut lines = text.lines();
        let on = lines.next().unwrap_or(OFF);
        let mut equalizer = Equalizer::default();
        for line in lines {
            if let Some((name, curve)) = read(line)
                && equalizer.has_room()
                && equalizer.is_free(name)
            {
                equalizer.own.push((tidy(name), curve));
            }
        }
        let chosen = equalizer.names().position(|name| name == on);
        equalizer.chosen = chosen;
        equalizer
    }
}

fn tidy(name: &str) -> String {
    let kept = name.trim().chars().filter(|c| !c.is_control());
    kept.take(NAME).collect::<String>().trim_end().to_string()
}

fn read(line: &str) -> Option<(&str, Curve)> {
    let (levels, name) = line.split_once('\t')?;
    let levels: Vec<i8> = levels
        .split(' ')
        .map(|level| level.parse().ok())
        .collect::<Option<_>>()?;
    let mut curve = Curve {
        ten: levels.len() == TEN.len(),
        levels: [0; 10],
    };
    if levels.len() != curve.bands().len() {
        return None;
    }
    for (band, level) in levels.into_iter().enumerate() {
        curve.set(band, level);
    }
    Some((name, curve))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_is_made_from_the_one_that_is_on() {
        let mut eq = Equalizer::default();
        assert_eq!((eq.name(), eq.curve()), ("Off", None));
        assert!(eq.choose(Some(0)) && !eq.choose(Some(0)));
        assert!(!eq.change(|curve| curve.set(0, 1)), "a ready one stays");
        assert!(eq.add("  Gym "));
        assert_eq!(eq.name(), "Gym");
        assert_eq!(eq.curve().unwrap().levels(), [5, 2, 0, 0, 0]);
        assert!(eq.change(|curve| curve.set(4, 9)));
        assert_eq!(eq.curve().unwrap().levels(), [5, 2, 0, 0, MOST]);
        assert!(!eq.change(|curve| curve.set(5, 1)), "there is no sixth");
        for taken in ["gym", "Off", "bass boost", " ", "new preset"] {
            assert!(!eq.add(taken), "{taken:?}");
        }
        assert!(eq.rename("GYM") && eq.rename("Train"));
        assert!(!eq.rename("Less Bass"));
        assert_eq!(eq.names().last(), Some("Train"));
        assert!(eq.delete() && !eq.delete());
        assert_eq!((eq.name(), eq.names().count()), ("Off", READY.len()));
    }

    #[test]
    fn ten_bands_have_the_shape_of_the_five() {
        let five = READY[0].1;
        let ten = five.other();
        assert!(ten.is_ten());
        assert_eq!(ten.levels(), [5, 5, 3, 2, 1, 0, 0, 0, 0, 0]);
        assert_eq!(ten.other().levels(), five.levels());
        assert_eq!(ten.flat().levels(), [0; 10]);
    }

    #[test]
    fn what_is_kept_comes_back() {
        let mut eq = Equalizer::default();
        eq.add("Gym");
        eq.change(|curve| curve.set(1, -3));
        eq.add("In the Train");
        eq.change(|curve| {
            *curve = curve.other();
            true
        });
        assert_eq!(Equalizer::from_text(&eq.to_text()), eq);
        eq.choose(Some(2));
        assert_eq!(Equalizer::from_text(&eq.to_text()), eq);
        eq.choose(None);
        assert_eq!(Equalizer::from_text(&eq.to_text()), eq);

        let spoilt = "Gone\n1 2 3\tShort\nx\n9 0 0 0 0\tLoud\n0 0 0 0 0\tLoud\n";
        let read = Equalizer::from_text(spoilt);
        assert_eq!((read.name(), read.names().count()), ("Off", 5));
        assert_eq!(read.own[0].1.levels(), [MOST, 0, 0, 0, 0]);
        assert_eq!(Equalizer::from_text(""), Equalizer::default());
        let mut full = Equalizer::default();
        for n in 0..OWN + 3 {
            full.add(&format!("Preset {n}"));
        }
        assert_eq!(full.own.len(), OWN);
        assert!(full.rename(&"long ".repeat(9)) && full.name().len() <= NAME);
    }
}
