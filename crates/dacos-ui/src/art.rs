//! Album covers on the screens.
//!
//! The renderer cannot clip a picture to a round-cornered shape, so the
//! corners, and the thin light rim, are put into the picture when it
//! arrives. Pictures are kept as long as they are likely to be wanted: the
//! thumbnails of the last few screenfuls, and what Now Playing shows for the
//! track that plays and the ones either side of it in the queue.
//!
//! What Now Playing shows takes the player about 30 ms to make, twice what a
//! frame may take. So it is made ahead, in steps that each fit in a frame
//! ([`Shelf::step`]), while nothing moves.

use std::collections::HashMap;

use dacos_ui_model::catalog::{AlbumId, Tint};
use dacos_ui_model::covers::{Cover, Covers, Size};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::{HEIGHT, WIDTH, glass, rgb565_to_rgb888};

/// Thumbnails kept, about 5 KB each.
const THUMBS_KEPT: usize = 120;

/// How bright the rim is, in 256ths of white.
const RIM: i32 = 0x30;

#[derive(Clone)]
pub(crate) struct Thumb {
    pub image: Image,
    /// The cover's colour as a whole, for the glass it lies on.
    pub tint: Tint,
}

/// What Now Playing shows of an album: its cover, if it has one, and what
/// the screen lies on, with the glass of the skip blocks on it.
#[derive(Clone)]
pub(crate) struct Setting {
    pub cover: Option<Image>,
    pub ground: Image,
}

/// Where things are on Now Playing.
#[derive(Clone)]
pub(crate) struct Layout {
    /// The art's left, top and size.
    pub art: (i32, i32, i32),
    pub blocks: [glass::Card; 3],
}

/// A setting on its way. From one to the next is one step.
enum Making {
    /// The cover has been asked for.
    Asked,
    NoCover,
    Come(Cover),
    Framed(Image, Cover),
    Dimmed(Image, Vec<u16>),
    Ground(Option<Image>, Vec<u16>),
    Ready(Setting),
}

struct Slot {
    album: AlbumId,
    tint: Tint,
    making: Making,
}

/// The covers at hand, and where the others come from.
#[derive(Default)]
pub(crate) struct Shelf {
    source: Option<Box<dyn Covers>>,
    /// Corner radii, in pixels.
    thumb_radius: f32,
    full_radius: f32,
    /// Every album asked for; `None` until there is an answer, and after it
    /// if the album has no picture.
    thumbs: HashMap<AlbumId, Option<Thumb>>,
    /// The album that plays comes first.
    settings: Vec<Slot>,
    layout: Option<Layout>,
}

impl Shelf {
    pub fn new(
        source: Box<dyn Covers>,
        thumb_radius: f32,
        full_radius: f32,
        layout: Layout,
    ) -> Shelf {
        Shelf {
            source: Some(source),
            thumb_radius,
            full_radius,
            layout: Some(layout),
            ..Shelf::default()
        }
    }

    /// The album's thumbnail if it is here. If not, it is asked for.
    pub fn thumb(&mut self, album: AlbumId) -> Option<Thumb> {
        let source = self.source.as_mut()?;
        if let Some(thumb) = self.thumbs.get(&album) {
            return thumb.clone();
        }
        if self.thumbs.len() >= THUMBS_KEPT {
            self.thumbs.clear();
        }
        self.thumbs.insert(album, None);
        source.ask(album, Size::Thumb);
        None
    }

    /// Says which albums Now Playing may have to show, the likeliest first.
    /// What was made for any other is let go.
    pub fn expect(&mut self, albums: impl IntoIterator<Item = (AlbumId, Tint)>) {
        let Some(source) = self.source.as_mut() else {
            return;
        };
        let mut before = std::mem::take(&mut self.settings);
        for (album, tint) in albums {
            if self.settings.iter().any(|slot| slot.album == album) {
                continue;
            }
            let kept = before.iter().position(|slot| slot.album == album);
            self.settings.push(match kept {
                Some(at) => before.swap_remove(at),
                None => {
                    source.ask(album, Size::Full);
                    Slot {
                        album,
                        tint,
                        making: Making::Asked,
                    }
                }
            });
        }
    }

    /// What Now Playing shows of `album`, if it is ready.
    pub fn setting(&self, album: AlbumId) -> Option<&Setting> {
        let slot = self.settings.iter().find(|slot| slot.album == album)?;
        match &slot.making {
            Making::Ready(setting) => Some(setting),
            _ => None,
        }
    }

