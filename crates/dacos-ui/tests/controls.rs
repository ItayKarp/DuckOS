//! The pull-down panel and the Bluetooth pages behind it: a swipe down from
//! the top edge of any screen brings the panel down, a round button there is
//! the switch and a row the way into the Bluetooth page, and there a device is connected to,
//! looked at and forgotten, by touch and with the buttons.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use dacos_ui::{PULL_BAND, TRANSITION_MS, Touch, Ui};
use dacos_ui_model::bluetooth::{FAKE_CONNECT_MS, FAKE_POWER_ON_MS, Link, Power};
use dacos_ui_model::{App, Button, Command, FakeBluetooth, FakePlayer, Page, Press, catalog};

/// Lets a transition, or a list that was flicked, come to rest.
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

fn press(ui: &mut Ui, button: Button) {
    ui.button(button, Press::Short);
    ui.advance(16);
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

/// A finger down at `from`, across to `to` in eight steps a frame apart, and
/// up again.
fn swipe(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    ui.touch(Touch::Down, from.0, from.1);
    ui.advance(16);
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        ui.touch(
            Touch::Move,
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
        );
        ui.advance(16);
    }
    ui.touch(Touch::Up, to.0, to.1);
    settle(ui);
}

/// The same picture, but for a few pixels on the slanted edge of an icon:
/// the toolkit does not always draw those alike when it draws only a part
/// of the screen again.
fn same(a: &[u16], b: &[u16]) -> bool {
    a.iter().zip(b).filter(|(a, b)| a != b).count() <= 8
}

fn panel_down(ui: &Ui) -> bool {
    matches!(ui.app().page(), Page::Controls(_))
}

fn title(ui: &Ui) -> &str {
    match ui.app().page() {
        Page::List(list) => &list.title,
        _ => "",
    }
}

fn row_titles(ui: &Ui) -> Vec<&str> {
    let list = ui.app().page().list();
    list.map_or(Vec::new(), |l| {
        l.rows.iter().map(|r| r.title.as_str()).collect()
    })
}

fn focus(ui: &Ui) -> usize {
    ui.app().page().list().expect("a page with rows").focus
}

fn connected(ui: &Ui) -> Option<&str> {
    ui.app().bluetooth().connected().map(|d| d.name.as_str())
}

// Where things are on the panel, in screen pixels: the round Bluetooth
// button, the list's first row (the way to the Bluetooth page), the handle.
const SWITCH: (f32, f32) = (42.0, 64.0);
const TILE: (f32, f32) = (120.0, 188.0);
const HANDLE: (f32, f32) = (120.0, 310.0);
/// The middle of the first device on the list, and of what shows of the second.
const QUICK_1: (f32, f32) = (120.0, 245.0);
const QUICK_2: (f32, f32) = (120.0, 282.0);
// And on a page: where its rows start, and the two heights a row has.
const ROWS_TOP: f32 = 56.0;
const ROW: f32 = 44.0;
const TALL_ROW: f32 = 54.0;

/// The middle of row `index` of a page that is not scrolled.
fn row(index: usize, height: f32) -> (f32, f32) {
    (120.0, ROWS_TOP + (index as f32 + 0.5) * height)
}

