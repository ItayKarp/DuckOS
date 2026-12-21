//! Where the keys of the keyboard lie, and which of them a finger is on.

use dacos_ui_model::{Key, Layer};

/// The panel's width, across which ten keys of a row lie.
const WIDTH: f32 = 240.0;
const KEY: f32 = WIDTH / 10.0;
const ROWS: usize = 4;

/// A key and its place: the row, its left edge and its width. They leave no
/// gaps, so that a finger is always on one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub key: Key,
    pub row: usize,
    pub x: f32,
    pub width: f32,
}

pub(crate) fn places(layer: Layer) -> Vec<Place> {
    let mut places = Vec::new();
    for (row, keys) in layer.rows().into_iter().enumerate() {
        if layer == Layer::Numbers {
            let width = WIDTH / keys.len() as f32;
            for (at, key) in keys.into_iter().enumerate() {
                let x = at as f32 * width;
                places.push(Place { key, row, x, width });
            }
            continue;
        }
        // Characters are all of one width, but for the few on the third row
        // of figures, and what is left goes to the keys at the ends.
        let chars = keys.iter().filter(|k| matches!(k, Key::Char(_))).count();
        let char_width = if row == 2 && chars < 7 {
            KEY * 7.0 / chars as f32
        } else {
            KEY
        };
        let others = keys.len() - chars;
        let left = WIDTH - chars as f32 * char_width;
        let mut x = if others == 0 { left / 2.0 } else { 0.0 };
        for key in keys {
            let width = match key {
                Key::Char(_) => char_width,
                Key::Space => WIDTH - 2.0 * 58.0,
                _ if row == 3 => 58.0,
                _ => left / others as f32,
            };
            places.push(Place { key, row, x, width });
            x += width;
        }
    }
    places
}

/// The key at a place, `y` counted from the top of the first row: the
/// nearest one in the row there.
pub(crate) fn at(layer: Layer, x: f32, y: f32, step: f32) -> usize {
    let row = ((y / step).max(0.0) as usize).min(ROWS - 1);
    let away = |p: &Place| (p.x - x).max(x - p.x - p.width).max(0.0);
    places(layer)
        .iter()
        .enumerate()
        .filter(|(_, p)| p.row == row)
        .min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)))
        .map_or(0, |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_fill_the_panel_and_each_is_found_under_a_finger() {
        for layer in [Layer::Lower, Layer::Upper, Layer::Figures, Layer::Signs] {
            let places = places(layer);
            assert_eq!(
                places.iter().map(|p| p.key).collect::<Vec<_>>(),
                layer.keys()
            );
            for (i, place) in places.iter().enumerate() {
                assert!(place.width >= 24.0 && place.x >= 0.0);
                assert!(place.x + place.width <= WIDTH + 0.01, "{place:?}");
                let (x, y) = (place.x + place.width / 2.0, place.row as f32 * 45.0 + 20.0);
                assert_eq!(at(layer, x, y, 45.0), i);
            }
            // Beside the ends of a short row, and below the last one.
            assert_eq!(places[at(layer, 0.0, 60.0, 45.0)].row, 1);
            assert_eq!(places[at(layer, 239.0, 500.0, 45.0)].key, Key::Join);
        }
    }
}
