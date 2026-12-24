//! How large the text is and which colour stands out: two choices in
//! Settings.

use crate::catalog::Tint;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl TextSize {
    pub const ALL: [TextSize; 3] = [TextSize::Small, TextSize::Normal, TextSize::Large];

    /// Its name in Settings, and in the file it is kept in.
    pub fn name(self) -> &'static str {
        match self {
            TextSize::Small => "Small",
            TextSize::Normal => "Normal",
            TextSize::Large => "Large",
        }
    }

    pub fn named(name: &str) -> Option<TextSize> {
        Self::ALL.into_iter().find(|size| size.name() == name)
    }
}

/// The colour of what is focused, selected or playing. All are light enough
/// for the dark text on them, and none is red, which warns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Accent {
    #[default]
    Green,
    Teal,
    Blue,
    Purple,
    Pink,
    Orange,
    Yellow,
    Lime,
}

impl Accent {
    pub const ALL: [Accent; 8] = [
        Accent::Green,
        Accent::Teal,
        Accent::Blue,
        Accent::Purple,
        Accent::Pink,
        Accent::Orange,
        Accent::Yellow,
        Accent::Lime,
    ];

    /// Its name in Settings, and in the file it is kept in.
    pub fn name(self) -> &'static str {
        match self {
            Accent::Green => "Green",
            Accent::Teal => "Teal",
            Accent::Blue => "Blue",
            Accent::Purple => "Purple",
            Accent::Pink => "Pink",
            Accent::Orange => "Orange",
            Accent::Yellow => "Yellow",
            Accent::Lime => "Lime",
        }
    }

    pub fn named(name: &str) -> Option<Accent> {
        Self::ALL.into_iter().find(|accent| accent.name() == name)
    }

    pub fn color(self) -> Tint {
        match self {
            Accent::Green => [0x3d, 0xdc, 0x97],
            Accent::Teal => [0x3f, 0xd0, 0xe0],
            Accent::Blue => [0x5a, 0xa9, 0xff],
            Accent::Purple => [0xb9, 0x94, 0xff],
            Accent::Pink => [0xff, 0x85, 0xc0],
            Accent::Orange => [0xff, 0x9f, 0x45],
            Accent::Yellow => [0xff, 0xd0, 0x3a],
            Accent::Lime => [0xb4, 0xe3, 0x4a],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How light a colour is to the eye, 0 to 1 (WCAG 2).
    fn light(color: Tint) -> f32 {
        let [r, g, b] = color.map(|part| {
            let part = f32::from(part) / 255.0;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    #[test]
    fn every_accent_can_be_read_on_black_and_under_dark_text() {
        for accent in Accent::ALL {
            // Seven to one is what is asked of small text at its strictest.
            for under in [[0, 0, 0], [0x03, 0x14, 0x0c]] {
                let contrast = (light(accent.color()) + 0.05) / (light(under) + 0.05);
                assert!(contrast > 7.0, "{}: {contrast}", accent.name());
            }
            assert_eq!(Accent::named(accent.name()), Some(accent));
        }
        for size in TextSize::ALL {
            assert_eq!(TextSize::named(size.name()), Some(size));
        }
    }
}