    /// There are covers to be had, so a setting is worth waiting for.
    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    /// Takes the first setting that can go on one step further. Returns
    /// false if there is nothing to do.
    pub fn step(&mut self) -> bool {
        let Some(layout) = &self.layout else {
            return false;
        };
        let can = |slot: &&mut Slot| !matches!(slot.making, Making::Asked | Making::Ready(_));
        let Some(slot) = self.settings.iter_mut().find(can) else {
            return false;
        };
        slot.making = match std::mem::replace(&mut slot.making, Making::NoCover) {
            Making::Come(cover) => Making::Framed(framed(&cover, self.full_radius), cover),
            Making::Framed(image, cover) => Making::Dimmed(image, dimmed(&cover)),
            Making::Dimmed(image, screen) => {
                Making::Ground(Some(image), glass::frost(&screen).bare)
            }
            Making::NoCover => Making::Ground(None, glass::glow(slot.tint, layout.art)),
            Making::Ground(cover, mut ground) => {
                glass::lay(&layout.blocks, &mut ground);
                Making::Ready(Setting {
                    cover,
                    ground: glass::picture(&ground),
                })
            }
            done @ (Making::Asked | Making::Ready(_)) => done,
        };
        true
    }

    /// Takes in the covers that have become ready. Returns true if there is
    /// a new thumbnail, so that the rows on screen want another look.
    pub fn collect(&mut self) -> bool {
        let mut new_thumb = false;
        while let Some((album, size, cover)) = self.source.as_mut().and_then(|s| s.take()) {
            match size {
                Size::Thumb => {
                    let Some(cover) = cover else {
                        continue;
                    };
                    let thumb = Thumb {
                        image: framed(&cover, self.thumb_radius),
                        tint: colour_of(&cover),
                    };
                    self.thumbs.insert(album, Some(thumb));
                    new_thumb = true;
                }
                Size::Full => {
                    // One for a track that has been skipped past is dropped.
                    let asked = |slot: &&mut Slot| {
                        slot.album == album && matches!(slot.making, Making::Asked)
                    };
                    if let Some(slot) = self.settings.iter_mut().find(asked) {
                        slot.making = cover.map_or(Making::NoCover, Making::Come);
                    }
                }
            }
        }
        new_thumb
    }
}

/// The cover filling the screen and darkened, to be put out of focus: held
/// back so that the grey text and the times can be read on a white cover's
/// glow, more towards the bottom, where the controls are.
fn dimmed(cover: &Cover) -> Vec<u16> {
    const TOP: usize = 130;
    const BOTTOM: usize = 70;
    let side = side_of(cover);
    // The middle of it, in the screen's shape.
    let width = side * WIDTH / HEIGHT;
    let left = (side - width) / 2;
    let columns: Vec<usize> = (0..WIDTH).map(|x| left + x * width / WIDTH).collect();
    let mut screen = Vec::with_capacity(WIDTH * HEIGHT);
    for y in 0..HEIGHT {
        let line = &cover.pixels[y * side / HEIGHT * side..][..side];
        let keep = (TOP - (TOP - BOTTOM) * y / HEIGHT) as u16;
        let part = |c: u16| (c * keep + 128) / 256;
        screen.extend(columns.iter().map(|&x| {
            let pixel = line[x];
            part(pixel >> 11) << 11 | part(pixel >> 5 & 0x3f) << 5 | part(pixel & 0x1f)
        }));
    }
    screen
}

fn side_of(cover: &Cover) -> usize {
    cover.pixels.len().isqrt()
}

/// The cover with round corners and a thin light rim.
fn framed(cover: &Cover, radius: f32) -> Image {
    let side = side_of(cover);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side as u32, side as u32);
    let half = side as f32 / 2.0;
    for (at, (to, &from)) in buffer
        .make_mut_slice()
        .iter_mut()
        .zip(&cover.pixels)
        .enumerate()
    {
        // How far the pixel's middle is inside the round-cornered square.
        let from_middle = |v: usize| ((v as f32 + 0.5 - half).abs() - (half - radius)).max(0.0);
        let (dx, dy) = (from_middle(at % side), from_middle(at / side));
        let inside = radius - (dx * dx + dy * dy).sqrt();
        let alpha = ((inside + 0.5).clamp(0.0, 1.0) * 255.0) as i32;
        let rim = ((1.5 - inside).clamp(0.0, 1.0) * RIM as f32) as i32;
        let [r, g, b] = rgb565_to_rgb888(from).map(|c| {
            let lit = i32::from(c) + (255 - i32::from(c)) * rim / 256;
            (lit * alpha / 255) as u8
        });
        *to = Rgba8Pixel {
            r,
            g,
            b,
            a: alpha as u8,
        };
    }
    Image::from_rgba8_premultiplied(buffer)
}

