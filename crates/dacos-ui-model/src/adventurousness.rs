//! How much of the mixes is music that has not been heard yet: a choice in
//! Settings, which whoever builds the mixes goes by.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Adventurousness {
    Familiar,
    #[default]
    Balanced,
    Adventurous,
}

impl Adventurousness {
    pub const ALL: [Adventurousness; 3] = [
        Adventurousness::Familiar,
        Adventurousness::Balanced,
        Adventurousness::Adventurous,
    ];

    /// Its name in Settings.
    pub fn title(self) -> &'static str {
        match self {
            Adventurousness::Familiar => "Familiar",
            Adventurousness::Balanced => "Balanced",
            Adventurousness::Adventurous => "Adventurous",
        }
    }

    pub(crate) fn says(self) -> &'static str {
        match self {
            Adventurousness::Familiar => "Mostly songs you know",
            Adventurousness::Balanced => "Some you haven't heard",
            Adventurousness::Adventurous => "More you haven't heard",
        }
    }

    /// Its name in a file.
    pub fn word(self) -> &'static str {
        match self {
            Adventurousness::Familiar => "familiar",
            Adventurousness::Balanced => "balanced",
            Adventurousness::Adventurous => "adventurous",
        }
    }

    pub fn from_word(word: &str) -> Option<Adventurousness> {
        Self::ALL.into_iter().find(|a| a.word() == word)
    }

    /// From 0.0, mostly familiar, to 1.0, as much new as there is.
    pub fn amount(self) -> f32 {
        match self {
            Adventurousness::Familiar => 0.0,
            Adventurousness::Balanced => 0.5,
            Adventurousness::Adventurous => 1.0,
        }
    }
}
