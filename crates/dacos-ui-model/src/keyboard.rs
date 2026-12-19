//! The keyboard on the screen, for a password: which keys there are, and
//! what has been typed. Where each key lies in pixels is the renderer's
//! business.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    /// Capitals: for one letter, then for all, then off.
    Shift,
    Delete,
    /// To the letters, the figures, and the rarer signs.
    Letters,
    Figures,
    Signs,
    Space,
    /// Done: joins the network.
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
}

impl Layer {
    /// The keys, in four rows. Between them the layers have every character
    /// a Wi-Fi password can be made of.
    pub fn rows(self) -> [Vec<Key>; 4] {
        let (first, second, third) = match self {
            Layer::Lower => ("qwertyuiop", "asdfghjkl", "zxcvbnm"),
            Layer::Upper | Layer::Capitals => ("QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"),
            Layer::Figures => ("1234567890", "-/:;()$&@\"", ".,?!'"),
            Layer::Signs => ("[]{}#%^*+=", "_\\|~<>`", ".,?!'"),
        };
        let chars = |text: &str| text.chars().map(Key::Char).collect::<Vec<_>>();
        let (beside, switch) = match self {
            Layer::Figures => (Key::Signs, Key::Letters),
            Layer::Signs => (Key::Figures, Key::Letters),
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

/// A password being typed.
#[derive(Clone, PartialEq, Eq)]
pub struct Keyboard {
    /// The network it is for, and its name.
    pub id: String,
    pub name: String,
    text: String,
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
    pub fn new(id: &str, name: &str) -> Keyboard {
        Keyboard {
            id: id.to_string(),
            name: name.to_string(),
            text: String::new(),
            layer: Layer::default(),
            focus: 0,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// It is long enough to be a password.
    pub fn can_join(&self) -> bool {
        crate::wifi::PASSWORD.contains(&self.text.len())
    }

    /// Presses a key. [`Key::Join`] is for whoever has the network.
    pub fn press(&mut self, key: Key) {
        match key {
            Key::Char(c) => {
                self.type_in(c);
                if self.layer == Layer::Upper {
                    self.layer = Layer::Lower;
                }
            }
            Key::Space => self.type_in(' '),
            Key::Delete => {
                self.text.pop();
            }
            Key::Shift => {
                self.layer = match self.layer {
                    Layer::Lower => Layer::Upper,
                    Layer::Upper => Layer::Capitals,
                    _ => Layer::Lower,
                }
            }
            Key::Letters => self.layer = Layer::Lower,
            Key::Figures => self.layer = Layer::Figures,
            Key::Signs => self.layer = Layer::Signs,
            Key::Join => {}
        }
        // The buttons stay on the same key if the new layer has it there,
        // and at any rate on one.
        self.focus = self.focus.min(self.layer.keys().len() - 1);
    }

    fn type_in(&mut self, c: char) {
        if self.text.len() < *crate::wifi::PASSWORD.end() {
            self.text.push(c);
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
