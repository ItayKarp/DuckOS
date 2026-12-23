//! Add Music: signing in, chats, songs and downloads. One test function,
//! because only one interface can exist at a time.
//!
//! The pictures are in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test add_music`

use std::cell::RefCell;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{BANNER_MS, HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::add_music::{
    Account, At, FAKE_ANSWER_MS, FAKE_SCAN_MS, FAKE_SONG_MS, Key, Stage, State, Trouble,
};
use dacos_ui_model::{
    AddMusic, App, Button, FakeAddMusic, FakePlayer, FakeWifi, Page, Press, Wifi, catalog,
};

/// The made-up source, with a hand on it from outside.
#[derive(Clone)]
struct Shared(Rc<RefCell<FakeAddMusic>>, Rc<State>);

impl Shared {
    fn with(&mut self, f: impl FnOnce(&mut FakeAddMusic)) {
        f(&mut self.0.borrow_mut());
        self.1 = Rc::new(self.0.borrow().state().clone());
    }
}

impl AddMusic for Shared {
    fn state(&self) -> &State {
        &self.1
    }
    fn sign_in(&mut self, source: &str, by_phone: bool) {
        self.with(|f| f.sign_in(source, by_phone));
    }
    fn answer(&mut self, source: &str, text: &str) {
        self.with(|f| f.answer(source, text));
    }
    fn stop_sign_in(&mut self, source: &str) {
        self.with(|f| f.stop_sign_in(source));
    }
    fn sign_out(&mut self, source: &str) {
        self.with(|f| f.sign_out(source));
    }
    fn look(&mut self, source: &str) {
        self.with(|f| f.look(source));
    }
    fn open(&mut self, at: &At) {
        self.with(|f| f.open(at));
    }
    fn more(&mut self) {
        self.with(|f| f.more());
    }
    fn pin(&mut self, at: &At, pinned: bool) {
        self.with(|f| f.pin(at, pinned));
    }
    fn follow(&mut self, at: &At, follows: bool) {
        self.with(|f| f.follow(at, follows));
    }
    fn fetch(&mut self, songs: &[Key]) {
        self.with(|f| f.fetch(songs));
    }
    fn remove(&mut self, song: &Key) {
        self.with(|f| f.remove(song));
    }
    fn clear(&mut self) {
        self.with(|f| f.clear());
    }
    fn ad_opened(&mut self, at: &At) {
        self.with(|f| f.ad_opened(at));
    }
    fn allow(&mut self, online: bool, battery_low: bool) {
        self.with(|f| f.allow(online, battery_low));
    }
    fn told(&mut self) {
        self.with(|f| f.told());
    }
    fn tick(&mut self, elapsed_ms: u32) {
        self.with(|f| f.tick(elapsed_ms));
    }
}

fn pass(ui: &mut Ui, ms: u64) {
    for _ in 0..ms.div_ceil(16) {
        ui.advance(16);
    }
}

fn settle(ui: &mut Ui) {
    pass(ui, TRANSITION_MS + 50);
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    ui.advance(16);
    settle(ui);
}

/// Taps the row with this title, which must be in sight.
fn choose(ui: &mut Ui, wanted: &str) {
    let at = row(ui, wanted).unwrap_or_else(|| panic!("no {wanted} in {:?}", titles(ui)));
    let two = list(ui).rows.iter().any(|r| !r.subtitle.is_empty());
    let height = if two { 54.0 } else { 44.0 };
    let top = if list(ui).large_title { 70.0 } else { 60.0 };
    tap(ui, 100.0, top + (at as f32 + 0.5) * height);
}

fn list(ui: &Ui) -> &dacos_ui_model::ListPage {
    match ui.app().page() {
        Page::List(list) => list,
        other => panic!("not a list: {other:?}"),
    }
}

fn titles(ui: &Ui) -> Vec<&str> {
    list(ui).rows.iter().map(|r| r.title.as_str()).collect()
}

fn row(ui: &Ui, title: &str) -> Option<usize> {
    list(ui).rows.iter().position(|r| r.title == title)
}

/// Presses a button until the focus is on the row with this title.
fn press_to(ui: &mut Ui, title: &str, button: Button) {
    for _ in 0..20 {
        if list(ui).rows[list(ui).focus].title == title {
            return;
        }
        ui.button(button, Press::Short);
        ui.advance(16);
    }
    panic!("never on {title}: {:?}", titles(ui));
}

/// Every picture that is not as it was, or all of them if they are blessed.
struct Pictures(Vec<String>);

impl Pictures {
    fn check(&mut self, ui: &Ui, name: &str) {
        let name = format!("add_music_{name}");
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
        let pixels = ui.frame().iter();
        let actual: Vec<u8> = pixels.flat_map(|&p| rgb565_to_rgb888(p)).collect();
        if std::env::var_os("DACOS_BLESS").is_some() {
            let file = BufWriter::new(File::create(&path).unwrap());
            let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&actual).unwrap();
            return;
        }
        let file = File::open(&path).unwrap_or_else(|_| panic!("no picture {name}"));
        let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
        let mut expected = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut expected).unwrap();
        if expected != actual {
            self.0.push(name);
        }
    }
}

