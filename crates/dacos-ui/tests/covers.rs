//! Album covers on the screens: in a list, in the mini player and on Now
//! Playing, coming in after the screen has been drawn without them.
//!
//! The covers are drawn here: a bright one, which is the hard case for the
//! text that lies on its glow, and a dark one. A third album has none.
//!
//! One test function, because Slint's platform can be installed once per
//! process. To accept new images: `DACOS_BLESS=1 cargo test -p dacos-ui --test covers`

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{HEIGHT, TRANSITION_MS, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::catalog::{Album, AlbumId, Artist, Catalog, Track};
use dacos_ui_model::covers::{Cover, Covers, Sides, Size};
use dacos_ui_model::{App, Button, FakePlayer, Press};

fn catalog() -> Catalog {
    let artists = vec![Artist {
        id: 1,
        name: "The Painters".into(),
    }];
    let titles = ["Bright", "Dark", "None"];
    let album = |(n, title): (usize, &&str)| Album {
        id: n as u32 + 1,
        artist: 1,
        title: title.to_string(),
        year: 2020,
        tint: [60, 120, 200],
    };
    let track = |(n, title): (usize, &&str)| Track {
        id: n as u32 + 1,
        album: n as u32 + 1,
        artist: 1,
        title: format!("{title} Song"),
        duration_s: 200,
        number: 1001,
    };
    Catalog::new(
        artists,
        titles.iter().enumerate().map(album).collect(),
        titles.iter().enumerate().map(track).collect(),
        Vec::new(),
    )
}

type Asked = Rc<RefCell<VecDeque<(AlbumId, Size)>>>;

/// Paints covers, but only hands them over while `open`.
struct Painter {
    sides: Sides,
    asked: Asked,
    open: Rc<RefCell<bool>>,
}

impl Covers for Painter {
    fn ask(&mut self, album: AlbumId, size: Size) {
        self.asked.borrow_mut().push_back((album, size));
    }

    fn take(&mut self) -> Option<(AlbumId, Size, Option<Cover>)> {
        if !*self.open.borrow() {
            return None;
        }
        let (album, size) = self.asked.borrow_mut().pop_front()?;
        let side = match size {
            Size::Thumb => self.sides.thumb,
            Size::Full => self.sides.full,
        };
        // Light with a red disc, or dark with a blue one: red, green, blue.
        let (ground, disc) = match album {
            1 => (0xffdf, 0xe186),
            2 => (0x18c5, 0x2b5c),
            _ => return Some((album, size, None)),
        };
        let pixels = (0..side * side)
            .map(|at| {
                let off = |v: usize| (2 * v as i32 + 1 - side as i32).pow(2);
                let inside = off(at % side) + off(at / side) < (side * side) as i32 / 3;
                if inside { disc } else { ground }
            })
            .collect();
        Some((album, size, Some(Cover { pixels })))
    }
}

fn check(ui: &Ui, name: &str) {
    let got: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&got).unwrap();
        return;
    }
    let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
    let mut want = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut want).unwrap();
    let off = got.iter().zip(&want).filter(|(a, b)| a != b).count();
    assert_eq!(off, 0, "{name}: {off} values differ");
}

fn press(ui: &mut Ui, button: Button) {
    ui.button(button, Press::Short);
    ui.advance(16);
    // Now Playing waits a moment for its cover, then moves.
    while ui.is_animating() {
        ui.advance(16);
    }
    ui.advance(16);
}

#[test]
fn covers_take_their_places_when_they_come() {
    let mut ui = Ui::new(App::new(catalog(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:41", 82);
    let (asked, open) = (Asked::default(), Rc::new(RefCell::new(false)));
    ui.set_covers(Box::new(Painter {
        sides: ui.cover_sides(),
        asked: asked.clone(),
        open: open.clone(),
    }));
    ui.advance(16);
    assert!(asked.borrow().is_empty(), "Home shows no album");

    // Songs: the rows are there at once, in the albums' colours.
    press(&mut ui, Button::Next);
    press(&mut ui, Button::Next);
    press(&mut ui, Button::Play);
    let without = ui.frame().to_vec();
    assert_eq!(asked.borrow().len(), 3, "each album is asked for once");
    *open.borrow_mut() = true;
    assert!(ui.advance(16), "the covers are drawn when they come");
    assert_ne!(ui.frame(), without);
    check(&ui, "covers_songs");
    assert!(!ui.advance(16), "and then nothing more is");

    press(&mut ui, Button::Play);
    ui.advance(16);
    check(&ui, "covers_now_playing_bright");

    press(&mut ui, Button::Next);
    ui.advance(16);
    check(&ui, "covers_now_playing_dark");

    ui.button(Button::Play, Press::Long);
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
    check(&ui, "covers_mini_player");
}
