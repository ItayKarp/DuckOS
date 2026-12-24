//! The DACOS simulator.
//!
//! Shows the interface in a desktop window at the panel's exact 240×320
//! pixels, enlarged with nearest-neighbour scaling so every pixel is visible.
//! The frame comes from the same software renderer and RGB565 buffer the
//! player will use; only the last step (showing the buffer) differs.
//!
//! Keys stand in for the six buttons:
//!
//! | Key            | Device button                              |
//! |----------------|--------------------------------------------|
//! | Up / Down      | Previous / Next                            |
//! | Enter or Space | Play (hold for a long press: back)         |
//! | `=` / `-`      | Volume up / down                           |
//! | P              | Power (screen off and on)                  |
//! | S              | Save a screenshot (not a device button)    |
//! | Esc            | Quit                                       |
//!
//! It starts as the player does, with the logo being drawn (`--no-boot` goes
//! straight to the home screen).
//!
//! The mouse is the touchscreen. Drag down from the top edge for the panel
//! with Bluetooth, which here finds a few invented devices.
//!
//! What it shows is real recommender output. With no arguments that is the
//! invented library and listener from `dacos-daily`, run through the daily
//! job. With `--library` (and `--events`) it is your own library index and
//! event log, and today's mixes are saved beside the library so they stay the
//! same until tomorrow, as they will on the player.

