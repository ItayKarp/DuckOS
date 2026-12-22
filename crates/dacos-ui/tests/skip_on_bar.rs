//! Skipping from a list, by a swipe on the mini player: only the mini player
//! slides, along with its cover, and the list over it stays as it is.
//!
//! One test function, because Slint's platform can be installed once per
//! process. To accept new images:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test skip_on_bar`

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, ease_out_cubic, rgb565_to_rgb888};
use dacos_ui_model::catalog::{Album, AlbumId, Artist, Catalog, Track};
use dacos_ui_model::covers::{Cover, Covers, Sides, Size};
use dacos_ui_model::{App, Button, Command, FakePlayer, Page, PlayMode, Press};

/// The first row of the mini player's band.
const BAR: usize = HEIGHT - 54;
/// A finger on it.
const Y: f32 = 291.0;

/// The first five have names, of which those at either end of the queue fit
/// the mini player and so do not scroll; the others are "Song 06" and so on.
const NAMES: [&str; 5] = ["Amber", "Blue Hour", "Cold Harbour", "Dust", "Evergreen"];
/// More than a list keeps ready.
const SONGS: u32 = 24;

/// Every song is on an album of its own, so that each has its own cover.
fn catalog() -> Catalog {
    let artists = vec![Artist {
        id: 1,
        name: "Costa Verde".into(),
    }];
    let ids = 1..=SONGS;
    let album = |id| Album {
        id,
        artist: 1,
        title: format!("Album {id}"),
        year: 2020,
        tint: [90, 90, 90],
    };
    let track = |id: u32| Track {
        id,
        album: id,
        artist: 1,
        title: match NAMES.get(id as usize - 1) {
            Some(name) => name.to_string(),
            None => format!("Song {id:02}"),
        },
        duration_s: 200,
        number: 1001,
    };
    let (albums, tracks) = (
        ids.clone().map(album).collect(),
        ids.clone().map(track).collect(),
    );
    Catalog::new(artists, albums, tracks, Vec::new())
}

type Asked = Rc<RefCell<Vec<(AlbumId, Size)>>>;

/// Covers in one colour each.
struct Painter {
    sides: Sides,
    asked: Asked,
    waiting: VecDeque<(AlbumId, Size)>,
}

impl Covers for Painter {
    fn ask(&mut self, album: AlbumId, size: Size) {
        self.asked.borrow_mut().push((album, size));
        self.waiting.push_back((album, size));
    }

