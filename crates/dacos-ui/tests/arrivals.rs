//! Music that comes while DACOS runs: it is in the lists between one frame
//! and the next, and what the listener sees, touches and hears stays put.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};

use dacos_ui::{Touch, Ui};
use dacos_ui_model::catalog::{Album, AlbumId, Artist, Track};
use dacos_ui_model::covers::{Cover, Covers, Sides, Size};
use dacos_ui_model::{App, Arrival, Button, Catalog, Command, FakePlayer, Mixes, Page, Press};

/// The album new songs are on.
const NEW: AlbumId = 50;

/// Forty songs on ten albums, and `more` on one that sorts before them all.
fn library(more: &[&str]) -> Catalog {
    let mut titles: Vec<(u32, AlbumId, String)> = (1..=40)
        .map(|n| (n, (n - 1) / 4 + 1, format!("Song {n:02}")))
        .collect();
    let new = more.iter().enumerate();
    titles.extend(new.map(|(n, title)| (100 + n as u32, NEW, title.to_string())));
    titles.sort_by(|a, b| a.2.cmp(&b.2));
    let new_album = (!more.is_empty()).then_some(NEW);
    Catalog::new(
        vec![Artist {
            id: 1,
            name: "The Band".into(),
        }],
        new_album
            .into_iter()
            .chain(1..=10)
            .map(|id| Album {
                id,
                artist: 1,
                title: format!("Album {id:02}"),
                year: 2000,
                tint: [60, 120, 200],
            })
            .collect(),
        titles
            .into_iter()
            .map(|(id, album, title)| Track {
                id,
                album,
                artist: 1,
                title,
                duration_s: 200,
                number: id,
            })
            .collect(),
        Vec::new(),
    )
}

/// Has covers for the albums in `painted`.
struct Painter {
    sides: Sides,
    painted: Rc<RefCell<HashSet<AlbumId>>>,
    asked: VecDeque<(AlbumId, Size)>,
}

impl Covers for Painter {
    fn ask(&mut self, album: AlbumId, size: Size) {
        self.asked.push_back((album, size));
    }

    fn take(&mut self) -> Option<(AlbumId, Size, Option<Cover>)> {
        let (album, size) = self.asked.pop_front()?;
        let side = match size {
            Size::Thumb => self.sides.thumb,
            Size::Full => self.sides.full,
        };
        let cover = self.painted.borrow().contains(&album).then(|| Cover {
            pixels: vec![0xf800; side * side],
        });
        Some((album, size, cover))
    }
}

type Painted = Rc<RefCell<HashSet<AlbumId>>>;

fn start() -> (Ui, Sender<Arrival>, Painted) {
    let (send, news) = channel();
    let app = App::new(library(&[]), Box::new(FakePlayer::new())).with_arrivals(Box::new(news));
    let mut ui = Ui::new(app).unwrap();
    let painted = Painted::default();
    ui.set_covers(Box::new(Painter {
        sides: ui.cover_sides(),
        painted: painted.clone(),
        asked: VecDeque::new(),
    }));
    settle(&mut ui);
    (ui, send, painted)
}

fn settle(ui: &mut Ui) {
    for _ in 0..60 {
        ui.advance(16);
    }
}

fn press(ui: &mut Ui, button: Button) {
    ui.walk(button, Press::Short);
    settle(ui);
}

/// Opens a list from Home.
fn open(ui: &mut Ui, title: &str) {
    while ui.app().depth() > 1 {
        ui.command(Command::Back);
        settle(ui);
    }
    while ui.app().page().list().unwrap().focus > 0 {
        press(ui, Button::Previous);
    }
    while focused(ui) != title {
        let at = ui.app().page().list().unwrap().focus;
        press(ui, Button::Next);
        assert_ne!(ui.app().page().list().unwrap().focus, at, "no {title}");
    }
    press(ui, Button::Play);
    assert_eq!(ui.app().page().list().unwrap().title, title);
}

fn focused(ui: &Ui) -> String {
    let list = ui.app().page().list().unwrap();
    list.rows[list.focus].title.clone()
}

/// The screen is not as it was. A few pixels at the edge of an arrow may
/// come out another shade when only a part of the screen is drawn again.
fn moved(ui: &Ui, before: &[u16]) -> bool {
    let other = ui.frame().iter().zip(before).filter(|(a, b)| a != b);
    other.count() > 8
}

fn first_row(ui: &Ui) -> String {
    ui.app().page().list().unwrap().rows[0].title.clone()
}

fn come(send: &Sender<Arrival>, songs: &[&str], albums: &[AlbumId]) {
    let catalog = library(songs);
    let albums = albums.to_vec();
    let mixes = Mixes::Same;
    let arrival = Arrival {
        catalog,
        albums,
        mixes,
    };
    send.send(arrival).unwrap();
}