#[test]
fn songs_are_chosen_from_a_chat_and_downloaded() {
    let mut pictures = Pictures(Vec::new());
    let mut wifi = FakeWifi::new();
    wifi.set_power(true);
    for _ in 0..40 {
        wifi.tick(100);
    }
    wifi.join("Corner Cafe", None);
    wifi.tick(5_000);
    let source = Shared(
        Rc::new(RefCell::new(FakeAddMusic::new())),
        Rc::new(FakeAddMusic::new().state().clone()),
    );
    let mut outside = source.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_wifi(Box::new(wifi))
        .with_add_music(Box::new(source));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);

    // Home, with the buttons.
    let at = row(&ui, "Add Music").unwrap();
    assert_eq!(titles(&ui)[at - 1..], ["Search", "Add Music", "Settings"]);
    for _ in 0..at {
        ui.button(Button::Next, Press::Short);
    }
    pass(&mut ui, 50);
    pictures.check(&ui, "on_home");
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(titles(&ui), ["Telegram"]);

    // Signing in with a code. Nobody scans it at first, and the listener
    // goes over to the phone number.
    choose(&mut ui, "Telegram");
    pictures.check(&ui, "sign_in");
    choose(&mut ui, "Sign In with a Code");
    assert!(ui.app().code().unwrap().link.is_none());
    pass(&mut ui, u64::from(FAKE_ANSWER_MS));
    assert!(ui.app().code().unwrap().link.is_some());
    pictures.check(&ui, "code");
    tap(&mut ui, 120.0, 300.0);
    let Page::Keyboard(typed) = ui.app().page() else {
        panic!("{:?}", ui.app().page());
    };
    assert_eq!(typed.text(), "+");
    pictures.check(&ui, "phone");
    // Back is out of it all.
    tap(&mut ui, 20.0, 40.0);
    assert_eq!(list(&ui).title, "Telegram");

    // This time the phone scans it: the chats come by themselves.
    choose(&mut ui, "Sign In with a Code");
    pass(&mut ui, u64::from(FAKE_ANSWER_MS + FAKE_SCAN_MS) + 100);
    settle(&mut ui);
    pass(&mut ui, u64::from(FAKE_ANSWER_MS));
    assert_eq!(titles(&ui)[..2], ["My Music Bot", "Saved Messages"]);
    pictures.check(&ui, "chats");

    // An ad is a mark at the top and no more. Touched, it is all there, and
    // its link is for the phone.
    choose(&mut ui, "Vinyl Rips & Oddities");
    pass(&mut ui, u64::from(FAKE_ANSWER_MS));
    pictures.check(&ui, "ad");
    assert_eq!(row(&ui, "Harbour Records"), None);
    tap(&mut ui, 157.0, 12.0);
    assert!(ui.app().code().is_some());
    pictures.check(&ui, "ad_open");
    tap(&mut ui, 120.0, 300.0);
    choose(&mut ui, "Options");
    pictures.check(&ui, "options");
    choose(&mut ui, "Get New Songs");
    tap(&mut ui, 20.0, 40.0);
    tap(&mut ui, 20.0, 40.0);
    pictures.check(&ui, "chats_auto");

    // One song with a tap; another is there already, and one cannot play.
    choose(&mut ui, "My Music Bot");
    pass(&mut ui, u64::from(FAKE_ANSWER_MS));
    pictures.check(&ui, "songs");
    choose(&mut ui, "Night Bus");
    pass(&mut ui, u64::from(FAKE_SONG_MS) / 2);
    pictures.check(&ui, "song_on_its_way");
    choose(&mut ui, "Voice of the Attic");
    assert_eq!(ui.app().add_music().unwrap().queue.len(), 1);

    // Scrolled down, more come.
    let before = list(&ui).rows.len();
    for _ in 0..3 {
        ui.touch(Touch::Down, 120.0, 280.0);
        ui.touch(Touch::Move, 120.0, 180.0);
        ui.touch(Touch::Move, 120.0, 80.0);
        ui.touch(Touch::Up, 120.0, 80.0);
        pass(&mut ui, 1_500);
    }
    assert!(list(&ui).rows.len() > before);
    pictures.check(&ui, "scrolled");

    // Several at a time, from the top again.
    tap(&mut ui, 20.0, 40.0);
    choose(&mut ui, "My Music Bot");
    pass(&mut ui, u64::from(FAKE_ANSWER_MS));
    choose(&mut ui, "Select Songs");
    pictures.check(&ui, "select_nothing_yet");
    let x = 100.0;
    let y = |n: f32| 60.0 + (n + 0.5) * 54.0;
    tap(&mut ui, x, y(3.0));
    tap(&mut ui, x, y(2.0));
    tap(&mut ui, x, y(2.0));
    pictures.check(&ui, "one_marked");
    press_to(&mut ui, "Copper", Button::Next);
    ui.button(Button::Play, Press::Short);
    pass(&mut ui, 50);
    pictures.check(&ui, "two_marked");
    // The row at the top does it for the buttons, and the button at the
    // bottom for a finger.
    press_to(&mut ui, "Download 2 Songs", Button::Previous);
    tap(&mut ui, 120.0, 295.0);
    let queue = &ui.app().add_music().unwrap().queue;
    let queue: Vec<&str> = queue.iter().map(|d| d.title.as_str()).collect();
    assert_eq!(queue, ["Clipper", "Copper"], "as they are listed");

    // What is being downloaded, one of which failed.
    outside.with(|f| {
        f.change(|state| {
            let mut failed = state.queue[0].clone();
            failed.key.song = "gone".into();
            failed.title = "Harbour Lights".into();
            failed.stage = Stage::Failed(Trouble::NoRoom(48));
            state.queue.push(failed);
        });
    });
    tap(&mut ui, 20.0, 40.0);
    tap(&mut ui, 20.0, 40.0);
    pictures.check(&ui, "root");
    choose(&mut ui, "All Downloads");
    pictures.check(&ui, "downloads");
    choose(&mut ui, "Harbour Lights");
    pictures.check(&ui, "failed");
    choose(&mut ui, "Remove");

    // All of them have come, which is said over another page.
    for _ in 0..3 {
        tap(&mut ui, 20.0, 40.0);
    }
    let done = |state: &State| state.queue.is_empty() && state.untold == 0;
    for _ in 0..u64::from(FAKE_SONG_MS) * 3 / 16 {
        if done(ui.app().add_music().unwrap()) {
            break;
        }
        ui.advance(16);
    }
    pass(&mut ui, 400);
    pictures.check(&ui, "message");
    tap(&mut ui, 120.0, 50.0);
    assert_eq!(list(&ui).title, "Songs");
    pass(&mut ui, BANNER_MS);

    // Signed out from the phone: the chat goes, and its page says why.
    tap(&mut ui, 20.0, 40.0);
    press_to(&mut ui, "Add Music", Button::Next);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    choose(&mut ui, "Telegram");
    choose(&mut ui, "My Music Bot");
    outside.with(|f| f.change(|state| state.sources[0].account = Account::Ended));
    settle(&mut ui);
    pictures.check(&ui, "signed_out_elsewhere");
    assert_eq!(list(&ui).title, "Telegram");

    // With the number, a wrong code and a password.
    choose(&mut ui, "Use Phone Number");
    let digit = |ui: &mut Ui, n: usize| {
        let (at, row) = if n == 0 {
            (1, 3)
        } else {
            ((n - 1) % 3, (n - 1) / 3)
        };
        tap(ui, 40.0 + at as f32 * 80.0, 159.0 + row as f32 * 45.0);
    };
    let next = |ui: &mut Ui| tap(ui, 200.0, 294.0);
    for n in [9, 7, 2, 5, 0, 0, 0, 0, 0] {
        digit(&mut ui, n);
    }
    pictures.check(&ui, "phone_typed");
    next(&mut ui);
    pictures.check(&ui, "phone_sent");
    pass(&mut ui, u64::from(FAKE_ANSWER_MS));
    for _ in 0..5 {
        digit(&mut ui, 0);
    }
    next(&mut ui);
    pass(&mut ui, u64::from(FAKE_ANSWER_MS));
    pictures.check(&ui, "wrong_code");
    for n in 1..6 {
        digit(&mut ui, n);
    }
    next(&mut ui);
    pass(&mut ui, u64::from(FAKE_ANSWER_MS));
    pictures.check(&ui, "password");
    tap(&mut ui, 108.0, 159.0);
    next(&mut ui);
    pass(&mut ui, u64::from(FAKE_ANSWER_MS) + 400);
    assert_eq!(list(&ui).title, "Telegram");
    assert!(row(&ui, "My Music Bot").is_some());
    assert!(pictures.0.is_empty(), "{:#?}", pictures.0);
}