    fn take(&mut self) -> Option<(AlbumId, Size, Option<Cover>)> {
        let (album, size) = self.waiting.pop_front()?;
        let side = match size {
            Size::Thumb => self.sides.thumb,
            Size::Full => self.sides.full,
        };
        let colour = [0xe186, 0x2b5c, 0x3e69, 0xfd20, 0x9a7a][(album as usize - 1) % 5];
        let pixels = vec![colour; side * side];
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

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    for _ in 0..300 {
        ui.advance(16);
        if !ui.is_animating() {
            return;
        }
    }
    panic!("still moving after five seconds");
}

fn press(ui: &mut Ui, button: Button, press: Press) {
    ui.button(button, press);
    settle(ui);
}

/// A finger down at `from` and across to `to` in one go; it stays down.
fn swipe_and_hold(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    ui.touch(Touch::Down, from.0, from.1);
    ui.advance(16);
    ui.touch(Touch::Move, to.0, to.1);
}

fn swipe(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    swipe_and_hold(ui, from, to);
    ui.advance(16);
    ui.touch(Touch::Up, to.0, to.1);
    settle(ui);
}

fn carried(ms: u32) -> usize {
    (ease_out_cubic(ms as f32 / TRANSITION_MS as f32) * WIDTH as f32 + 0.5) as usize
}

/// The mini player in `frame` is the one in `old`, moved `by` pixels.
fn bar_has_moved(frame: &[u16], old: &[u16], by: usize, left: bool) -> bool {
    let (frame, old) = (frame.as_chunks::<WIDTH>().0, old.as_chunks::<WIDTH>().0);
    frame.iter().zip(old).skip(BAR).all(|(frame, old)| {
        if left {
            frame[..WIDTH - by] == old[by..]
        } else {
            frame[by..] == old[..WIDTH - by]
        }
    })
}

/// The status bar and the title, which no skip has a part in.
fn head(frame: &[u16]) -> &[u16] {
    &frame[..60 * WIDTH]
}

fn list(frame: &[u16]) -> &[u16] {
    &frame[..BAR * WIDTH]
}

fn at(ui: &Ui) -> usize {
    ui.app().player_state().queue_index
}

/// The first row two pictures differ in.
fn differs(a: &[u16], b: &[u16]) -> Option<usize> {
    let mut rows = a.chunks(WIDTH).zip(b.chunks(WIDTH));
    rows.position(|(a, b)| a != b)
}

/// A swipe to where there is no song: the bar gives a little that way and
/// comes back, the list stays, and the song plays on.
fn gives(ui: &mut Ui, left: bool) {
    ui.advance(5_000);
    let before = ui.app().player_state();
    let old = ui.frame().to_vec();
    let to = if left { 120.0 } else { 220.0 };
    swipe_and_hold(ui, (170.0, Y), (to, Y));
    let mut furthest = 0;
    for _ in 0..TRANSITION_MS / 16 {
        ui.advance(16);
        let row = differs(list(ui.frame()), list(&old));
        assert_eq!(row, None, "the list stays");
        let by = (0..=40).find(|&by| bar_has_moved(ui.frame(), &old, by, left));
        furthest = furthest.max(by.expect("it goes that way"));
    }
    assert!((20..=24).contains(&furthest), "{furthest} pixels");
    ui.touch(Touch::Up, to, Y);
    settle(ui);
    assert_eq!(differs(ui.frame(), &old), None, "and back");
    let after = ui.app().player_state();
    assert_eq!(after.queue_index, before.queue_index);
    assert!(after.playing && after.position_ms > before.position_ms);
}

#[test]
fn a_swipe_on_the_mini_player_skips_and_only_it_slides() {
    let mut ui = Ui::new(App::new(catalog(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:41", 82);
    let asked = Asked::default();
    ui.set_covers(Box::new(Painter {
        sides: ui.cover_sides(),
        asked: asked.clone(),
        waiting: VecDeque::new(),
    }));
    ui.advance(16);

    // Songs, the second of them playing, and back to the list.
    let Page::List(home) = ui.app().page() else {
        panic!("Home is a list");
    };
    let songs = home.rows.iter().position(|row| row.title == "Songs");
    for _ in 0..songs.unwrap() {
        press(&mut ui, Button::Next, Press::Short);
    }
    press(&mut ui, Button::Play, Press::Short);
    press(&mut ui, Button::Next, Press::Short);
    press(&mut ui, Button::Play, Press::Short);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    press(&mut ui, Button::Play, Press::Long);
    let depth = ui.app().depth();
    assert_eq!((at(&ui), depth), (1, 2));

    // To the left: the next song, under the finger, and the mini player goes
    // off that way with the next one after it. The list stays where it is.
    ui.touch(Touch::Down, 170.0, Y);
    ui.advance(16);
    let old = ui.frame().to_vec();
    ui.touch(Touch::Move, 155.0, Y);
    ui.advance(16);
    assert_eq!(at(&ui), 1, "15 pixels is not yet a swipe");
    ui.touch(Touch::Move, 140.0, Y + 2.0);
    assert_eq!(at(&ui), 2, "30 is");
    ui.advance(16);
    assert!(ui.is_animating());
    assert_eq!(ui.doing(), "the first of a motion");
    assert!(bar_has_moved(ui.frame(), &old, carried(16), true));
    assert_eq!(differs(head(ui.frame()), head(&old)), None, "nothing else");
    assert_ne!(list(ui.frame()), list(&old), "the list marks the new song");
    ui.advance(48);
    assert_eq!(ui.doing(), "sliding the mini player");
    let by = carried(64);
    assert!((60..200).contains(&by), "well on its way: {by}");
    assert!(bar_has_moved(ui.frame(), &old, by, true));
    check(&ui, "bar_to_the_next_song");
    let on_its_way = list(ui.frame()).to_vec();
    // The finger goes on and lifts: one swipe is one song, and no tap.
    ui.touch(Touch::Move, 30.0, Y);
    ui.touch(Touch::Up, 30.0, Y);
    settle(&mut ui);
    assert_eq!((at(&ui), ui.app().depth()), (2, depth));
    assert!(ui.app().player_state().playing);
    let row = differs(list(ui.frame()), &on_its_way);
    assert_eq!(row, None, "the list was there all along");
    assert_ne!(ui.frame()[BAR * WIDTH..], old[BAR * WIDTH..]);

    // To the right, soon after it began: the one before, the other way, also
    // from the left edge, which is the way back anywhere else on a list.
    ui.touch(Touch::Down, 20.0, Y);
    ui.advance(16);
    let old = ui.frame().to_vec();
    ui.touch(Touch::Move, 60.0, Y);
    assert_eq!((at(&ui), ui.app().depth()), (1, depth));
    ui.advance(16);
    ui.advance(48);
    assert!(bar_has_moved(ui.frame(), &old, carried(64), false));
    check(&ui, "bar_to_the_song_before");
    ui.touch(Touch::Up, 60.0, Y);
    settle(&mut ui);

    // Well into a song, to the right is still the one before. At the first of
    // the queue there is none: the bar gives a little and comes back, and the
    // song plays on.
    ui.advance(5_000);
    ui.touch(Touch::Down, 60.0, Y);
    ui.advance(16);
    let old = ui.frame().to_vec();
    ui.touch(Touch::Move, 110.0, Y);
    assert_eq!(at(&ui), 0);
    ui.advance(16);
    assert!(bar_has_moved(ui.frame(), &old, carried(16), false));
    ui.touch(Touch::Up, 110.0, Y);
    settle(&mut ui);
    gives(&mut ui, false);
    swipe(&mut ui, (170.0, Y), (110.0, Y));
    assert_eq!(at(&ui), 1);

    // From one of its buttons it is a swipe and no press of the button.
    swipe(&mut ui, (212.0, Y), (150.0, Y));
    swipe(&mut ui, (170.0, Y), (110.0, Y));
    assert_eq!(at(&ui), 3);
    let state = ui.app().player_state();
    assert!(state.playing && state.mode == PlayMode::InOrder);

    // Two in a row: the second takes over from where the first has got to.
    swipe_and_hold(&mut ui, (60.0, Y), (110.0, Y));
    ui.advance(16);
    ui.touch(Touch::Up, 110.0, Y);
    ui.advance(48);
    ui.touch(Touch::Down, 170.0, Y);
    ui.advance(16);
    let old = ui.frame().to_vec();
    ui.touch(Touch::Move, 120.0, Y);
    ui.advance(16);
    assert!(bar_has_moved(ui.frame(), &old, carried(16), true));
    ui.touch(Touch::Up, 120.0, Y);
    settle(&mut ui);
    assert_eq!(at(&ui), 3);

    // The list over it keeps its own swipes: back, from the left edge.
    swipe(&mut ui, (20.0, 200.0), (80.0, 200.0));
    assert_eq!((at(&ui), ui.app().depth()), (3, depth - 1));

    // A list on its way in is not cut short: the song changes in its place.
    ui.button(Button::Play, Press::Short);
    ui.advance(16);
    swipe_and_hold(&mut ui, (170.0, Y), (120.0, Y));
    let old = ui.frame().to_vec();
    ui.advance(16);
    assert_eq!((at(&ui), ui.app().depth()), (4, depth));
    assert_eq!(ui.doing(), "sliding to a screen");
    assert!(!bar_has_moved(ui.frame(), &old, carried(16), true));
    ui.touch(Touch::Up, 120.0, Y);
    settle(&mut ui);

    // On Home no row asks for the covers: a finger on the mini player asks
    // for the two that a skip would show, before it has gone anywhere.
    swipe(&mut ui, (20.0, 200.0), (80.0, 200.0));
    while at(&ui) < 20 {
        ui.command(Command::NextTrack);
    }
    settle(&mut ui);
    // The song after the one with place 20 is on album 22.
    let next = (22, Size::Thumb);
    assert!(!asked.borrow().contains(&next));
    ui.touch(Touch::Down, 100.0, Y);
    assert!(asked.borrow().contains(&next));
    ui.touch(Touch::Up, 100.0, Y);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying, "and a tap is a tap");
    press(&mut ui, Button::Play, Press::Long);

    // At the end of the queue there is nothing to slide to.
    while at(&ui) < SONGS as usize - 1 {
        ui.command(Command::NextTrack);
    }
    settle(&mut ui);
    // (A touch that does nothing, for the focus to be hidden.)
    swipe(&mut ui, (170.0, 150.0), (110.0, 150.0));
    gives(&mut ui, true);

    // Up is still Now Playing.
    swipe(&mut ui, (120.0, Y), (118.0, 220.0));
    assert_eq!(*ui.app().page(), Page::NowPlaying);
}