use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use dacos_daily::date::{DAY, format_day, parse_date};
use dacos_daily::{CardCovers, Params, RefreshOptions, Sources, demo, local_day, refresh};
use dacos_events::{Event, Reader};
use dacos_library::LibIndex;
use dacos_ui::{Boot, HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::charging::{Charger, Habit};
use dacos_ui_model::{
    AddMusic, App, Button, Catalog, FakeAddMusic, FakeBluetooth, FakeClock, FakePlayer,
    FakeUpdates, FakeWifi, PressDetector,
};
use minifb::{Key, MouseButton, MouseMode, Scale, Window, WindowOptions};

const KEYS: [(Key, Button); 9] = [
    (Key::Up, Button::Previous),
    (Key::Down, Button::Next),
    (Key::Enter, Button::Play),
    (Key::Space, Button::Play),
    (Key::Equal, Button::VolumeUp),
    (Key::NumPadPlus, Button::VolumeUp),
    (Key::Minus, Button::VolumeDown),
    (Key::NumPadMinus, Button::VolumeDown),
    (Key::P, Button::Power),
];

struct Options {
    scale: Scale,
    /// Show one device pixel per pixel of a Retina display: the window is half
    /// the size in points, so nothing is enlarged.
    true_pixels: bool,
    /// Quit after this many milliseconds (for automated smoke tests).
    exit_after_ms: Option<u64>,
    /// A library index to show instead of the invented one.
    library: Option<PathBuf>,
    /// The folder the library's files are in, to show their covers.
    music: Option<PathBuf>,
    /// Event logs to build the mixes from.
    events: Vec<PathBuf>,
    /// Where today's mixes are kept. Defaults to `today.tsv` beside the library.
    state: Option<PathBuf>,
    /// Show the mixes of this local day instead of today's, without saving.
    date: Option<u32>,
    /// Build the mixes again even if the saved ones are today's.
    rebuild: bool,
    /// Go straight to the home screen, without the start-up film.
    no_boot: bool,
    /// Sign in to the real Telegram, and put songs into this folder.
    telegram: Option<PathBuf>,
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        scale: Scale::X2,
        true_pixels: false,
        exit_after_ms: None,
        library: None,
        music: None,
        events: Vec::new(),
        state: None,
        date: None,
        rebuild: false,
        no_boot: false,
        telegram: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--scale" => {
                options.scale = match args.next().as_deref() {
                    Some("true") => {
                        options.true_pixels = true;
                        Scale::X1
                    }
                    Some("1") => Scale::X1,
                    Some("2") => Scale::X2,
                    Some("4") => Scale::X4,
                    other => return Err(format!("--scale takes true, 1, 2 or 4, not {other:?}")),
                }
            }
            "--exit-after-ms" => {
                let value = args.next().ok_or("--exit-after-ms needs a number")?;
                options.exit_after_ms = Some(
                    value
                        .parse()
                        .map_err(|_| format!("not a number: {value}"))?,
                );
            }
            "--library" => {
                options.library = Some(args.next().ok_or("--library needs a file")?.into());
            }
            "--music" => {
                options.music = Some(args.next().ok_or("--music needs a folder")?.into());
            }
            "--events" => {
                options
                    .events
                    .push(args.next().ok_or("--events needs a file")?.into());
            }
            "--state" => {
                options.state = Some(args.next().ok_or("--state needs a file")?.into());
            }
            "--date" => {
                let value = args.next().ok_or("--date needs a date")?;
                options.date =
                    Some(parse_date(&value).ok_or(format!("not a date (YYYY-MM-DD): {value}"))?);
            }
            "--rebuild" => options.rebuild = true,
            "--no-boot" => options.no_boot = true,
            "--telegram" => {
                options.telegram = Some(args.next().ok_or("--telegram needs a folder")?.into());
            }
            "-h" | "--help" => {
                println!("usage: dacos-sim [--library <library.tsv> [--events <events.log>]...]");
                println!("                 [--date YYYY-MM-DD] [--rebuild] [--scale true|1|2|4]");
                println!("                 [--no-boot]\n");
                println!("  With no --library, an invented library and listener are shown.\n");
                println!("  --library FILE  A library index made by dacos-sync (scan or");
                println!("                  library-from-history).");
                println!("  --music FOLDER  Where the library's files are, to show album covers.");
                println!(
                    "  --events FILE   An event log made by dacos-sync import. May be repeated."
                );
                println!("                  Without one you get Library Mixes.");
                println!("  --state FILE    Where today's mixes are kept between runs");
                println!("                  (default: today.tsv beside the library).");
                println!(
                    "  --date DATE     Show that day's mixes instead of today's. Nothing is saved."
                );
                println!("  --rebuild       Build today's mixes again even if they are saved.\n");
                println!(
                    "  --scale true    One device pixel per screen pixel on a Retina display."
                );
                println!(
                    "                  Nothing is enlarged, so this is the closest to the real"
                );
                println!(
                    "                  sharpness (the window is small: about 80% of life size)."
                );
                println!(
                    "  --scale 1|2|4   Enlarged 2x, 4x or 8x on a Retina display (default 2)."
                );
                println!("                  Easier to use; looks blockier than the real panel.");
                println!("  --no-boot       Skip the logo being drawn at the start.");
                println!("  --telegram DIR  Add Music with the real Telegram, into that folder");
                println!("                  (run by os/with-telegram.sh). Songs that come are");
                println!("                  put there and are not in the lists here.\n");
                println!("  Up / Down       Previous / Next");
                println!("  Enter or Space  Play (hold: back)");
                println!("  = / -           Volume up / down");
                println!("  P               Power (screen off and on)");
                println!("  S               Save a screenshot to the current folder");
                println!("  Esc             Quit");
                println!("  Mouse           Touch");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if options.library.is_none()
        && (!options.events.is_empty() || options.state.is_some() || options.music.is_some())
    {
        return Err("--events, --state and --music need --library".to_string());
    }
    Ok(options)
}

/// The made-up source, or the real one with a folder in place of the card.
fn add_music(options: &Options) -> Result<Box<dyn AddMusic>, String> {
    let Some(folder) = &options.telegram else {
        return Ok(Box::new(FakeAddMusic::new()));
    };
    let api = dacos_fetch::Api::built_in();
    let api = api.ok_or("built without Telegram: run it by os/with-telegram.sh")?;
    std::fs::create_dir_all(folder.join(".dacos"))
        .map_err(|e| format!("{}: {e}", folder.display()))?;
    let now = || {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        now.map_or(0, |d| d.as_secs() as u32)
    };
    let index = folder.join(".dacos/library.tsv");
    let setup = dacos_fetch::Setup {
        queue: dacos_fetch::Config::new(folder.clone(), index, now, || ()),
        // Beside the folder, as on the player it is not on the card.
        session: folder.with_extension("signed-in").join("telegram"),
        api,
    };
    Ok(Box::new(dacos_fetch::Music::start(setup, |_| ())))
}

/// Seconds the local time zone is ahead of UTC at `unix_seconds`.
fn utc_offset_s(unix_seconds: u32) -> i32 {
    // SAFETY: `localtime_r` is given valid pointers to locals, and `tm` is
    // fully written before it is read.
    unsafe {
        let time = libc::time_t::from(unix_seconds);
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&time, &mut tm).is_null() {
            return 0;
        }
        tm.tm_gmtoff as i32
    }
}

