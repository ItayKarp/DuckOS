//! The song on a dark screen, with a message about a new version showing at
//! the moment the screen goes off. One test function, because only one
//! interface can exist at a time.

use dacos_ui::{BANNER_MS, Ui, WAKE_MS};
use dacos_ui_model::{
    App, Button, Command, FakeClock, FakePlayer, FakeUpdates, FakeWifi, Page, Press, Wifi, catalog,
};

fn pass(ui: &mut Ui, ms: u64) {
    for _ in 0..ms.div_ceil(16) {
        ui.advance(16);
    }
}

#[test]
fn a_message_is_not_left_on_the_dark_screen() {
    const OFF_AFTER_S: u32 = 6;
    let mut wifi = FakeWifi::new();
    wifi.set_power(true);
    for _ in 0..40 {
        wifi.tick(100);
    }
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_wifi(Box::new(wifi))
        .with_updates(Box::new(FakeUpdates::new()))
        .with_screen_off_after(Some(OFF_AFTER_S), Box::new(|_| ()))
        .with_song_staying(true, Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_battery(82);
    // A song plays, and the listener is in Songs again.
    for _ in 0..6 {
        ui.button(Button::Next, Press::Short);
    }
    ui.button(Button::Play, Press::Short);
    pass(&mut ui, 400);
    ui.button(Button::Play, Press::Short);
    pass(&mut ui, 400);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    ui.command(Command::Back);

    // Left alone, with nothing to say: what the dark screen looks like.
    let off = u64::from(OFF_AFTER_S) * 1_000 + 100;
    pass(&mut ui, off);
    assert!(ui.shows_song());
    let dark = ui.frame().to_vec();

    // A network is joined, and the message comes just before it goes dark.
    ui.command(Command::ToggleScreen);
    pass(&mut ui, WAKE_MS + 50);
    let list = ui.frame().to_vec();
    ui.command(Command::Back);
    pass(&mut ui, 400);
    let find = |ui: &Ui, title: &str| {
        let list = ui.app().page().list().unwrap();
        let row = list.rows.iter().position(|r| r.title == title).unwrap();
        (row, list.focus)
    };
    let choose = |ui: &mut Ui, title: &str| {
        let (row, focus) = find(ui, title);
        for _ in focus..row {
            ui.button(Button::Next, Press::Short);
        }
        for _ in row..focus {
            ui.button(Button::Previous, Press::Short);
        }
        ui.button(Button::Play, Press::Short);
        pass(ui, 400);
    };
    choose(&mut ui, "Settings");
    choose(&mut ui, "Wi-Fi");
    choose(&mut ui, "Corner Cafe");
    pass(&mut ui, 3_200);
    assert!(ui.app().updates().unwrap().offer.is_some());
    assert!(!ui.app().updates().unwrap().untold, "it is being said");
    let left = off - 3_600;
    assert!(left < BANNER_MS, "it would still be there");
    pass(&mut ui, left);
    assert!(ui.shows_song());
    assert!(ui.frame() == dark, "the same picture");

    // Nor does it come back with the light, or go on being drawn meanwhile.
    for _ in 0..500 {
        assert!(!ui.advance(16));
    }
    ui.command(Command::ToggleScreen);
    pass(&mut ui, WAKE_MS + 50);
    assert!(!ui.shows_song());
    assert!(ui.frame() != dark && ui.frame() != list);
    let woken = ui.frame().to_vec();
    pass(&mut ui, 2_000);
    assert!(ui.frame() == woken, "nothing comes or goes");
}