#[test]
fn songs_come_in_without_disturbing_anything() {
    let (mut ui, send, painted) = start();

    // At the top of a list a song that belongs there is seen at once.
    open(&mut ui, "Songs");
    ui.touch(Touch::Down, 120.0, 120.0);
    ui.touch(Touch::Up, 120.0, 40.0);
    settle(&mut ui);
    ui.command(Command::Back);
    settle(&mut ui);
    open(&mut ui, "Songs");
    let before = ui.frame().to_vec();
    come(&send, &["A Song"], &[NEW]);
    settle(&mut ui);
    assert_eq!(first_row(&ui), "A Song");
    assert!(moved(&ui, &before), "it can be seen");

    // Further down nothing moves: the same rows in the same places, the
    // focus on the same song.
    for _ in 0..20 {
        press(&mut ui, Button::Next);
    }
    let (before, on) = (ui.frame().to_vec(), focused(&ui));
    come(&send, &["A Song", "Another", "Any Other"], &[NEW]);
    settle(&mut ui);
    assert_eq!(focused(&ui), on);
    assert_eq!(ui.app().page().list().unwrap().rows.len(), 43);
    assert!(!moved(&ui, &before), "nothing on screen has moved");

    // Not under a finger: the row it is on is the one that is pressed.
    let under = |ui: &Ui| ui.app().page().list().unwrap().rows.len();
    ui.touch(Touch::Down, 120.0, 150.0);
    come(&send, &["A Song"], &[NEW]);
    // Not for so long that it holds the song, which opens its menu.
    for _ in 0..12 {
        ui.advance(16);
    }
    assert_eq!(under(&ui), 43, "not while the finger is down");
    ui.touch(Touch::Up, 120.0, 150.0);
    let chosen = ui.app().player_state().track;
    assert!(chosen.is_some(), "a song was chosen");
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);

    // The song goes on, in its queue, under the same name; and the list it
    // was chosen from has been made anew behind it.
    assert_eq!(ui.app().player_state().track, chosen);
    assert!(ui.app().player_state().playing);
    assert_eq!(ui.app().player_state().queue_len, 43);
    let title = ui.app().now_playing().unwrap().title;
    assert_eq!(
        ui.app().catalog().track(chosen.unwrap()).unwrap().title,
        title
    );
    ui.command(Command::Back);
    settle(&mut ui);
    assert_eq!(under(&ui), 41);

    // The list under an open album: gone back to, it is where it was left.
    open(&mut ui, "Albums");
    for _ in 0..7 {
        press(&mut ui, Button::Next);
    }
    let (albums, on) = (ui.frame().to_vec(), focused(&ui));
    press(&mut ui, Button::Play);
    assert_eq!(ui.app().page().list().unwrap().title, on);
    let songs = ui.app().page().list().unwrap().rows.clone();
    come(&send, &[], &[]);
    settle(&mut ui);
    assert_eq!(
        ui.app().page().list().unwrap().rows,
        songs,
        "the same album"
    );
    ui.command(Command::Back);
    settle(&mut ui);
    assert_eq!(focused(&ui), on);
    assert_eq!(first_row(&ui), "Album 01", "the new one has gone again");
    assert!(!moved(&ui, &albums), "and nothing has moved");

    // An album whose cover came with a new song shows it, on Now Playing
    // too, where the song that plays has been without one.
    ui.command(Command::Back);
    settle(&mut ui);
    ui.command(Command::Up);
    open(&mut ui, "Songs");
    press(&mut ui, Button::Play);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    settle(&mut ui);
    let bare = ui.frame().to_vec();
    let album = ui.app().now_playing().unwrap().album_id;
    painted.borrow_mut().insert(album);
    settle(&mut ui);
    let red = |frame: &[u16]| frame.iter().filter(|&&p| p == 0xf800).count();
    assert_eq!(red(ui.frame()), red(&bare), "nobody knows of it yet");
    come(&send, &[], &[album]);
    settle(&mut ui);
    assert!(red(ui.frame()) > 5_000, "{} red pixels", red(ui.frame()));
    ui.command(Command::Back);
    settle(&mut ui);
    assert!(red(ui.frame()) > 500, "in the list as well");
    // A new day's mixes, while Home is on screen: they are seen at once, and
    // the song plays on. Not under a finger, as with songs.
    ui.command(Command::Back);
    settle(&mut ui);
    assert_eq!(ui.app().depth(), 1);
    let (home, playing) = (ui.frame().to_vec(), ui.app().player_state().track);
    let mut mix = dacos_ui_model::catalog::demo().mixes()[0].clone();
    mix.title = "Tomorrow".into();
    mix.tracks = vec![1, 2, 3];
    let c = library(&[]);
    let (artists, albums, tracks) = (c.artists(), c.albums(), c.tracks());
    let arrival = Arrival {
        catalog: Catalog::new(
            artists.to_vec(),
            albums.to_vec(),
            tracks.to_vec(),
            vec![mix],
        ),
        albums: Vec::new(),
        mixes: Mixes::NewDay,
    };
    ui.touch(Touch::Down, 120.0, 150.0);
    send.send(arrival).unwrap();
    for _ in 0..12 {
        ui.advance(16);
    }
    let there = |ui: &Ui| {
        let rows = &ui.app().page().list().unwrap().rows;
        rows.iter().any(|row| row.title == "Tomorrow")
    };
    assert!(!there(&ui), "not while the finger is down");
    // It moves, so that no row is pressed, and the page goes back to its top.
    ui.touch(Touch::Move, 120.0, 200.0);
    ui.touch(Touch::Up, 120.0, 200.0);
    settle(&mut ui);
    settle(&mut ui);
    assert!(there(&ui));
    assert!(moved(&ui, &home), "it can be seen");
    assert_eq!(ui.app().player_state().track, playing);
}
