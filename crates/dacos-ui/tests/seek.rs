//! Choosing a place in the song: a finger on Now Playing's progress bar, or
//! a skip key held. The bar grows, the place's two times stand over it, and
//! the song goes there when the finger or the key is let go.
//!
//! One test function, because Slint's platform can be installed once per
//! process. To accept new images: `DACOS_BLESS=1 cargo test -p dacos-ui --test seek`

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::catalog::{Album, AlbumId, Artist, Catalog, Track};
use dacos_ui_model::covers::{Cover, Covers, Sides, Size};
use dacos_ui_model::{App, Button, Command, FakePlayer, Page, PlayMode, Press};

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
        duration_s: 222,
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

/// The songs are this long.
const LENGTH_MS: u32 = 222_000;
/// The middle of the progress bar, across the screen.
const BAR: f32 = 240.0;

fn press(ui: &mut Ui, button: Button) {
    ui.button(button, Press::Short);
    settle(ui);
}

fn settle(ui: &mut Ui) {
    ui.advance(16);
    for _ in 0..200 {
        if !ui.is_animating() {
            break;
        }
        ui.advance(16);
    }
    ui.advance(16);
}

fn frames(ui: &mut Ui, count: u32) {
    for _ in 0..count {
        ui.advance(16);
    }
}

fn at(ui: &Ui) -> u32 {
    ui.app().player_state().position_ms
}

/// Has the song play at `ms`, with nothing going on.
fn play_at(ui: &mut Ui, ms: u32) {
    if at(ui) <= 4_000 {
        ui.advance(5_000);
    }
    // Far enough in, that starts it again.
    ui.command(Command::PreviousTrack);
    settle(ui);
    ui.advance(ms - at(ui));
    settle(ui);
}

