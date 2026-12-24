//! Which of its four filters the DAC smooths the sound with on its way to the
//! headphones: a choice in Settings. The samples are the file's own with any
//! of them.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DacFilter {
    /// What the DAC starts with by itself.
    #[default]
    FastLowLatency,
    FastPhaseCompensated,
    SlowLowLatency,
    SlowPhaseCompensated,
}

impl DacFilter {
    pub const ALL: [DacFilter; 4] = [
        DacFilter::FastLowLatency,
        DacFilter::FastPhaseCompensated,
        DacFilter::SlowLowLatency,
        DacFilter::SlowPhaseCompensated,
    ];

    /// Its name in Settings.
    pub fn title(self) -> &'static str {
        match self {
            DacFilter::FastLowLatency => "Fast, Low Latency",
            DacFilter::FastPhaseCompensated => "Fast, Phase Matched",
            DacFilter::SlowLowLatency => "Slow, Low Latency",
            DacFilter::SlowPhaseCompensated => "Slow, Phase Matched",
        }
    }

    pub(crate) fn says(self) -> &'static str {
        match self {
            DacFilter::FastLowLatency => "The usual one",
            DacFilter::FastPhaseCompensated => "All pitches keep in step",
            DacFilter::SlowLowLatency => "Gentler at the very top",
            DacFilter::SlowPhaseCompensated => "Gentler, and in step",
        }
    }

    /// Its name in a file.
    pub fn word(self) -> &'static str {
        match self {
            DacFilter::FastLowLatency => "fast-low-latency",
            DacFilter::FastPhaseCompensated => "fast-phase-compensated",
            DacFilter::SlowLowLatency => "slow-low-latency",
            DacFilter::SlowPhaseCompensated => "slow-phase-compensated",
        }
    }

    pub fn from_word(word: &str) -> Option<DacFilter> {
        Self::ALL.into_iter().find(|f| f.word() == word)
    }

    /// What the player's driver calls it (docs/hardware.md §7).
    pub fn number(self) -> u8 {
        match self {
            DacFilter::FastLowLatency => 0,
            DacFilter::FastPhaseCompensated => 1,
            DacFilter::SlowLowLatency => 2,
            DacFilter::SlowPhaseCompensated => 3,
        }
    }
}
