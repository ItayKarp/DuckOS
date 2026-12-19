//! Nothing is made while the screen moves: Now Playing waits a moment for a
//! cover that is not ready, starts at once when it is, and has what a skip
//! would show made ready ahead.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use dacos_ui::{Touch, Ui, WIDTH};
use dacos_ui_model::catalog::{Album, AlbumId, Artist, Catalog, Track};
use dacos_ui_model::covers::{Cover, Covers, Sides, Size};
use dacos_ui_model::{App, Button, Command, FakePlayer, Page, Press};

/// Eight albums with a song each, so that every skip is to another cover.
fn catalog() -> Catalog {
    let artist = Artist {
        id: 1,
        name: "The Painters".into(),
    };
    let album = |id| Album {
        id,
        artist: 1,
        title: format!("Album {id}"),
        year: 2020,
        tint: [60, 120, 200],
    };
    let track = |id| Track {
        id,
        album: id,
        artist: 1,
        title: format!("Song {id}"),
        duration_s: 200,
        number: 1001,
    };
    Catalog::new(
        vec![artist],
        (1..=8).map(album).collect(),
        (1..=8).map(track).collect(),
        Vec::new(),
    )
}

/// Plain covers, each album in a colour of its own, handed over while
/// `open`.
struct Plain {
    sides: Sides,
    asked: VecDeque<(AlbumId, Size)>,
    log: Rc<RefCell<Vec<AlbumId>>>,
    open: Rc<Cell<bool>>,
}

impl Covers for Plain {
    fn ask(&mut self, album: AlbumId, size: Size) {
        if size == Size::Full {
            self.log.borrow_mut().push(album);
        }
        self.asked.push_back((album, size));
    }

    fn take(&mut self) -> Option<(AlbumId, Size, Option<Cover>)> {
        if !self.open.get() {
            return None;
        }
        let (album, size) = self.asked.pop_front()?;
        let side = match size {
            Size::Thumb => self.sides.thumb,
            Size::Full => self.sides.full,
        };
        let pixels = vec![colour(album); side * side];
        Some((album, size, Some(Cover { pixels })))
    }
}

fn colour(album: AlbumId) -> u16 {
    (album as u16).wrapping_mul(0x2945) | 0x0821
}

/// The middle of the art.
fn art(ui: &Ui) -> u16 {
    ui.frame()[113 * WIDTH + 120]
}

fn playing(ui: &Ui) -> AlbumId {
    ui.app().now_playing().unwrap().album_id
}

fn rest(ui: &mut Ui) {
    for _ in 0..60 {
        ui.advance(16);
    }
    assert!(!ui.is_animating());
}

#[test]
fn nothing_is_made_while_the_screen_moves() {
    let mut ui = Ui::new(App::new(catalog(), Box::new(FakePlayer::new()))).unwrap();
    let (log, open) = (Rc::default(), Rc::new(Cell::new(false)));
    ui.set_covers(Box::new(Plain {
        sides: ui.cover_sides(),
        asked: VecDeque::new(),
        log: Rc::clone(&log),
        open: open.clone(),
    }));
    ui.advance(16);
    // Songs.
    ui.button(Button::Next, Press::Short);
    ui.button(Button::Next, Press::Short);
    ui.button(Button::Play, Press::Short);
    rest(&mut ui);

    // A song whose cover comes 64 ms late: the list stays until it is there,
    // and then Now Playing comes up with it.
    let list = ui.frame().to_vec();
    ui.button(Button::Play, Press::Short);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    for _ in 0..4 {
        assert!(!ui.advance(16), "held");
        assert!(ui.is_animating() && !ui.motion_began());
        assert_eq!(ui.frame(), list);
    }
    open.set(true);
    let mut ticks = 0;
    while !ui.motion_began() {
        ui.advance(5);
        ticks += 1;
        assert!(ticks < 12, "it begins before the wait is over");
    }
    assert_eq!(ui.frame(), list, "from the beginning");
    rest(&mut ui);
    let first = playing(&ui);
    assert_eq!(art(&ui), colour(first));

    // While it rests the next song's cover is asked for and made ready, so a
    // skip begins at once, with the cover in place and nothing standing in.
    assert!(log.borrow().len() >= 2, "{:?}", log.borrow());
    let before = log.borrow().len();
    ui.touch(Touch::Down, 190.0, 120.0);
    ui.advance(16);
    ui.touch(Touch::Move, 120.0, 120.0);
    ui.advance(16);
    assert!(ui.motion_began(), "no wait");
    let second = playing(&ui);
    assert_ne!(second, first);
    assert!(
        log.borrow()[..before].contains(&second),
        "it was asked for ahead"
    );
    ui.touch(Touch::Up, 120.0, 120.0);
    rest(&mut ui);
    assert_eq!(art(&ui), colour(second));

    // Back to the one before, by the key: in place, in the next frame.
    ui.command(Command::PreviousTrack);
    ui.advance(16);
    assert_eq!(playing(&ui), first);
    assert_eq!(art(&ui), colour(first));
    rest(&mut ui);

    // A cover that does not come: after a moment the screen goes on without
    // it, in the album's colour.
    open.set(false);
    for _ in 0..2 {
        ui.command(Command::NextTrack);
        ui.advance(16);
    }
    let third = playing(&ui);
    let mut held = 0;
    while ui.is_animating() {
        ui.advance(16);
        held += 16;
    }
    assert!((90..=140).contains(&held), "{held} ms");
    assert!(ui.frame() != list, "and it is drawn");
    assert_ne!(art(&ui), colour(third));
    // It takes its place when it comes, but not while anything moves.
    ui.touch(Touch::Down, 120.0, 4.0);
    ui.advance(16);
    open.set(true);
    for step in 1..=8 {
        ui.touch(Touch::Move, 120.0, 4.0 + 5.0 * step as f32);
        ui.advance(16);
    }
    ui.touch(Touch::Move, 120.0, 4.0);
    ui.touch(Touch::Up, 120.0, 4.0);
    rest(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    assert_eq!(art(&ui), colour(third));
}