/// Where on the screen the filled part of the bar ends.
fn filled_to(ui: &Ui) -> usize {
    let line = &ui.frame()[BAR as usize * WIDTH..][..WIDTH];
    line.iter().rposition(|&p| p == 0xffff).unwrap_or(0)
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    frames(ui, 5);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

/// From one place to another in steps a frame apart, as a finger goes.
fn drag(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    ui.touch(Touch::Down, from.0, from.1);
    ui.advance(16);
    for step in 1..=12 {
        let part = step as f32 / 12.0;
        let along = |a: f32, b: f32| a + (b - a) * part;
        ui.touch(Touch::Move, along(from.0, to.0), along(from.1, to.1));
        ui.advance(16);
    }
}

fn lift(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

#[test]
fn a_place_in_the_song_is_chosen_by_finger_and_by_key() {
    let mut ui = Ui::new(App::new(catalog(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:41", 82);
    ui.set_covers(Box::new(Painter {
        sides: ui.cover_sides(),
        asked: Asked::default(),
        open: Rc::new(RefCell::new(true)),
    }));
    // Songs is Home's last row but Settings here; its first song is played.
    let songs = |ui: &Ui| {
        let list = ui.app().page().list().unwrap();
        list.rows.iter().position(|r| r.title == "Songs").unwrap()
    };
    while ui.app().page().list().unwrap().focus != songs(&ui) {
        press(&mut ui, Button::Next);
    }
    press(&mut ui, Button::Play);
    press(&mut ui, Button::Play);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    let song = ui.app().player_state().track;

    // A finger takes hold of the place, which does not move for that. The
    // bar grows, and the music plays on.
    play_at(&mut ui, 75_000);
    let rest = ui.frame().to_vec();
    let end = filled_to(&ui);
    ui.touch(Touch::Down, end as f32 + 6.0, BAR + 4.0);
    frames(&mut ui, 12);
    assert!(ui.frame() != rest, "it is seen at once");
    assert_eq!(ui.app().choosing(), Some(at(&ui)));
    assert!((75_000..76_000).contains(&at(&ui)));
    // Let go again it is as if nothing had been.
    lift(&mut ui, end as f32 + 6.0, BAR + 4.0);
    assert!((75_000..76_000).contains(&at(&ui)));
    assert_eq!(ui.app().choosing(), None);

    // Along the bar. The finger strays far below it and to the edge of the
    // screen, over the blocks: it keeps hold, no other song comes, and the
    // screen stays.
    play_at(&mut ui, 75_000);
    drag(&mut ui, (98.0, BAR), (160.0, BAR));
    frames(&mut ui, 12);
    let chosen = ui.app().choosing().unwrap();
    assert!((135_000..150_000).contains(&chosen), "{chosen}");
    assert!((75_000..76_000).contains(&at(&ui)), "the music plays on");
    check(&ui, "seek_held");
    for (x, y) in [
        (200.0, 300.0),
        (238.0, 318.0),
        (120.0, 40.0),
        (160.0, 180.0),
    ] {
        ui.touch(Touch::Move, x, y);
        frames(&mut ui, 4);
        assert_eq!(*ui.app().page(), Page::NowPlaying);
        assert_eq!(ui.app().player_state().track, song);
    }
    frames(&mut ui, 20);
    assert_eq!(ui.app().choosing(), Some(chosen), "the same place across");

    // Lifted, the song is there, and the bar never goes back on the way.
    let held = filled_to(&ui);
    ui.touch(Touch::Up, 160.0, 180.0);
    assert!((chosen..chosen + 50).contains(&at(&ui)));
    let part = chosen as f32 / LENGTH_MS as f32;
    let (grown, rests) = (held as f32, 52.0 + 136.0 * part);
    for _ in 0..12 {
        ui.advance(16);
        let end = filled_to(&ui) as f32;
        let between = rests.min(grown) - 3.0..=rests.max(grown) + 3.0;
        assert!(between.contains(&end), "{end} is not in {between:?}");
    }
    settle(&mut ui);
    check(&ui, "seek_gone_to");
    // At rest it is the screen it always is.
    play_at(&mut ui, 75_000);
    let off = |(at, _): (usize, _)| (at % WIDTH, at / WIDTH);
    let differs = ui.frame().iter().zip(&rest).enumerate();
    let differs: Vec<_> = differs.filter(|(_, (a, b))| a != b).map(off).collect();
    assert!(
        differs.is_empty(),
        "{} at {:?}, from {:?} to {:?}",
        differs.len(),
        &differs[..4.min(differs.len())],
        (differs.iter().map(|d| d.0).min(), differs[0].1),
        (
            differs.iter().map(|d| d.0).max(),
            differs[differs.len() - 1].1
        ),
    );

    // The end of the bar follows the finger, in steps an eye takes for one
    // motion, and is there soon after it stops.
    ui.touch(Touch::Down, 98.0, BAR);
    frames(&mut ui, 12);
    let mut before = filled_to(&ui);
    ui.touch(Touch::Move, 198.0, BAR);
    let mut ends = Vec::new();
    for _ in 0..12 {
        ui.advance(16);
        ends.push(filled_to(&ui));
    }
    let (first, last) = (ends[0], ends[11]);
    assert!(first > before + 20 && first < last, "{ends:?}");
    assert!(ends[6].abs_diff(last) <= 1, "{ends:?}");
    for end in ends {
        assert!(end >= before, "never back");
        before = end;
    }
    lift(&mut ui, 198.0, BAR);

    // A tap on the bar goes there; one at the very end is not a skip.
    play_at(&mut ui, 30_000);
    tap(&mut ui, 120.0, BAR);
    assert!((110_000..113_000).contains(&at(&ui)), "{}", at(&ui));
    tap(&mut ui, 196.0, BAR);
    assert!((LENGTH_MS - 2_000..LENGTH_MS).contains(&at(&ui)));
    assert_eq!(ui.app().player_state().track, song);
    // On the times beside it it does nothing.
    play_at(&mut ui, 30_000);
    tap(&mut ui, 20.0, BAR);
    tap(&mut ui, 225.0, BAR);
    assert!((30_000..31_000).contains(&at(&ui)));

    // What is around the bar is still there to be tapped.
    tap(&mut ui, 120.0, 256.0);
    assert!(!ui.app().player_state().playing);
    // Paused, the song goes to the place and stays paused.
    drag(&mut ui, (60.0, BAR), (120.0, BAR));
    lift(&mut ui, 120.0, BAR);
    let place = at(&ui);
    assert!(place > 90_000);
    frames(&mut ui, 60);
    assert_eq!(at(&ui), place);
    tap(&mut ui, 120.0, 270.0);
    assert!(ui.app().player_state().playing);
    tap(&mut ui, 159.0, 228.0);
    assert!(ui.app().now_playing().unwrap().liked);
    tap(&mut ui, 200.0, 228.0);
    assert_eq!(ui.app().player_state().mode, PlayMode::Shuffle);
    for _ in 0..3 {
        tap(&mut ui, 200.0, 210.0);
    }
    assert_eq!(ui.app().player_state().mode, PlayMode::InOrder);
    ui.advance(2_000);

    // A finger that goes sideways from close to the bar means it: from the
    // artist's name, and from the block under it, which is not pressed.
    for from in [(100.0, 218.0), (100.0, 262.0)] {
        play_at(&mut ui, 75_000);
        drag(&mut ui, from, (170.0, from.1));
        assert!(ui.app().choosing().is_some(), "from {from:?}");
        lift(&mut ui, 170.0, from.1);
        assert!(at(&ui) > 140_000, "from {from:?}: {}", at(&ui));
        assert_eq!(ui.app().player_state().track, song);
        assert!(ui.app().player_state().playing);
    }
    // From the cover, and from the song's name, it is another song.
    for (y, comes) in [(100.0, 2), (196.0, 3)] {
        drag(&mut ui, (180.0, y), (60.0, y - 2.0));
        lift(&mut ui, 60.0, y - 2.0);
        assert_eq!(ui.app().player_state().track, Some(comes), "from {y}");
    }
    ui.command(Command::PreviousTrack);
    ui.command(Command::PreviousTrack);
    settle(&mut ui);
    assert_eq!(ui.app().player_state().track, song);

    // The song does not end under the finger.
    play_at(&mut ui, 210_000);
    drag(&mut ui, (178.0, BAR), (120.0, BAR));
    for _ in 0..30 {
        ui.advance(1_000);
    }
    assert_eq!(ui.app().player_state().track, song);
    lift(&mut ui, 120.0, BAR);
    assert_eq!(ui.app().player_state().track, song);
    assert!((60_000..180_000).contains(&at(&ui)));

    // Another song comes all the same, by a key: the finger had the old one.
    drag(&mut ui, (90.0, BAR), (120.0, BAR));
    ui.button(Button::Next, Press::Short);
    ui.advance(16);
    ui.touch(Touch::Move, 150.0, BAR);
    ui.advance(16);
    assert_eq!(ui.app().choosing(), None);
    lift(&mut ui, 150.0, BAR);
    assert_ne!(ui.app().player_state().track, song);
    assert!(at(&ui) < 5_000);
    // The next touch is one like any other.
    tap(&mut ui, 120.0, BAR);
    assert!(at(&ui) > 100_000);

    // The screen goes off under a finger: the song stays where it was.
    play_at(&mut ui, 30_000);
    drag(&mut ui, (100.0, BAR), (150.0, BAR));
    ui.button(Button::Power, Press::Short);
    ui.touch(Touch::Up, 150.0, BAR);
    ui.advance(16);
    assert!((30_000..32_000).contains(&at(&ui)));
    ui.button(Button::Power, Press::Short);
    settle(&mut ui);

    // A skip key held shows the same, ten seconds at a time.
    play_at(&mut ui, 75_000);
    let before = at(&ui);
    ui.button(Button::Next, Press::Long);
    ui.button(Button::Next, Press::Repeat);
    frames(&mut ui, 20);
    assert_eq!(ui.app().choosing(), Some(before + 20_000));
    check(&ui, "seek_by_key");
    ui.button(Button::Next, Press::Release);
    settle(&mut ui);
    assert!((before + 20_000..before + 22_000).contains(&at(&ui)));
}
