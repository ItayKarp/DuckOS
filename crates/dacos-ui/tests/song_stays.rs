//! The song on a screen that went off: what it looks like, and that
//! it is drawn once a song, whatever else goes on.
//!
//! One test: the toolkit allows one interface a process. To accept new images:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test song_stays`

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{HEIGHT, Touch, Ui, WAKE_MS, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::battery::{Charge, Gauge};
use dacos_ui_model::catalog::{Album, AlbumId, Artist, Catalog, Track};
use dacos_ui_model::covers::{Cover, Covers, Sides, Size};
use dacos_ui_model::{App, Button, FakePlayer, Press};

fn catalog() -> Catalog {
    let artists = ["The Painters", "נעמי שמר", "Nobody"];
    let titles = [
        "Bright Song",
        "ירושלים של זהב",
        "A Song Whose Name Goes On for Longer Than the Screen Is Wide",
    ];
    let artist = |(n, name): (usize, &&str)| Artist {
        id: n as u32 + 1,
        name: name.to_string(),
    };
    let album = |n: u32| Album {
        id: n,
        artist: n,
        title: format!("Album {n}"),
        year: 2020,
        tint: [60, 120, 200],
    };
    let track = |(n, title): (usize, &&str)| Track {
        id: n as u32 + 1,
        album: n as u32 + 1,
        artist: n as u32 + 1,
        title: title.to_string(),
        duration_s: 200,
        number: 1001,
    };
    Catalog::new(
        artists.iter().enumerate().map(artist).collect(),
        (1..=3).map(album).collect(),
        titles.iter().enumerate().map(track).collect(),
        Vec::new(),
    )
}

/// The charge, and whether the cable is in; known at once.
struct Says(Rc<Cell<(u8, bool)>>);

impl Gauge for Says {
    fn read(&mut self) -> Option<Charge> {
        let (percent, plugged) = self.0.get();
        Some(Charge { percent, plugged })
    }

    fn changed(&mut self) -> bool {
        true
    }
}

type Asked = Rc<RefCell<VecDeque<(AlbumId, Size)>>>;

/// Paints covers, but only hands over the first album's unless `open`.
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
        let open = *self.open.borrow();
        let mut asked = self.asked.borrow_mut();
        let at = asked.iter().position(|&(album, _)| open || album == 1)?;
        let (album, size) = asked.remove(at)?;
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

/// Lets `ms` go by at the pace of a dark screen. How many pictures it drew.
fn pictures(ui: &mut Ui, ms: u32) -> usize {
    (0..ms / 20).filter(|_| ui.advance(20)).count()
}

fn titled(ui: &Ui) -> String {
    ui.app().now_playing().unwrap().title
}

/// Power on the song: it goes over into Now Playing, where it was left, and
/// the light comes up with it. Leaves the screen with the song on it again.
fn wakes_smoothly(ui: &mut Ui, song: &[u16]) {
    ui.button(Button::Power, Press::Short);
    assert!(ui.app().screen_on());
    assert_eq!(ui.waking(), Some(0.0), "as low as it was");
    let (mut light, mut frames) = (0.0, 0);
    while let Some(risen) = ui.waking() {
        assert!(risen >= light && risen < 1.0 && ui.is_animating());
        light = risen;
        assert!(ui.advance(15), "every frame is another");
        frames += 1;
        if frames == 6 {
            // The cover is on its way up, there once, between the two texts.
            check(ui, "song_stays_waking");
        }
    }
    assert_eq!(frames, WAKE_MS / 15);
    assert!(light > 0.99, "no jump at the end: {light}");
    pictures(ui, 100);
    let page = ui.frame().to_vec();
    assert!(page != song && !ui.is_animating());

    // The same again, with Power pressed once more half way: the song is
    // back at once, whole, and that is the one picture.
    ui.button(Button::Power, Press::Short);
    assert!(ui.advance(20) && ui.frame() == song);
    ui.button(Button::Power, Press::Short);
    assert!(pictures(ui, 200) == 10 && ui.waking().is_some());
    ui.button(Button::Power, Press::Short);
    assert_eq!(ui.waking(), None);
    assert_eq!(pictures(ui, 2_000), 1);
    assert!(ui.frame() == song && ui.shows_song());
}

/// A finger on the right edge of the song takes the light along, and nothing
/// else does. The picture is not drawn again for it.
fn slides_the_light(ui: &mut Ui, kept: &RefCell<Vec<u8>>) {
    let picture = ui.frame().to_vec();
    let mut go = |way: &[(f32, f32)]| {
        ui.touch(Touch::Down, way[0].0, way[0].1);
        for &(x, y) in &way[1..] {
            ui.touch(Touch::Move, x, y);
            assert!(!ui.advance(20), "no picture for the light");
        }
        let &(x, y) = way.last().unwrap();
        ui.touch(Touch::Up, x, y);
        assert_eq!(pictures(ui, 200), 0);
        assert!(ui.shows_song() && !ui.app().screen_on());
        ui.app().song_light()
    };
    // A tap, a finger across, one that trembles, and one that is not on the
    // edge, also if it gets there.
    assert_eq!(go(&[(230.0, 100.0)]), 0);
    assert_eq!(go(&[(230.0, 200.0), (180.0, 190.0), (180.0, 60.0)]), 0);
    assert_eq!(go(&[(230.0, 200.0), (231.0, 192.0)]), 0);
    assert_eq!(go(&[(120.0, 250.0), (120.0, 100.0), (235.0, 40.0)]), 0);
    assert!(kept.borrow().is_empty());

    // Up: from where it began to slide, so without a jump. Off the edge it
    // is still the light's.
    assert_eq!(go(&[(230.0, 250.0), (230.0, 238.0)]), 0);
    assert_eq!(go(&[(230.0, 250.0), (230.0, 238.0), (150.0, 138.0)]), 50);
    assert_eq!(go(&[(225.0, 100.0), (225.0, 111.0), (225.0, 131.0)]), 40);
    assert_eq!(*kept.borrow(), [50, 40], "once a finger");
    // No further than either end.
    assert_eq!(go(&[(230.0, 300.0), (230.0, 280.0), (230.0, 0.0)]), 100);
    assert_eq!(go(&[(230.0, 10.0), (230.0, 30.0), (230.0, 319.0)]), 0);
    assert_eq!(go(&[(230.0, 200.0), (230.0, 180.0), (230.0, 80.0)]), 50);
    assert_eq!(ui.app().brightness(), 75, "that of the screen in use");

    // Power with the finger still there: the light goes from the song's to
    // the screen's, and what the finger does next is nobody's.
    kept.borrow_mut().clear();
    ui.touch(Touch::Down, 230.0, 200.0);
    ui.touch(Touch::Move, 230.0, 180.0);
    ui.touch(Touch::Move, 230.0, 200.0);
    ui.button(Button::Power, Press::Short);
    assert_eq!(*kept.borrow(), [40]);
    assert_eq!(ui.waking_light(), Some(40));
    let page = ui.app().page().clone();
    ui.touch(Touch::Move, 230.0, 20.0);
    ui.touch(Touch::Up, 230.0, 20.0);
    let mut light = 40;
    while let Some(now) = ui.waking_light() {
        assert!((light..=ui.app().light()).contains(&now));
        light = now;
        ui.advance(15);
    }
    assert!(light >= 74 && *ui.app().page() == page);
    assert_eq!(ui.app().song_light(), 40);
    // The other way round: a song that is brighter than the screen.
    ui.button(Button::Power, Press::Short);
    pictures(ui, 100);
    ui.touch(Touch::Down, 230.0, 300.0);
    ui.touch(Touch::Move, 230.0, 280.0);
    ui.touch(Touch::Up, 230.0, 160.0);
    assert_eq!(ui.app().song_light(), 100, "lifted further on");
    ui.button(Button::Power, Press::Short);
    let mut light = 100;
    while let Some(now) = ui.waking_light() {
        assert!((ui.app().light()..=light).contains(&now));
        light = now;
        ui.advance(15);
    }
    assert!(light <= ui.app().light() + 1);
    // On a lit screen the edge is not the song's.
    ui.touch(Touch::Down, 230.0, 200.0);
    ui.touch(Touch::Move, 230.0, 180.0);
    ui.touch(Touch::Up, 230.0, 180.0);
    assert_eq!(ui.app().song_light(), 100);
    pictures(ui, 1_000);
    ui.button(Button::Power, Press::Short);
    pictures(ui, 100);
    assert!(ui.frame() == picture);
}

#[test]
fn the_song_is_drawn_once_on_a_dark_screen() {
    let kept = Rc::new(RefCell::new(Vec::new()));
    let told = kept.clone();
    let battery = Rc::new(Cell::new((82, false)));
    let app = App::new(catalog(), Box::new(FakePlayer::new()))
        .with_battery(Box::new(Says(battery.clone())))
        .with_screen_off_after(Some(15), Box::new(|_| ()))
        .with_song_staying(true, Box::new(|_| ()))
        .with_song_light(0, Box::new(move |level| told.borrow_mut().push(level)));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:41", 82);
    let open = Rc::new(RefCell::new(false));
    ui.set_covers(Box::new(Painter {
        sides: ui.cover_sides(),
        asked: Asked::default(),
        open: open.clone(),
    }));
    for _ in 0..10 {
        let list = ui.app().page().list().unwrap();
        if list.rows[list.focus].title == "Songs" {
            break;
        }
        ui.button(Button::Next, Press::Short);
    }
    ui.button(Button::Play, Press::Short);
    pictures(&mut ui, 1_000);
    ui.button(Button::Play, Press::Short);
    pictures(&mut ui, 1_000);
    assert!(ui.app().player_state().playing);
    let lit = ui.frame().to_vec();

    // It goes off and the song stays. Nothing is drawn again: not for the
    // time, a finger, the volume, a pause or the battery.
    pictures(&mut ui, 14_100);
    assert!(!ui.app().screen_on() && ui.shows_song());
    let mut seen = vec![titled(&ui)];
    let picture = ui.frame().to_vec();
    assert_ne!(picture, lit);
    ui.touch(Touch::Down, 120.0, 160.0);
    ui.touch(Touch::Up, 120.0, 160.0);
    ui.button(Button::VolumeUp, Press::Short);
    battery.set((40, false));
    ui.button(Button::Play, Press::Short);
    assert_eq!(pictures(&mut ui, 2_000), 0);
    ui.button(Button::Play, Press::Short);
    assert_eq!(pictures(&mut ui, 30_000), 0);
    assert!(!ui.app().screen_on() && ui.frame() == picture);
    battery.set((82, false));
    check(
        &ui,
        &format!("song_stays_{}", ui.app().player_state().track.unwrap()),
    );

    wakes_smoothly(&mut ui, &picture);
    slides_the_light(&mut ui, &kept);
    // But for the cable: it is seen at once to charge, and not to.
    battery.set((82, true));
    assert_eq!(pictures(&mut ui, 5_000), 1);
    assert!(ui.frame() != picture);
    battery.set((82, false));
    assert_eq!(pictures(&mut ui, 5_000), 1);
    assert!(ui.frame() == picture);

    // A skip is seen at once, also when the new song's cover takes long: it
    // is drawn without, and the song before does not stay.
    let track = ui.app().player_state().track.unwrap();
    assert_eq!(ui.dark_song(), Some((track, false)));
    ui.button(Button::Next, Press::Short);
    let track = ui.app().player_state().track.unwrap();
    assert_eq!(pictures(&mut ui, 380), 0);
    assert_eq!(pictures(&mut ui, 60), 1);
    assert_eq!(ui.dark_song(), Some((track, true)));
    let bare = ui.frame().to_vec();
    assert!(bare != picture);
    check(&ui, &format!("song_stays_{track}"));
    assert_eq!(pictures(&mut ui, 20_000), 0);
    // Once more when the cover is there, if it has one.
    *open.borrow_mut() = true;
    let again = usize::from(track != 3);
    assert_eq!(pictures(&mut ui, 20_000), again);
    assert_eq!(ui.frame() != bare, again == 1);
    assert_eq!(ui.dark_song(), Some((track, false)));
    seen.push(titled(&ui));
    check(&ui, &format!("song_stays_{track}_covered"));
    ui.button(Button::Next, Press::Short);
    assert_eq!(pictures(&mut ui, 20_000), 1);
    seen.push(titled(&ui));
    check(
        &ui,
        &format!("song_stays_{}", ui.app().player_state().track.unwrap()),
    );
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 3, "all three songs");

    // Power: back to where it was, and then the song again at once.
    let picture = ui.frame().to_vec();
    ui.button(Button::Power, Press::Short);
    pictures(&mut ui, 1_000);
    assert!(ui.app().screen_on() && !ui.shows_song());
    ui.button(Button::Power, Press::Short);
    assert!(ui.advance(20) && ui.frame() == picture);
    // Paused, it is dark altogether; also if Power comes after the pause.
    ui.button(Button::Play, Press::Short);
    assert_eq!(pictures(&mut ui, 30_000), 1);
    assert!(!ui.shows_song() && ui.frame().iter().all(|&p| p == 0));
    ui.button(Button::Power, Press::Short);
    pictures(&mut ui, 1_000);
    ui.button(Button::Power, Press::Short);
    assert_eq!(pictures(&mut ui, 30_000), 1);
    assert!(!ui.shows_song() && ui.frame().iter().all(|&p| p == 0));
    ui.button(Button::Power, Press::Short);
    pictures(&mut ui, 1_000);

    // Where it is switched on.
    while ui.app().depth() > 1 {
        ui.button(Button::Play, Press::Long);
        pictures(&mut ui, 500);
    }
    for title in ["Settings", "Display"] {
        for _ in 0..30 {
            let list = ui.app().page().list().unwrap();
            if list.rows[list.focus].title == title {
                break;
            }
            let at = list.rows.iter().position(|r| r.title == title).unwrap();
            let way = if at < list.focus {
                Button::Previous
            } else {
                Button::Next
            };
            ui.button(way, Press::Short);
        }
        ui.button(Button::Play, Press::Short);
        pictures(&mut ui, 1_000);
    }
    check(&ui, "song_stays_setting");
}
