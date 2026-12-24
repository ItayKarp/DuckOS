//! What a setting does, in a few words: the panel that a finger held on it
//! opens.
//!
//! Only a setting whose name does not say it has one. Each is told in the
//! same order, short enough for the panel to show all of it at once.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Explained {
    Equalizer,
    VolumeLimit,
    StartingVolume,
    Balance,
    Mono,
    Crossfade,
    AfterAnAlbum,
    DacFilter,
    Nos,
    Adventurousness,
    AlwaysOnSong,
    ChargeLimit,
    SleepTimer,
    AutoPowerOff,
    DoublePress,
    ResetSettings,
}

impl Explained {
    pub const ALL: [Explained; 16] = [
        Explained::Equalizer,
        Explained::VolumeLimit,
        Explained::StartingVolume,
        Explained::Balance,
        Explained::Mono,
        Explained::Crossfade,
        Explained::AfterAnAlbum,
        Explained::DacFilter,
        Explained::Nos,
        Explained::Adventurousness,
        Explained::AlwaysOnSong,
        Explained::ChargeLimit,
        Explained::SleepTimer,
        Explained::AutoPowerOff,
        Explained::DoublePress,
        Explained::ResetSettings,
    ];

    /// The setting's name, as on its row.
    pub fn title(self) -> &'static str {
        match self {
            Explained::Equalizer => "Equalizer",
            Explained::VolumeLimit => "Volume Limit",
            Explained::StartingVolume => "Starting Volume",
            Explained::Balance => "Balance",
            Explained::Mono => "Mono",
            Explained::Crossfade => "Crossfade",
            Explained::AfterAnAlbum => "After an Album",
            Explained::DacFilter => "DAC Filter",
            Explained::Nos => "NOS",
            Explained::Adventurousness => "Adventurousness",
            Explained::AlwaysOnSong => "Always-On Song",
            Explained::ChargeLimit => "Charge Limit",
            Explained::SleepTimer => "Sleep Timer",
            Explained::AutoPowerOff => "Auto Power Off",
            Explained::DoublePress => "Double Press",
            Explained::ResetSettings => "Reset Settings",
        }
    }

    /// What it does.
    pub fn does(self) -> &'static str {
        match self {
            Explained::Equalizer => {
                "Makes parts of the sound louder or quieter, like the bass or the voices."
            }
            Explained::VolumeLimit => "The loudest the volume keys and the volume bar can go.",
            Explained::StartingVolume => "How loud the player is when you turn it on.",
            Explained::Mono => "Plays the left and the right side together, in both ears.",
            Explained::AfterAnAlbum => "Whether the music stops when an album has ended.",
            Explained::Crossfade => "One song fades out while the next one fades in.",
            Explained::Balance => {
                "Turns the left or the right side down, until voices sound in the middle."
            }
            Explained::DacFilter => {
                "The DAC removes what lies above the music's highest pitch. This sets how sharply."
            }
            Explained::Nos => {
                "The DAC normally fills in extra steps to smooth the sound. NOS turns that off."
            }
            Explained::Adventurousness => {
                "How much of your mixes is music you have but haven't played yet."
            }
            Explained::AutoPowerOff => {
                "Turns the player off when no music plays and nobody touches it for this long."
            }
            Explained::ResetSettings => {
                "Puts every choice in Settings back to how it was at first."
            }
            Explained::SleepTimer => "Pauses the music by itself, for falling asleep to it.",
            Explained::DoublePress => "What pressing Play twice, quickly, does.",
            Explained::AlwaysOnSong => {
                "When the screen goes off, the song that plays stays on it, dimly lit."
            }
            Explained::ChargeLimit => {
                "Stops charging at 80%. A battery that isn't kept full wears out more slowly."
            }
        }
    }

    /// What is heard or seen of it.
    pub fn brings(self) -> &'static str {
        match self {
            Explained::Equalizer => "If a part gets louder, the rest gets quieter to make room.",
            Explained::VolumeLimit => "If it's louder now, it comes down to the limit at once.",
            Explained::StartingVolume => "Last Volume is where you left it, but never above 40.",
            Explained::Mono => "For listening with one earbud, or with one ear.",
            Explained::AfterAnAlbum => {
                "Next Album goes on with the same artist, and then with the next one."
            }
            Explained::Crossfade => {
                "Songs that follow each other on an album still play as they were made."
            }
            Explained::Balance => "For ears or headphones that are not equally loud.",
            Explained::DacFilter => "The difference is small, and only at the very top.",
            Explained::Nos => "The highest treble gets a little softer.",
            Explained::Adventurousness => "Another choice makes today's mixes again.",
            Explained::AutoPowerOff => "Turned on again, it has your song where you left it.",
            Explained::ResetSettings => {
                "Your music, likes, history, sound presets, Wi-Fi and Bluetooth devices stay."
            }
            Explained::SleepTimer => "It gets quieter over the last 30 seconds.",
            Explained::DoublePress => "It works with the screen off too, without looking.",
            Explained::AlwaysOnSong => "Slide along the right edge to change the light.",
            Explained::ChargeLimit => "Smart fills it up just before the time you usually listen.",
        }
    }

    /// Where it does nothing, or what it costs. Empty if there is nothing to
    /// say.
    pub fn limits(self) -> &'static str {
        match self {
            Explained::VolumeLimit => {
                "Bluetooth too, but the headphones' own buttons can go past it."
            }
            Explained::StartingVolume => "The Volume Limit still holds.",
            Explained::Equalizer | Explained::Mono => "Songs aren't bit-perfect while this is on.",
            Explained::Balance => "It never makes a side louder.",
            Explained::AfterAnAlbum => "Not while you shuffle or loop.",
            Explained::Crossfade => {
                "Not between songs of different quality. Not bit-perfect during the fade."
            }
            Explained::DacFilter => "Wired headphones only. Not used while NOS is on.",
            Explained::Nos => "Wired headphones only. The DAC Filter isn't used while this is on.",
            Explained::Adventurousness => "",
            Explained::ResetSettings => "The clock and time zone stay too.",
            Explained::SleepTimer => "Auto Power Off can then turn the player off.",
            Explained::DoublePress => "Unless it's Off, one press answers a moment later.",
            Explained::AutoPowerOff => "Not while the cable is in or songs are downloading.",
            Explained::AlwaysOnSong => "Uses more battery than a dark screen.",
            Explained::ChargeLimit => "Turned off, it charges to 100%.",
        }
    }
}