/// The music and mixes to show, and a few lines saying where they came from.
fn load(options: &Options) -> Result<(Catalog, Option<Sources>), String> {
    let mut now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32);
    let mut offset = utc_offset_s(now);
    if let Some(day) = options.date {
        // Noon of that day, local time.
        now = (i64::from(day) * i64::from(DAY) + 12 * 3600 - i64::from(offset)).max(0) as u32;
        offset = utc_offset_s(now);
    }

    let (index, events, state) = match &options.library {
        None => {
            let index = demo::library();
            let events = demo::history(&index, now);
            println!("library  invented, {} tracks", index.tracks.len());
            println!("history  invented listener, {} plays", events.len());
            (index, events, None)
        }
        Some(path) => {
            let index = LibIndex::read(path)?;
            println!("library  {}, {} tracks", path.display(), index.tracks.len());
            let mut events: Vec<Event> = Vec::new();
            for log in &options.events {
                let context = |e: std::io::Error| format!("{}: {e}", log.display());
                for event in Reader::open(log).map_err(context)? {
                    events.push(event.map_err(context)?);
                }
            }
            match options.events.as_slice() {
                [] => println!("history  none given: these are Library Mixes"),
                logs => println!(
                    "history  {} event log(s), {} records",
                    logs.len(),
                    events.len()
                ),
            }
            let state = options
                .state
                .clone()
                .unwrap_or_else(|| path.with_file_name("today.tsv"));
            (index, events, Some(state))
        }
    };

    let refresh_options = RefreshOptions {
        force: options.rebuild,
        save: options.date.is_none(),
    };
    let got = refresh(
        &index,
        &events,
        state.as_deref(),
        now,
        offset,
        &Params::default(),
        refresh_options,
    )?;
    if let Some(warning) = &got.warning {
        eprintln!("dacos-sim: {warning}");
    }
    let day = format_day(local_day(now, offset));
    let how = match (&state, got.loaded, refresh_options.save) {
        (Some(path), true, _) => format!("loaded from {}", path.display()),
        (Some(path), false, true) => format!("built now, saved to {}", path.display()),
        (Some(_), false, false) => "built for a look at another day, not saved".to_string(),
        (None, ..) => "built now, not saved".to_string(),
    };
    let kind = if got.today.cold {
        "Library Mixes"
    } else {
        "mixes"
    };
    println!("{kind} for {day}  {how}");
    for mix in &got.today.mixes {
        println!("  {:<28} {} tracks", mix.title, mix.picks.len());
    }
    let catalog = dacos_daily::catalog(&index, Some(&got.today), now, offset);
    let covers = options
        .music
        .as_ref()
        .map(|music| Sources::new(&catalog, &index, music));
    Ok((catalog, covers))
}

fn save_screenshot(ui: &Ui, number: u32) -> std::io::Result<String> {
    let name = format!("dacos-screenshot-{number:02}.png");
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(&name)?),
        WIDTH as u32,
        HEIGHT as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&data))
        .map_err(std::io::Error::other)?;
    Ok(name)
}

/// A frame as the window library wants it: one 0x00RRGGBB word a pixel. The
/// window has no light of its own to turn down, so `brightness` (0 to 100)
/// darkens the picture: by less than the player's light would, which the eye
/// gets used to and a window beside others does not allow for.
fn to_window(pixels: &mut [u32], frame: &[u16], brightness: u8) {
    let light = 40 + u32::from(brightness) * 60 / 100;
    for (out, &pixel) in pixels.iter_mut().zip(frame) {
        let [r, g, b] = rgb565_to_rgb888(pixel).map(|c| (u32::from(c) * light / 100) as u8);
        *out = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
    }
}

/// A computer's battery is not DACOS's.
struct NoCharger;

impl Charger for NoCharger {
    fn allow(&mut self, _: bool) {}
}

