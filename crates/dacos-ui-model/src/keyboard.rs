//! The keyboard on the screen, for passwords and numbers: which keys there are, and
//! what has been typed. Where each key lies in pixels is the renderer's
//! business.

use std::fmt;
use std::ops::RangeInclusive;

use crate::search::Near;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    /// Capitals: for one letter, then for all, then off.
    Shift,
    Delete,
    /// To the letters, the figures, and the rarer signs.
    Letters,
    /// The Hebrew letters.
    Hebrew,
    Figures,
    Signs,
    Space,
    /// Done: joins the network, or goes on.
    Join,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layer {
    #[default]
    Lower,
    /// Capitals for one letter.
    Upper,
    Capitals,
    Figures,
    Signs,
    /// Nothing but large figures, for a number.
    Numbers,
    /// For a search, where capitals make no difference: the letters with a
    /// way to the Hebrew ones, and those.
    Find,
    Hebrew,
}

impl Layer {
    /// The keys, in four rows. Between them the layers have every character
    /// a Wi-Fi password can be made of.
    pub fn rows(self) -> [Vec<Key>; 4] {
        if self == Layer::Numbers {
            let row = |text: &str| text.chars().map(Key::Char).collect();
            let last = vec![Key::Delete, Key::Char('0'), Key::Join];
            return [row("123"), row("456"), row("789"), last];
        }
        if self == Layer::Hebrew {
            // Where they are on every Hebrew keyboard. The third row has no
            // room beside it.
            let row = |text: &str| text.chars().map(Key::Char).collect::<Vec<_>>();
            let mut first = row("קראטוןםפ");
            first.push(Key::Delete);
            let last = vec![Key::Figures, Key::Letters, Key::Space, Key::Join];
            return [first, row("שדגכעיחלךף"), row("זסבהנמצתץ"), last];
        }
        let (first, second, third) = match self {
            Layer::Lower | Layer::Find => ("qwertyuiop", "asdfghjkl", "zxcvbnm"),
            Layer::Upper | Layer::Capitals => ("QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"),
            Layer::Figures => ("1234567890", "-/:;()$&@\"", ".,?!'"),
            Layer::Signs | Layer::Numbers | Layer::Hebrew => ("[]{}#%^*+=", "_\\|~<>`", ".,?!'"),
        };
        let chars = |text: &str| text.chars().map(Key::Char).collect::<Vec<_>>();
        let (beside, switch) = match self {
            Layer::Figures => (Key::Signs, Key::Letters),
            Layer::Signs => (Key::Figures, Key::Letters),
            Layer::Find => (Key::Hebrew, Key::Figures),
            _ => (Key::Shift, Key::Figures),
        };
        let mut bottom = vec![beside];
        bottom.extend(chars(third));
        bottom.push(Key::Delete);
        [
            chars(first),
            chars(second),
            bottom,
            vec![switch, Key::Space, Key::Join],
        ]
    }

    /// The same, one after another.
    pub fn keys(self) -> Vec<Key> {
        self.rows().concat()
    }
}

/// What is typed on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// The password of a Wi-Fi network.
    Network,
    /// To sign in to a source: a phone number, the code that was sent, and
    /// the account's password.
    Phone,
    Code,
    Password,
    /// Something of the library.
    Search,
    /// The name of a preset of the equaliser.
    Preset,
}

impl Wanted {
    /// The shortest and the longest there can be.
    fn length(self) -> RangeInclusive<usize> {
        match self {
            Wanted::Network => crate::wifi::PASSWORD,
            Wanted::Phone => 8..=16,
            Wanted::Code => 5..=8,
            Wanted::Password => 1..=100,
            Wanted::Search => 1..=60,
            Wanted::Preset => 1..=crate::equalizer::NAME,
        }
    }

    /// Shown while nothing is typed.
    pub fn name(self) -> &'static str {
        match self {
            Wanted::Network | Wanted::Password => "Password",
            Wanted::Phone => "Phone number",
            Wanted::Code => "Code",
            Wanted::Search => "Search",
            Wanted::Preset => "Name",
        }
    }

    /// The word on the last key.
    pub fn done(self) -> &'static str {
        match self {
            Wanted::Network => "Join",
            Wanted::Search => "Search",
            Wanted::Preset => "Save",
            _ => "Next",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Wanted::Network => "At least 8 characters",
            Wanted::Phone => "With the country code",
            Wanted::Code => "Sent to your other devices",
            Wanted::Password => "Your two-step password",
            Wanted::Search => "Artists, albums and songs",
            Wanted::Preset => "Such as Gym, or your headphones",
        }
    }
}

/// Something being typed.
#[derive(Clone, PartialEq)]
pub struct Keyboard {
    pub wanted: Wanted,
    /// The network or the source it is for, and its name.
    pub id: String,
    pub name: String,
    /// What was typed is being looked at.
    pub busy: bool,
    /// What was wrong with it.
    pub note: String,
    text: String,
    /// What the touch of each character was near. Only for a search.
    touches: Vec<Near>,
    pub layer: Layer,
    /// The key the buttons are on.
    pub focus: usize,
}