/// The average colour, deepened: an average is always greyer than the
/// picture looks.
fn colour_of(cover: &Cover) -> Tint {
    let mut sum = [0i32; 3];
    for &pixel in &cover.pixels {
        for (sum, c) in sum.iter_mut().zip(rgb565_to_rgb888(pixel)) {
            *sum += i32::from(c);
        }
    }
    let mean = sum.map(|s| s / cover.pixels.len().max(1) as i32);
    let grey = (mean[0] * 5 + mean[1] * 9 + mean[2] * 2) / 16;
    mean.map(|c| (grey + (c - grey) * 7 / 4).clamp(0, 255) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    type Answer = (AlbumId, Size, Option<Cover>);

    #[derive(Default, Clone)]
    struct Fake {
        asked: Rc<RefCell<Vec<(AlbumId, Size)>>>,
        ready: Rc<RefCell<VecDeque<Answer>>>,
    }

    impl Covers for Fake {
        fn ask(&mut self, album: AlbumId, size: Size) {
            self.asked.borrow_mut().push((album, size));
        }
        fn take(&mut self) -> Option<Answer> {
            self.ready.borrow_mut().pop_front()
        }
    }

    fn plain(side: usize, pixel: u16) -> Cover {
        Cover {
            pixels: vec![pixel; side * side],
        }
    }

    #[test]
    fn a_cover_is_asked_for_once_and_shown_when_it_comes() {
        let fake = Fake::default();
        let mut shelf = Shelf::new(Box::new(fake.clone()), 4.0, 6.0, layout());
        assert!(shelf.thumb(7).is_none());
        assert!(shelf.thumb(7).is_none());
        assert!(!shelf.collect());
        assert_eq!(*fake.asked.borrow(), [(7, Size::Thumb)]);
        let cover = Some(plain(36, 0xf800));
        fake.ready.borrow_mut().push_back((7, Size::Thumb, cover));
        assert!(shelf.collect());
        assert_eq!(shelf.thumb(7).unwrap().tint, [255, 0, 0]);
        // An album without a picture is not asked about again.
        shelf.thumb(8);
        fake.ready.borrow_mut().push_back((8, Size::Thumb, None));
        assert!(!shelf.collect());
        assert!(shelf.thumb(8).is_none());
        assert_eq!(fake.asked.borrow().len(), 2);
    }

    fn layout() -> Layout {
        let card = |x| glass::Card {
            x,
            y: 255,
            width: 54,
            height: 54,
            radius: 17,
        };
        Layout {
            art: (54, 47, 132),
            blocks: [card(12), card(174), card(93)],
        }
    }

    #[test]
    fn settings_are_made_in_steps_for_the_albums_expected_and_no_others() {
        let fake = Fake::default();
        let mut shelf = Shelf::new(Box::new(fake.clone()), 4.0, 6.0, layout());
        let tint = [40, 80, 160];
        shelf.expect([(1, tint)]);
        shelf.expect([(2, tint), (3, tint), (2, tint)]);
        assert_eq!(fake.asked.borrow().len(), 3, "each is asked for once");
        assert!(!shelf.step(), "nothing has come");
        let cover = |pixel| Some(plain(132, pixel));
        fake.ready.borrow_mut().extend([
            (1, Size::Full, cover(0xf800)),
            (3, Size::Full, None),
            (2, Size::Full, cover(0x001f)),
        ]);
        shelf.collect();
        // The likeliest first, whatever came first.
        let mut steps = 0;
        while shelf.setting(2).is_none() {
            assert!(shelf.step());
            steps += 1;
        }
        assert_eq!(steps, 4);
        assert!(shelf.setting(2).unwrap().cover.is_some());
        assert!(shelf.setting(3).is_none());
        while shelf.step() {}
        assert!(shelf.setting(3).unwrap().cover.is_none(), "its colour only");
        assert!(shelf.setting(1).is_none(), "skipped past: dropped");
        // On to the next track: what is ready is kept, not asked for again.
        shelf.expect([(3, tint), (2, tint)]);
        assert!(shelf.setting(3).is_some() && shelf.setting(2).is_some());
        assert_eq!(fake.asked.borrow().len(), 3);
    }

    #[test]
    fn corners_are_cut_and_the_middle_is_untouched() {
        let image = framed(&plain(36, 0xf800), 8.0);
        let pixels = image.to_rgba8_premultiplied().unwrap();
        let at = |x: usize, y: usize| pixels.as_slice()[y * 36 + x];
        assert_eq!(at(0, 0).a, 0);
        assert_eq!(at(35, 35).a, 0);
        assert_eq!((at(18, 18).r, at(18, 18).g, at(18, 18).a), (255, 0, 255));
        // The rim is lighter than the cover.
        assert!(at(18, 0).g > 0 && at(18, 0).a == 255);
    }

    #[test]
    fn the_glow_is_dark_enough_for_white_text() {
        // The second line and the times are white at 60%: on the brightest
        // glow there is, they must stand out from it by 4.5 to 1, the usual
        // measure for small text. They are below the art, from line 200.
        let light = |c: f32| ((c / 255.0 + 0.055) / 1.055).powf(2.4);
        let glow = glass::frost(&dimmed(&plain(132, 0xffff))).bare;
        let brightest = glow[200 * WIDTH..]
            .iter()
            .map(|&p| f32::from(rgb565_to_rgb888(p)[1]))
            .fold(0.0, f32::max);
        let text = 255.0 * 0.6 + brightest * 0.4;
        let contrast = (light(text) + 0.05) / (light(brightest) + 0.05);
        assert!(contrast >= 4.5, "{contrast:.1} to 1 on {brightest}");
    }
}