/// A made-up listener, who listens from 18:00 to 21:00.
fn evenings(now: u32, offset_s: i32) -> Habit {
    let local = i64::from(now) + i64::from(offset_s);
    let midnight = (local - local.rem_euclid(86_400) - i64::from(offset_s)) as u32;
    let plays = (1..=14).map(|day| (midnight - day * 86_400 + 18 * 3_600, 3 * 3_600));
    Habit::of(plays, now, offset_s)
}

/// Looked through in two seconds, and never anything new on it.
#[derive(Default)]
struct FakeCard(Option<Instant>);

impl dacos_ui_model::Arrivals for FakeCard {
    fn take(&mut self) -> Option<dacos_ui_model::Arrival> {
        None
    }

    fn can_look(&self) -> bool {
        true
    }

    fn look(&mut self) {
        self.0 = Some(Instant::now());
    }

    fn looked(&mut self) -> Option<dacos_ui_model::Looked> {
        self.0.take_if(|since| since.elapsed().as_secs() >= 2)?;
        Some(dacos_ui_model::Looked::Found(Default::default()))
    }
}

fn run(options: Options) -> Result<(), Box<dyn std::error::Error>> {
    // The radio is invented too: it finds a few made-up devices.
    let (catalog, covers) = load(&options)?;
    // The clock starts at the computer's time and can be set to any other.
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32);
    let app = App::new(catalog, Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(now, utc_offset_s(now))))
        .with_brightness(100)
        .with_version(env!("CARGO_PKG_VERSION"))
        .with_space(Box::new(|| {
            Some(dacos_ui_model::Space {
                free: 74_200_000_000,
                all: 255_800_000_000,
            })
        }))
        .with_screen_off_after(Some(30), Box::new(|_| ()))
        .with_song_staying(true, Box::new(|_| ()))
        .with_sleep_timer()
        .with_reset()
        .with_arrivals(Box::new(FakeCard::default()))
        .with_dark_buttons(Default::default(), Box::new(|_| ()))
        .with_double_press(dacos_ui_model::DoublePress::Like, Box::new(|_| ()))
        .with_power_off_after(Some(1_800), Box::new(|_| ()))
        .with_battery_percentage(true, Box::new(|_| ()))
        .with_hours(Default::default(), Box::new(|_| ()))
        .with_charge_limit(
            Default::default(),
            evenings(now, utc_offset_s(now)),
            Box::new(NoCharger),
            Box::new(|_| ()),
        )
        .with_text_size(Default::default(), Box::new(|_| ()))
        .with_accent(Default::default(), Box::new(|_| ()))
        .with_adventurousness(Default::default(), Box::new(|_| ()))
        .with_volume_limit(100, Box::new(|_| ()))
        .with_start_volume(None, Box::new(|_| ()))
        .with_balance(Default::default(), Box::new(|_| ()))
        .with_dac_filter(Default::default(), Box::new(|_| ()))
        .with_equalizer(Default::default(), Box::new(|_| ()))
        .with_mono(false, Box::new(|_| ()))
        .with_crossfade(0, Box::new(|_| ()))
        .with_next_album(false, Box::new(|_| ()))
        .with_nos(false, Box::new(|_| ()))
        .with_wifi(Box::new(FakeWifi::new()))
        .with_updates(Box::new(FakeUpdates::new()))
        .with_add_music(add_music(&options)?)
        .with_bluetooth(Box::new(FakeBluetooth::new()));
    let mut ui = Ui::new(app)?;
    if let Some(covers) = covers {
        let sides = ui.cover_sides();
        ui.set_covers(Box::new(CardCovers::start(covers, sides, None, || ())));
    }
    ui.set_battery(82);

    // In true-pixel mode the window is half the panel's size in points. On a
    // Retina display that is exactly the panel's pixel count, so the frame is
    // shown one to one. (On a non-Retina display it would be shrunk instead.)
    let shrink = if options.true_pixels { 2 } else { 1 };
    let title = if options.true_pixels {
        "DACOS"
    } else {
        "DACOS simulator · ↑↓ move · Enter select (hold: back) · = − volume · P screen"
    };
    let mut window = Window::new(
        title,
        WIDTH / shrink,
        HEIGHT / shrink,
        WindowOptions {
            scale: options.scale,
            ..WindowOptions::default()
        },
    )?;
    window.set_target_fps(60);

    // The start-up film comes first, as on the player. Everything is loaded
    // by now, so it is told so at once and runs for as short as it ever does:
    // every petal drawn once, then the whole logo.
    let mut boot = (!options.no_boot).then(|| {
        let mut film = Boot::new();
        film.finish();
        film
    });

    let mut pixels = vec![0u32; WIDTH * HEIGHT];
    let mut dirty = true;
    // The window library shows nothing for the first frame or two after it
    // sizes its texture, so the first few frames are always sent.
    let mut warm_up = 4u8;
    let mut detector = PressDetector::new();
    let mut touching = false;
    let mut last_touch = (0.0f32, 0.0f32);
    let mut screenshots = 0;
    let started = Instant::now();
    let mut last = started;

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let now = Instant::now();
        let now_ms = now.duration_since(started).as_millis() as u64;
        let elapsed_ms = now.duration_since(last).as_millis() as u32;
        last = now;
        if options.exit_after_ms.is_some_and(|limit| now_ms >= limit) {
            break;
        }

        // Until the film is over nothing else happens: no keys, no touch,
        // and the interface's own clock stands still.
        if let Some(film) = boot.as_mut() {
            if film.advance(elapsed_ms) || warm_up > 0 {
                warm_up = warm_up.saturating_sub(1);
                to_window(&mut pixels, film.frame(), ui.app().light());
                window.update_with_buffer(&pixels, WIDTH, HEIGHT)?;
            } else {
                window.update();
            }
            if film.is_done() {
                // Home shows through the logo.
                ui.appear_from(film.frame());
                boot = None;
            }
            continue;
        }

        // Keys → button presses.
        for key in window.get_keys_pressed(minifb::KeyRepeat::No) {
            if key == Key::S {
                screenshots += 1;
                match save_screenshot(&ui, screenshots) {
                    Ok(name) => println!("saved {name}"),
                    Err(e) => eprintln!("could not save a screenshot: {e}"),
                }
            }
            if let Some(&(_, button)) = KEYS.iter().find(|(k, _)| *k == key)
                && let Some(press) = detector.down(button, now_ms)
            {
                ui.button(button, press);
            }
        }
        for key in window.get_keys_released() {
            if let Some(&(_, button)) = KEYS.iter().find(|(k, _)| *k == key)
                && let Some(press) = detector.up(button)
            {
                ui.button(button, press);
            }
        }
        for (button, press) in detector.poll(now_ms) {
            ui.button(button, press);
        }

        // Mouse → touch.
        let down = window.get_mouse_down(MouseButton::Left);
        let pointer = window
            .get_mouse_pos(MouseMode::Clamp)
            .map(|(x, y)| (x * shrink as f32, y * shrink as f32));
        if let Some((x, y)) = pointer {
            if down && !touching {
                ui.touch(Touch::Down, x, y);
            } else if down && (x, y) != last_touch {
                ui.touch(Touch::Move, x, y);
            } else if !down && touching {
                ui.touch(Touch::Up, x, y);
            }
            last_touch = (x, y);
        } else if touching && !down {
            ui.touch(Touch::Up, last_touch.0, last_touch.1);
        }
        touching = down;

        if let Some(ending) = ui.app().ending() {
            println!("{ending:?}: on the player this would be the end");
            break;
        }

        if ui.advance(elapsed_ms) {
            dirty = true;
        }
        if dirty || warm_up > 0 {
            warm_up = warm_up.saturating_sub(1);
            let brightness = match ui.app() {
                app if ui.shows_song() => app.song_light(),
                app if app.dimmed() => app.dimmed_light(),
                _ if let Some(light) = ui.waking_light() => light,
                app => app.light(),
            };
            to_window(&mut pixels, ui.frame(), brightness);
            window.update_with_buffer(&pixels, WIDTH, HEIGHT)?;
            dirty = false;
        } else {
            // Nothing changed: keep the window responsive without redrawing.
            window.update();
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("dacos-sim: {message}");
            return ExitCode::from(64);
        }
    };
    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("dacos-sim: {e}");
            ExitCode::FAILURE
        }
    }
}