/// Without what was typed, so that no log can come to hold a password.
impl fmt::Debug for Keyboard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keyboard")
            .field("name", &self.name)
            .field("typed", &self.text.len())
            .field("layer", &self.layer)
            .field("focus", &self.focus)
            .finish()
    }
}

impl Keyboard {
    /// For a network's password.
    pub fn new(id: &str, name: &str) -> Keyboard {
        Keyboard::to_type(Wanted::Network, id, name)
    }

    pub fn to_type(wanted: Wanted, id: &str, name: &str) -> Keyboard {
        let (text, layer) = match wanted {
            Wanted::Phone => ("+", Layer::Numbers),
            Wanted::Code => ("", Layer::Numbers),
            Wanted::Network | Wanted::Password => ("", Layer::default()),
            Wanted::Search => ("", Layer::Find),
            Wanted::Preset => ("", Layer::Upper),
        };
        Keyboard {
            wanted,
            id: id.to_string(),
            name: name.to_string(),
            busy: false,
            note: String::new(),
            text: text.to_string(),
            touches: Vec::new(),
            layer,
            focus: 0,
        }
    }

    /// With something typed already, to be changed.
    pub fn with_text(mut self, text: &str) -> Keyboard {
        self.text = text.to_string();
        self.layer = Layer::Lower;
        self
    }

    /// The line under what is typed.
    pub fn hint(&self) -> &str {
        match self.wanted {
            _ if self.busy => "One moment…",
            _ if !self.note.is_empty() => &self.note,
            Wanted::Network | Wanted::Preset if self.can_join() => "",
            wanted => wanted.hint(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// What the touch of each character of a search was near.
    pub fn touches(&self) -> &[Near] {
        &self.touches
    }

    /// It is long enough to be what is wanted, and for a search there is
    /// something to be seen.
    pub fn can_join(&self) -> bool {
        let found = self.wanted != Wanted::Search || self.note.is_empty();
        found && !self.busy && self.wanted.length().contains(&self.text.len())
    }

    /// Presses a key. [`Key::Join`] is for whoever has the network.
    pub fn press(&mut self, key: Key) {
        self.touch(key, Near::new());
    }

    /// The same with a finger, which was near these letters.
    pub fn touch(&mut self, key: Key, near: Near) {
        if matches!(key, Key::Char(_) | Key::Space | Key::Delete) {
            if self.busy {
                return;
            }
            self.note.clear();
        }
        match key {
            Key::Char(c) => {
                self.type_in(c, near);
                if self.layer == Layer::Upper {
                    self.layer = Layer::Lower;
                }
            }
            Key::Space => self.type_in(' ', near),
            // Every number begins with a plus, which has no key.
            Key::Delete if self.wanted == Wanted::Phone && self.text.len() == 1 => {}
            Key::Delete => {
                self.text.pop();
                self.touches.pop();
            }
            Key::Shift => {
                self.layer = match self.layer {
                    Layer::Lower => Layer::Upper,
                    Layer::Upper => Layer::Capitals,
                    _ => Layer::Lower,
                }
            }
            Key::Letters if self.wanted == Wanted::Search => self.layer = Layer::Find,
            Key::Letters => self.layer = Layer::Lower,
            Key::Hebrew => self.layer = Layer::Hebrew,
            Key::Figures => self.layer = Layer::Figures,
            Key::Signs => self.layer = Layer::Signs,
            Key::Join => {}
        }
        // The buttons stay on the same key if the new layer has it there,
        // and at any rate on one.
        self.focus = self.focus.min(self.layer.keys().len() - 1);
    }

    fn type_in(&mut self, c: char, near: Near) {
        if self.text.len() < *self.wanted.length().end() {
            self.text.push(c);
            if self.wanted == Wanted::Search {
                self.touches.push(near);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_of_a_password_has_a_key() {
        let layers = [Layer::Lower, Layer::Upper, Layer::Figures, Layer::Signs];
        let keys: Vec<Key> = layers.into_iter().flat_map(Layer::keys).collect();
        for c in '!'..='~' {
            assert!(keys.contains(&Key::Char(c)), "{c}");
        }
        assert!(keys.contains(&Key::Space));
    }

    #[test]
    fn capitals_come_for_one_letter_or_for_all() {
        let mut keyboard = Keyboard::new("id", "Olive Tree");
        for key in [
            Key::Shift,
            Key::Char('O'),
            Key::Char('k'),
            Key::Shift,
            Key::Shift,
        ] {
            keyboard.press(key);
        }
        assert_eq!(keyboard.layer, Layer::Capitals);
        for key in [Key::Char('A'), Key::Char('B'), Key::Delete, Key::Shift] {
            keyboard.press(key);
        }
        assert_eq!((keyboard.text(), keyboard.layer), ("OkA", Layer::Lower));
        assert!(!keyboard.can_join());
        for _ in 0..70 {
            keyboard.press(Key::Space);
        }
        assert_eq!(keyboard.text().len(), 63, "no password is longer");
        assert!(!format!("{keyboard:?}").contains("OkA"));
    }
}
