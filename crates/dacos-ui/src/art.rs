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

use dacos_ui_model::Picture;
use dacos_ui_model::catalog::{AlbumId, Tint};
use dacos_ui_model::covers::{Cover, Covers, Size};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::{HEIGHT, WIDTH, glass, rgb565_to_rgb888};

/// Thumbnails kept, about 5 KB each.
const THUMBS_KEPT: usize = 120;

/// Pictures of songs that are not on the card kept as they are drawn: more
/// than a list has at hand at a time.
const PICTURES_KEPT: usize = 40;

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
    /// What lies under the last block, without its glass.
    pub bare: Image,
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
    /// Of its cover, once that has been looked at.
    palette: Option<Palette>,
}

/// Small pictures that came with the list they are in, as they are drawn.
#[derive(Default)]
pub(crate) struct Pictures {
    radius: f32,
    /// The oldest first.
    framed: Vec<(Picture, Image)>,
}

impl Pictures {
    pub fn new(radius: f32) -> Pictures {
        Pictures {
            radius,
            framed: Vec::new(),
        }
    }

    pub fn get(&mut self, picture: &Picture) -> Image {
        if let Some((_, image)) = self.framed.iter().find(|(p, _)| p == picture) {
            return image.clone();
        }
        if self.framed.len() >= PICTURES_KEPT {
            self.framed.remove(0);
        }
        let image = framed(&picture.0, self.radius);
        self.framed.push((picture.clone(), image.clone()));
        image
    }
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
                        palette: None,
                    }
                }
            });
        }
    }

    /// Asks for the cover of `album` again if it had none when it was last
    /// asked for. Returns true if Now Playing's is on its way anew.
    pub fn ask_again(&mut self, album: AlbumId) -> bool {
        if matches!(self.thumbs.get(&album), Some(None)) {
            // The next look at it asks.
            self.thumbs.remove(&album);
        }
        let Some(source) = self.source.as_mut() else {
            return false;
        };
        let Some(slot) = self.settings.iter_mut().find(|slot| slot.album == album) else {
            return false;
        };
        let bare = match &slot.making {
            Making::NoCover | Making::Ground(None, _) => true,
            Making::Ready(setting) => setting.cover.is_none(),
            _ => false,
        };
        if bare {
            slot.making = Making::Asked;
            source.ask(album, Size::Full);
        }
        bare
    }

    /// What Now Playing shows of `album`, if it is ready.
    pub fn setting(&self, album: AlbumId) -> Option<&Setting> {
        let slot = self.settings.iter().find(|slot| slot.album == album)?;
        match &slot.making {
            Making::Ready(setting) => Some(setting),
            _ => None,
        }
    }

    /// The colours of `album`'s cover, if it is ready and has one.
    pub fn palette(&self, album: AlbumId) -> Option<Palette> {
        let slot = self.settings.iter().find(|slot| slot.album == album)?;
        slot.palette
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
        if let Making::Come(cover) = &slot.making {
            slot.palette = Some(palette_of(cover));
        }
        slot.making = match std::mem::replace(&mut slot.making, Making::NoCover) {
            Making::Come(cover) => Making::Framed(framed(&cover, self.full_radius), cover),
            Making::Framed(image, cover) => Making::Dimmed(image, dimmed(&cover)),
            Making::Dimmed(image, screen) => {
                Making::Ground(Some(image), glass::frost(&screen).bare)
            }
            Making::NoCover => Making::Ground(None, glass::glow(slot.tint, layout.art)),
            Making::Ground(cover, mut ground) => {
                let bare = glass::part(&ground, &layout.blocks[2]);
                glass::lay(&layout.blocks, &mut ground);
                Making::Ready(Setting {
                    cover,
                    ground: glass::picture(&ground),
                    bare,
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

/// The colours a cover is remembered by, the foremost first.
pub(crate) type Palette = [Tint; 4];

/// Finds them: much of the cover, strong in colour, and unlike each other.
fn palette_of(cover: &Cover) -> Palette {
    // Pixels alike enough to be one colour: 8 steps of red, green and blue.
    let mut bins = vec![(0i32, [0i32; 3]); 512];
    for &pixel in &cover.pixels {
        let rgb = rgb565_to_rgb888(pixel);
        let at = rgb.iter().fold(0, |at, &c| at * 8 + usize::from(c >> 5));
        bins[at].0 += 1;
        for (sum, c) in bins[at].1.iter_mut().zip(rgb) {
            *sum += i32::from(c);
        }
    }
    // A speck is no colour of the cover; a few bright letters are.
    let all = cover.pixels.len() as i32;
    bins.retain(|&(count, sum)| {
        count > all / 250 || (count > all / 800 && chroma(sum.map(|s| (s / count) as u8)) > 150)
    });
    let mut colours: Vec<(f32, Tint)> = bins
        .iter()
        .map(|&(count, sum)| {
            let colour = sum.map(|s| (s / count) as u8);
            let strong = f32::from(chroma(colour)) / 255.0;
            ((count as f32).sqrt() * (0.08 + strong), colour)
        })
        .collect();
    // Its white, its black and its greys count only if there is nothing else.
    if colours.iter().any(|&(_, colour)| is_colour(colour)) {
        colours.retain(|&(_, colour)| is_colour(colour));
    }
    let mut found: Vec<Tint> = Vec::new();
    while found.len() < 4 {
        // How far it is from the nearest one that was taken.
        let apart = |colour: Tint| {
            let far = |other: &Tint| {
                let d = |c: usize| (f32::from(colour[c]) - f32::from(other[c])).powi(2);
                (d(0) + d(1) + d(2)).sqrt()
            };
            found.iter().map(far).fold(200.0, f32::min)
        };
        let best = colours
            .iter()
            .map(|&(score, colour)| (score * apart(colour), apart(colour), colour))
            .filter(|&(_, apart, _)| apart > 48.0)
            .max_by(|a, b| a.0.total_cmp(&b.0));
        match best {
            Some((_, _, colour)) => found.push(colour),
            None => break,
        }
    }
    palette(&found)
}

/// How strong a colour is: 0 is a grey.
fn chroma(colour: Tint) -> u8 {
    colour.iter().max().unwrap() - colour.iter().min().unwrap()
}

fn is_colour(colour: Tint) -> bool {
    chroma(colour) > 40
}

/// `colours`, made vivid, and a palette even if they are few: the same ones
/// come again, darker.
pub(crate) fn palette(colours: &[Tint]) -> Palette {
    std::array::from_fn(|n| match colours.get(n) {
        Some(&colour) => vivid(colour),
        None if colours.is_empty() => [0; 3],
        None => vivid(colours[n % colours.len()]).map(|c| (u32::from(c) * 5 / 9) as u8),
    })
}

/// `colour` as it glows behind white text: stronger, and no lighter than the
/// text can be read on, nor, if it is a colour at all, lost in the dark.
fn vivid(colour: Tint) -> Tint {
    const LIGHTEST: f32 = 0.16;
    const DARKEST: f32 = 0.07;
    let is_colour = is_colour(colour);
    let rgb = colour.map(|c| f32::from(c) / 255.0);
    let grey = 0.3 * rgb[0] + 0.6 * rgb[1] + 0.1 * rgb[2];
    let more = if is_colour { 1.5 } else { 1.0 };
    let [r, g, b] = rgb.map(|c| (grey + (c - grey) * more).clamp(0.0, 1.0));
    // How light it is to the eye, near enough.
    let light = 0.21 * r * r + 0.72 * g * g + 0.07 * b * b;
    let part = if light > LIGHTEST {
        (LIGHTEST / light).sqrt()
    } else if light < DARKEST && is_colour {
        (DARKEST / light.max(0.001)).sqrt().min(2.0)
    } else {
        1.0
    };
    [r, g, b].map(|c| (c * part * 255.0).min(255.0) as u8)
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
    fn a_covers_colours_are_found_and_made_fit_for_white_text() {
        // Mostly white, with a red field, a blue one and a green speck.
        let mut cover = plain(40, 0xffff);
        cover.pixels[..400].fill(0xf800);
        cover.pixels[400..600].fill(0x001f);
        cover.pixels[600] = 0x07e0;
        let [first, second, third, again] = palette_of(&cover);
        let most = |t: Tint| (0..3).max_by_key(|&c| t[c]).unwrap();
        assert_eq!((most(first), chroma(first) > 90), (0, true), "{first:?}");
        assert_eq!((most(second), chroma(second) > 90), (2, true), "{second:?}");
        // Neither the white nor the speck: the same two again, darker.
        assert!(most(third) == 0 && third[0] < first[0], "{third:?}");
        assert!(most(again) == 2 && again[2] < second[2], "{again:?}");
        let grey = palette_of(&plain(40, 0xffff))[0];
        assert!(chroma(grey) < 8 && grey[0] > 80, "{grey:?}");

        let light = |t: Tint| {
            let [r, g, b] = t.map(|c| (f32::from(c) / 255.0).powf(2.2));
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for colour in [
            [255; 3],
            [255, 0, 0],
            [0, 255, 0],
            [250, 220, 40],
            [90, 160, 255],
        ] {
            let contrast = 1.05 / (light(vivid(colour)) + 0.05);
            assert!(contrast > 4.5, "{colour:?}: {contrast}");
        }
        assert_eq!(vivid([12, 10, 9]), [12, 10, 9], "black stays black");
        assert!(light(vivid([60, 10, 20])) > light([60, 10, 20]));
        assert_eq!(palette(&[]), [[0; 3]; 4]);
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