#[test]
fn the_panel_is_pulled_down_and_bluetooth_is_used() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_bluetooth(Box::new(FakeBluetooth::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.advance(16);

    // A swipe down that begins on the list is the list's own business.
    swipe(&mut ui, (120.0, 120.0), (122.0, 230.0));
    assert!(!panel_down(&ui));
    assert_eq!(ui.app().depth(), 1);
    // So is one that begins just under the band at the top.
    swipe(&mut ui, (120.0, PULL_BAND + 2.0), (122.0, 160.0));
    assert!(!panel_down(&ui));

    // From the top edge it takes the panel along, once it is no tap.
    let home = ui.frame().to_vec();
    ui.touch(Touch::Down, 120.0, 6.0);
    ui.advance(16);
    ui.touch(Touch::Move, 120.0, 12.0);
    ui.advance(16);
    assert!(!panel_down(&ui), "6 pixels may yet be a tap");
    ui.touch(Touch::Move, 121.0, 40.0);
    assert!(panel_down(&ui), "34 pixels has hold of it");
    assert!(ui.advance(16));
    let a_little = ui.frame().to_vec();
    assert!(a_little != home);
    // (The panel itself is drawn on the second frame, unseen as yet.)
    ui.advance(16);
    assert!(same(ui.frame(), &a_little));
    // It is where the finger is: still while that rests, further when it
    // goes on, and back to the same place when it comes back.
    assert!(!ui.advance(16), "a finger at rest needs no new frame");
    assert!(!ui.is_animating());
    ui.touch(Touch::Move, 122.0, 120.0);
    assert!(ui.advance(16));
    assert!(ui.frame() != a_little);
    ui.touch(Touch::Move, 122.0, 40.0);
    assert!(ui.advance(16));
    assert!(same(ui.frame(), &a_little));
    // Let go there it goes back up, and Home is as it was.
    ui.advance(200);
    ui.touch(Touch::Up, 122.0, 40.0);
    assert!(ui.is_animating());
    settle(&mut ui);
    assert!(!panel_down(&ui), "that was no more than a peek");
    assert_eq!(ui.app().depth(), 1);
    assert!(same(ui.frame(), &home));
    // Let go further down, it goes the rest of the way by itself.
    ui.touch(Touch::Down, 120.0, 6.0);
    ui.advance(16);
    ui.touch(Touch::Move, 124.0, 120.0);
    ui.advance(200);
    ui.touch(Touch::Up, 124.0, 120.0);
    assert!(ui.is_animating());
    settle(&mut ui);
    assert!(panel_down(&ui));
    assert_eq!(ui.app().depth(), 2);
    // Pulling again does nothing more.
    swipe(&mut ui, (120.0, 6.0), (120.0, 120.0));
    assert_eq!(ui.app().depth(), 2);

    // A tap on the round mark turns Bluetooth on, and stays on the panel.
    assert_eq!(ui.app().bluetooth().power, Power::Off);
    tap(&mut ui, SWITCH.0, SWITCH.1);
    assert_ne!(ui.app().bluetooth().power, Power::Off);
    assert!(panel_down(&ui));
    ui.advance(FAKE_POWER_ON_MS);
    assert_eq!(ui.app().bluetooth().power, Power::On);
    assert_eq!(ui.app().bluetooth().devices.len(), 2);

    // The devices are right under that row: a tap connects to one. It goes
    // to the top, where a tap lets it go.
    assert_eq!(
        row_titles(&ui)[6..8],
        ["Kitchen Speaker", "Old Earbuds"],
        "after the buttons, the bar and the way in"
    );
    tap(&mut ui, QUICK_1.0, QUICK_1.1);
    ui.advance(FAKE_CONNECT_MS);
    assert_eq!(connected(&ui), Some("Kitchen Speaker"));
    tap(&mut ui, QUICK_1.0, QUICK_1.1);
    assert_eq!(connected(&ui), None);
    assert!(panel_down(&ui), "all of it without leaving the panel");
    // A sideways swipe across a device is not a tap on it.
    swipe(&mut ui, (30.0, QUICK_2.1), (170.0, QUICK_2.1 + 3.0));
    assert!(panel_down(&ui));
    assert_eq!(ui.app().bluetooth().devices[1].link, Link::Paired);

    // By now the search has found all five, more than fit: a swipe up on
    // them scrolls. One that begins on the buttons puts the panel away.
    ui.advance(6_000);
    assert_eq!(ui.app().bluetooth().devices.len(), 5);
    swipe(&mut ui, (120.0, 240.0), (118.0, 130.0));
    assert!(panel_down(&ui), "that scrolled the devices");
    swipe(&mut ui, (120.0, 180.0), (118.0, 285.0));
    ui.advance(16);
    swipe(&mut ui, (120.0, 130.0), (118.0, 60.0));
    assert!(!panel_down(&ui), "up from the buttons");
    swipe(&mut ui, (120.0, 4.0), (120.0, 90.0));
    assert!(panel_down(&ui));
    // Switched off there is nothing to scroll, and up from anywhere is the
    // way out. Then down again, and on again.
    tap(&mut ui, SWITCH.0, SWITCH.1);
    assert_eq!(row_titles(&ui).len(), 6);
    swipe(&mut ui, (120.0, 180.0), (118.0, 80.0));
    assert!(!panel_down(&ui), "up puts it away");
    assert_eq!(
        ui.app().bluetooth().power,
        Power::Off,
        "and changes nothing"
    );
    swipe(&mut ui, (120.0, 4.0), (120.0, 90.0));
    assert!(panel_down(&ui));
    tap(&mut ui, SWITCH.0, SWITCH.1);
    ui.advance(FAKE_POWER_ON_MS);

    // A tap on the first row opens the Bluetooth page, sideways
    // over the panel.
    ui.touch(Touch::Down, TILE.0, TILE.1);
    ui.advance(16);
    ui.touch(Touch::Up, TILE.0, TILE.1);
    ui.advance(16);
    assert_eq!(title(&ui), "Bluetooth");
    assert!(ui.is_animating(), "the page slides in");
    settle(&mut ui);
    assert_eq!(ui.app().depth(), 3);
    assert_eq!(
        ui.app().bluetooth().power,
        Power::On,
        "the row is no switch"
    );
    // The switch, what it remembers (the search may have found more by
    // now), and the way to the devices it knows.
    let rows = row_titles(&ui);
    assert_eq!(rows[..3], ["Bluetooth", "Kitchen Speaker", "Old Earbuds"]);
    assert_eq!(rows[rows.len() - 2..], ["Searching…", "Known Devices"]);
    // The panel is not pulled down over its own pages.
    swipe(&mut ui, (120.0, 4.0), (120.0, 120.0));
    assert_eq!(ui.app().depth(), 3);

    // A tap on a device connects to it; another lets it go.
    let first = row(1, TALL_ROW);
    tap(&mut ui, first.0, first.1);
    ui.advance(FAKE_CONNECT_MS);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Connected);
    tap(&mut ui, first.0, first.1);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Paired);

    // A swipe right across a device is not a tap on it: it is the way
    // back to the panel, as on any page.
    swipe(&mut ui, (30.0, first.1), (170.0, first.1 + 3.0));
    assert!(panel_down(&ui));
    assert_eq!(ui.app().depth(), 2);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Paired);
    tap(&mut ui, TILE.0, TILE.1);
    assert_eq!(title(&ui), "Bluetooth");

    // The buttons. The first press after a touch only shows the focus;
    // Play chooses the row it is on.
    press(&mut ui, Button::Next);
    press(&mut ui, Button::Next);
    press(&mut ui, Button::Play);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Connecting);
    ui.advance(FAKE_CONNECT_MS);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Connected);

    // By now the search has found everything: five devices, and the page
    // has grown under the finger to more than fits. A swipe up scrolls it.
    ui.advance(6_000);
    assert_eq!(ui.app().bluetooth().devices.len(), 5);
    assert_eq!(row_titles(&ui).len(), 8);
    swipe(&mut ui, (120.0, 240.0), (118.0, 150.0));
    assert_eq!(title(&ui), "Bluetooth", "that scrolled the list");

    // Its switch row turns the radio off: the devices go, and the page,
    // which was scrolled, is brought back to what is left of it.
    press(&mut ui, Button::Previous);
    press(&mut ui, Button::Previous);
    press(&mut ui, Button::Play);
    assert_eq!(ui.app().bluetooth().power, Power::Off);
    assert_eq!(row_titles(&ui), ["Bluetooth", "Known Devices"]);
    settle(&mut ui);
    // What it remembers is there with the radio off: the two it began
    // with, and the speaker is one of them.
    let known = row(1, ROW);
    tap(&mut ui, known.0, known.1);
    assert_eq!(title(&ui), "Known Devices");
    assert_eq!(row_titles(&ui), ["Kitchen Speaker", "Old Earbuds"]);
    assert_eq!(ui.app().depth(), 4);

    // One device: what is known of it. Forgetting it returns to the
    // list, which no longer has it.
    let speaker = row(0, TALL_ROW);
    tap(&mut ui, speaker.0, speaker.1);
    assert_eq!(title(&ui), "Kitchen Speaker");
    assert_eq!(
        row_titles(&ui),
        ["Status", "Kind", "Address", "Forget This Device"]
    );
    // A fact is nothing to tap.
    let kind = row(1, ROW);
    tap(&mut ui, kind.0, kind.1);
    assert_eq!(title(&ui), "Kitchen Speaker");
    let forget = row(3, ROW);
    ui.touch(Touch::Down, forget.0, forget.1);
    ui.advance(16);
    ui.touch(Touch::Up, forget.0, forget.1);
    ui.advance(16);
    assert_eq!(title(&ui), "Known Devices");
    assert!(ui.is_animating(), "the page slides away");
    settle(&mut ui);
    assert_eq!(row_titles(&ui), ["Old Earbuds"]);
    assert_eq!(ui.app().bluetooth().known.len(), 1);
    assert_eq!(ui.app().depth(), 4);

    // Back, back, and the panel is as it was left; its handle puts it away.
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    assert_eq!(title(&ui), "Bluetooth");
    swipe(&mut ui, (30.0, 200.0), (170.0, 203.0));
    assert!(panel_down(&ui));
    // Taken up a little way and let go, it falls back into its place.
    let in_place = ui.frame().to_vec();
    ui.touch(Touch::Down, HANDLE.0, HANDLE.1);
    ui.advance(16);
    ui.touch(Touch::Move, HANDLE.0, HANDLE.1 - 40.0);
    assert!(ui.advance(16));
    assert!(ui.frame() != in_place);
    ui.advance(200);
    ui.touch(Touch::Up, HANDLE.0, HANDLE.1 - 40.0);
    settle(&mut ui);
    assert!(panel_down(&ui));
    assert!(same(ui.frame(), &in_place));
    swipe(&mut ui, (HANDLE.0, HANDLE.1), (118.0, 220.0));
    assert!(!panel_down(&ui), "up from the handle");
    assert_eq!(ui.app().depth(), 1);

    // A tap on the handle does it too.
    swipe(&mut ui, (120.0, 4.0), (120.0, 90.0));
    assert!(panel_down(&ui));
    tap(&mut ui, HANDLE.0, HANDLE.1);
    assert!(!panel_down(&ui));

    // Back while a finger still holds the panel puts it away, and the
    // finger then holds nothing. Pulled again before it has gone, it turns
    // round; and the screen can be switched off in the middle of it all.
    ui.touch(Touch::Down, 120.0, 4.0);
    ui.advance(16);
    ui.touch(Touch::Move, 120.0, 140.0);
    ui.advance(16);
    assert!(panel_down(&ui));
    ui.button(Button::Play, Press::Long);
    assert!(!panel_down(&ui));
    ui.advance(32);
    ui.touch(Touch::Move, 120.0, 200.0);
    ui.touch(Touch::Up, 120.0, 200.0);
    assert!(ui.is_animating());
    ui.touch(Touch::Down, 120.0, 4.0);
    ui.touch(Touch::Move, 120.0, 100.0);
    assert!(panel_down(&ui));
    ui.advance(16);
    ui.command(Command::ToggleScreen);
    ui.advance(16);
    assert!(ui.frame().iter().all(|&p| p == 0), "black, not a blend");
    ui.touch(Touch::Up, 120.0, 100.0);
    ui.command(Command::ToggleScreen);
    settle(&mut ui);
    assert!(panel_down(&ui));
    tap(&mut ui, HANDLE.0, HANDLE.1);
    assert!(!panel_down(&ui));

    // With the buttons on the panel: the switch, and five on the way in.
    swipe(&mut ui, (120.0, 4.0), (120.0, 90.0));
    press(&mut ui, Button::Next);
    assert_eq!(focus(&ui), 0);
    press(&mut ui, Button::Play);
    assert_ne!(ui.app().bluetooth().power, Power::Off);
    for _ in 0..5 {
        press(&mut ui, Button::Next);
    }
    assert_eq!(focus(&ui), 5);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(title(&ui), "Bluetooth");
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    assert!(panel_down(&ui));
    // The switch turns it off again.
    tap(&mut ui, SWITCH.0, SWITCH.1);
    assert_eq!(ui.app().bluetooth().power, Power::Off);
    assert!(ui.app().bluetooth().devices.is_empty());
    // A long press of Play is Back: it puts the panel away.
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    assert!(!panel_down(&ui));

    // Settings leads to the same page: one page, two ways in. The panel
    // pulled down over it leads back to it, not to another on top.
    for _ in 0..8 {
        press(&mut ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(title(&ui), "Settings");
    let first = row(0, ROW);
    tap(&mut ui, first.0, first.1);
    assert_eq!(title(&ui), "Bluetooth");
    let depth = ui.app().depth();
    swipe(&mut ui, (120.0, 4.0), (120.0, 90.0));
    assert!(panel_down(&ui));
    tap(&mut ui, TILE.0, TILE.1);
    assert_eq!(title(&ui), "Bluetooth");
    assert_eq!(ui.app().depth(), depth);
    for _ in 0..2 {
        ui.button(Button::Play, Press::Long);
        settle(&mut ui);
    }
    assert_eq!(ui.app().depth(), 1);
    for _ in 0..9 {
        press(&mut ui, Button::Previous);
    }
    assert_eq!(focus(&ui), 0);

    // Over Now Playing, a swipe down from the top edge is the panel, not
    // the way out of Now Playing; and putting the panel away returns there.
    // (Home lists five mixes, then Artists, Albums and Songs.)
    for _ in 0..6 {
        press(&mut ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying, "a song from Songs");
    let depth = ui.app().depth();
    swipe(&mut ui, (150.0, 5.0), (152.0, 120.0));
    assert!(panel_down(&ui));
    assert_eq!(ui.app().depth(), depth + 1);
    tap(&mut ui, HANDLE.0, HANDLE.1);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    // Lower down, the same swipe still leaves Now Playing.
    swipe(&mut ui, (150.0, 90.0), (152.0, 200.0));
    assert!(matches!(ui.app().page(), Page::List(_)));
}
