//! The DACOS multi-call binary.
//!
//! One binary whose applets share text pages (docs/software-architecture.md §6):
//! `dacos audiod`, `dacos shell`, `dacos rec` and, from stage 5, `dacos init`.
//! Those four are not implemented yet. What runs today is `dacos selftest`:
//! the recommender and the interface exercised end to end with no hardware,
//! timed, with checksums to compare against the same run on the Mac. It is
//! the first thing to run on the player. `dacos fbdemo` is the second: the
//! interface on the real panel, driven by a script and timed.

mod arrivals;
mod bt;
mod card;
mod charger;
mod clock;
mod cost;
mod covers;
mod fbdemo;
mod fonttest;
mod itself;
mod keys;
mod kinds;
mod last;
mod light;
mod listening;
mod memory;
mod play;
mod playlog;
mod power;
// Plays only on the player; elsewhere its tones are made only by its tests.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod ratetest;
mod run;
mod selftest;
mod touch;
mod uevent;
mod unused;
#[cfg(target_os = "linux")]
mod update;

use std::process::ExitCode;

const APPLETS: &[(&str, &str)] = &[
    (
        "audiod",
        "audio engine: decode, output, volume, transport keys, event log",
    ),
    ("shell", "UI, library, settings, scheduler"),
    ("rec", "daily mixes and the weekly discover pick"),
    ("init", "PID 1 (stage 5 onward)"),
];

fn main() -> ExitCode {
    let applet = std::env::args().nth(1);
    match applet.as_deref() {
        // Which DACOS this is: docs/versioning.md says what the numbers
        // mean. The release workflow keeps the number in Cargo.toml, and
        // build.rs adds which build after that release it is.
        Some("version" | "--version" | "-V") => {
            println!("dacos {}", env!("DACOS_VERSION"));
            ExitCode::SUCCESS
        }
        Some("selftest") => {
            let raw = std::env::args().skip(2).collect::<Vec<_>>();
            let save = match raw.as_slice() {
                [] => None,
                [flag, path] if flag == "--raw" => Some(std::path::PathBuf::from(path)),
                [flag, music, rest @ ..]
                    if flag == "--music" && (rest.is_empty() || rest == ["--show"]) =>
                {
                    let music = std::path::Path::new(music);
                    let screen = if rest.is_empty() {
                        Ok(None)
                    } else {
                        fbdemo::open_screen(std::path::Path::new("/dev/fb0")).map(Some)
                    };
                    let timed = screen
                        .and_then(|screen| kinds::run_on(music, &music.join(".dacos"), screen));
                    return match timed {
                        Ok(kinds) => {
                            print!("{}", kinds::to_text(&kinds));
                            ExitCode::SUCCESS
                        }
                        Err(message) => {
                            eprintln!("dacos selftest: {message}");
                            ExitCode::FAILURE
                        }
                    };
                }
                _ => {
                    eprintln!("usage: dacos selftest [--raw <file> | --music <folder> [--show]]");
                    return ExitCode::from(64);
                }
            };
            match selftest::run(save.as_deref()) {
                Ok(report) => {
                    print!("{}", report.to_text());
                    ExitCode::SUCCESS
                }
                Err(message) => {
                    eprintln!("dacos selftest: {message}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("bt") => {
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let done = match args.as_slice() {
                ["status"] => bt::status(),
                ["scan"] => bt::scan(20),
                ["scan", "--seconds", n]
                    if n.parse::<u64>().is_ok_and(|n| (1..=120).contains(&n)) =>
                {
                    bt::scan(n.parse().unwrap())
                }
                ["connect", address] => bt::connect(address, 30),
                ["connect", address, "--seconds", n]
                    if n.parse::<u64>().is_ok_and(|n| (1..=300).contains(&n)) =>
                {
                    bt::connect(address, n.parse().unwrap())
                }
                // A tone to a device, to hear that sound gets there. Quiet
                // unless asked otherwise.
                ["tone", address] => bt::tone(address, 5, 28),
                ["tone", address, "--seconds", n]
                    if n.parse::<u64>().is_ok_and(|n| (1..=60).contains(&n)) =>
                {
                    bt::tone(address, n.parse().unwrap(), 28)
                }
                ["tone", address, "--seconds", n, "--volume", v]
                    if n.parse::<u64>().is_ok_and(|n| (1..=60).contains(&n))
                        && v.parse::<u8>().is_ok_and(|v| v <= 100) =>
                {
                    bt::tone(address, n.parse().unwrap(), v.parse().unwrap())
                }
                // Five tones, each reached another way of cutting sound
                // short, to hear which of them BlueALSA plays on after.
                ["skips", address] => bt::skips(address, 28),
                ["skips", address, "--volume", v] if v.parse::<u8>().is_ok_and(|v| v <= 100) => {
                    bt::skips(address, v.parse().unwrap())
                }
                _ => {
                    eprintln!(
                        "usage: dacos bt status | scan [--seconds <1-120>] | connect <address> [--seconds <1-300>] | tone <address> [--seconds <1-60> [--volume <0-100>]] | skips <address> [--volume <0-100>]"
                    );
                    return ExitCode::from(64);
                }
            };
            match done {
                Ok(()) => ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("dacos bt: {message}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("fbdemo") => {
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let mut device = std::path::PathBuf::from("/dev/fb0");
            let mut seconds = None;
            let mut live = false;
            let mut rest = args.iter();
            while let Some(flag) = rest.next() {
                if flag == "--live" {
                    live = true;
                    continue;
                }
                let value = rest.next();
                match (flag.as_str(), value) {
                    ("--device", Some(path)) => device = path.into(),
                    ("--seconds", Some(n)) if n.parse::<u32>().is_ok_and(|n| n > 0) => {
                        seconds = n.parse().ok();
                    }
                    _ => {
                        eprintln!(
                            "usage: dacos fbdemo [--live] [--seconds <n>] [--device <framebuffer>]"
                        );
                        return ExitCode::from(64);
                    }
                }
            }
            let result = if live {
                fbdemo::run_live(&device, seconds.unwrap_or(60))
            } else {
                fbdemo::run(&device, seconds.unwrap_or(12))
            };
            match result {
                Ok(report) => {
                    print!("{}", report.to_text());
                    ExitCode::SUCCESS
                }
                Err(message) => {
                    eprintln!("dacos fbdemo: {message}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("fonttest") => {
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let raw = match args.as_slice() {
                [] => None,
                [flag, path] if flag == "--raw" => Some(std::path::PathBuf::from(path)),
                _ => {
                    eprintln!("usage: dacos fonttest [--raw <file>]");
                    return ExitCode::from(64);
                }
            };
            match fonttest::run(raw.as_deref()) {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(message) => {
                    eprintln!("dacos fonttest: {message}");
                    ExitCode::FAILURE
                }
            }
        }
        #[cfg(target_os = "linux")]
        Some("itself") => match itself::look() {
            Ok((pages, held, wrong)) => {
                println!("{held} of {pages} pages are in memory");
                match wrong {
                    None => println!("they are as on the card"),
                    Some(page) => println!("wrong at {:#x}", page * itself::PAGE),
                }
                ExitCode::from(u8::from(wrong.is_some()))
            }
            Err(why) => {
                eprintln!("dacos itself: {why}");
                ExitCode::from(2)
            }
        },
        #[cfg(target_os = "linux")]
        Some("update") => {
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let args = args.iter().map(String::as_str).collect::<Vec<_>>();
            let done = match args.as_slice() {
                ["look"] => update::look(None),
                ["get", "--data", folder] => update::look(Some(folder.as_ref())),
                ["try", address] => update::try_out(address),
                _ => Err(update::USAGE.to_string()),
            };
            match done {
                Ok(()) => ExitCode::SUCCESS,
                Err(why) => {
                    eprintln!("dacos update: {why}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("listen") => {
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let (music, songs) = match args.as_slice() {
                ["--music", music] => (*music, Some(usize::MAX)),
                ["--music", music, "--songs", songs] => (*music, songs.parse().ok()),
                _ => ("", None),
            };
            let Some(songs) = songs else {
                eprintln!("usage: dacos listen --music <folder> [--songs <n>]");
                return ExitCode::from(64);
            };
            run::behind_the_music();
            let places = listening::Places::on(music.as_ref());
            match listening::listen(&places, songs, &|| false, &mut |said| println!("{said}")) {
                Ok(done) => {
                    println!("{} heard, {} without sound", done.heard, done.nothing);
                    ExitCode::SUCCESS
                }
                Err(why) => {
                    eprintln!("dacos listen: {why}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("covers") => {
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let (music, data) = match args.as_slice() {
                ["--music", music] => (*music, std::path::Path::new(music).join(".dacos")),
                ["--music", music, "--data", data] => (*music, data.into()),
                _ => {
                    eprintln!("usage: dacos covers --music <folder> [--data <folder>]");
                    return ExitCode::from(64);
                }
            };
            match covers::run(music.as_ref(), &data) {
                Ok(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                Err(message) => {
                    eprintln!("dacos covers: {message}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("run") => {
            let usage = || {
                eprintln!(
                    "usage: dacos run --music <folder> [--data <folder>] [--library <index file>] [--seconds <n>] [--volume <0-100>] [--max-volume <0-100>] [--alone]\n\
                     \n  --data <folder>   where the index, the listening log and the day's mixes are kept\n\
                     \x20                  (default: .dacos in the music folder)\n\
                     \x20 --volume          the level to begin at (default: the last one, at most 40)\n\
                     \x20 --alone           until the player is turned off, with no stock player behind it"
                );
                ExitCode::from(64)
            };
            let mut music = None;
            let mut options = run::Options {
                music: std::path::PathBuf::new(),
                data: None,
                library: None,
                volume: None,
                // The whole scale, unless a limit is asked for.
                ceiling: dacos_audio::volume::MAX_STEP,
                seconds: Some(300),
                alone: false,
                device: "/dev/fb0".into(),
            };
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let mut rest = args.iter();
            while let Some(flag) = rest.next() {
                if flag == "--alone" {
                    options.alone = true;
                    options.seconds = None;
                    continue;
                }
                let Some(value) = rest.next() else {
                    return usage();
                };
                match flag.as_str() {
                    "--music" => music = Some(std::path::PathBuf::from(value)),
                    "--data" => options.data = Some(value.into()),
                    "--library" => options.library = Some(value.into()),
                    "--device" => options.device = value.into(),
                    "--seconds" | "--volume" | "--max-volume" => {
                        let Ok(n) = value.parse::<u32>() else {
                            return usage();
                        };
                        match flag.as_str() {
                            "--seconds" => options.seconds = Some(n),
                            "--volume" => options.volume = Some(n.min(100) as u8),
                            _ => options.ceiling = n.min(100) as u8,
                        }
                    }
                    _ => return usage(),
                }
            }
            let Some(music) = music else {
                return usage();
            };
            options.music = music;
            match run::run(&options) {
                Ok(report) => {
                    print!("{}", report.to_text());
                    let Some(ending) = report.ending else {
                        return ExitCode::SUCCESS;
                    };
                    if ending == dacos_ui_model::Ending::Again {
                        eprintln!("dacos run: {}", itself::start_again());
                        return ExitCode::FAILURE;
                    }
                    match power::end(ending, &run::data_folder(&options)) {
                        Ok(code) => ExitCode::from(code),
                        Err(why) => {
                            eprintln!("dacos run: {why}");
                            ExitCode::FAILURE
                        }
                    }
                }
                Err(message) => {
                    eprintln!("dacos run: {message}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("add") => {
            let songs = std::env::args().skip(2).collect::<Vec<_>>();
            if songs.is_empty() || songs.iter().any(|s| s.starts_with("--")) {
                eprintln!("usage: dacos add <file in the music folder>...");
                return ExitCode::from(64);
            }
            match arrivals::add(&songs, arrivals::LETTER_BOX.as_ref()) {
                Ok(said) => {
                    println!("{said}");
                    ExitCode::SUCCESS
                }
                Err(why) => {
                    eprintln!("dacos add: {why}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("ratetest") => {
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let mut options = ratetest::Options {
                keep_open: false,
                rounds: 1,
                volume: ratetest::DEFAULT_VOLUME,
            };
            let mut way = None;
            let mut fine = args.len() % 2 == 0;
            for pair in args.chunks(2) {
                let [flag, value] = pair else {
                    break;
                };
                match (flag.as_str(), value.as_str()) {
                    ("--way", "reopen") => way = Some(false),
                    ("--way", "keep") => way = Some(true),
                    ("--rounds", n) if n.parse::<u32>().is_ok_and(|n| (1..=20).contains(&n)) => {
                        options.rounds = n.parse().unwrap_or(1);
                    }
                    ("--volume", v)
                        if v.parse::<u8>().is_ok_and(|v| v <= ratetest::MOST_VOLUME) =>
                    {
                        options.volume = v.parse().unwrap_or(ratetest::DEFAULT_VOLUME);
                    }
                    _ => fine = false,
                }
            }
            let way = way.filter(|_| fine);
            let Some(keep_open) = way else {
                eprintln!(
                    "usage: dacos ratetest --way <reopen|keep> [--rounds <1-20>] [--volume <0-{}>]",
                    ratetest::MOST_VOLUME
                );
                return ExitCode::from(64);
            };
            options.keep_open = keep_open;
            match ratetest::run(&options) {
                Ok(()) => ExitCode::SUCCESS,
                Err(message) => {
                    eprintln!("dacos ratetest: {message}");
                    ExitCode::FAILURE
                }
            }
        }
        Some("play") => {
            let usage = || {
                eprintln!(
                    "usage: dacos play [--volume <0-100>] [--max-volume <0-100>] [--wav <out.wav> | --check] <file>..."
                );
                ExitCode::from(64)
            };
            let mut options = play::Options {
                files: Vec::new(),
                volume: play::DEFAULT_VOLUME,
                ceiling: play::DEFAULT_CEILING,
                wav: None,
                check: false,
            };
            let args = std::env::args().skip(2).collect::<Vec<_>>();
            let mut rest = args.iter();
            while let Some(arg) = rest.next() {
                match arg.as_str() {
                    "--volume" | "--max-volume" => {
                        let Some(level) = rest.next().and_then(|v| v.parse::<u8>().ok()) else {
                            return usage();
                        };
                        if arg == "--volume" {
                            options.volume = level;
                        } else {
                            options.ceiling = level;
                        }
                    }
                    "--wav" => match rest.next() {
                        Some(path) => options.wav = Some(path.into()),
                        None => return usage(),
                    },
                    "--check" => options.check = true,
                    flag if flag.starts_with("--") => return usage(),
                    file => options.files.push(file.into()),
                }
            }
            match play::run(&options) {
                Ok(reports) => {
                    let failed = reports
                        .iter()
                        .any(|r| matches!(r.end, dacos_audio::End::Failed(_)));
                    if failed {
                        ExitCode::FAILURE
                    } else {
                        ExitCode::SUCCESS
                    }
                }
                Err(message) => {
                    eprintln!("dacos play: {message}");
                    if message == "no files to play" {
                        return usage();
                    }
                    ExitCode::FAILURE
                }
            }
        }
        Some(name) if APPLETS.iter().any(|(n, _)| *n == name) => {
            eprintln!("dacos {name}: not implemented yet");
            ExitCode::from(2)
        }
        _ => {
            eprintln!("usage: dacos <applet>\n");
            for (name, what) in APPLETS {
                eprintln!("  {name:<10}{what}");
            }
            eprintln!(
                "  {:<10}recommender and interface with no hardware, timed, with checksums",
                "selftest"
            );
            eprintln!("            --raw <file>  also write the home screen as 240×320 RGB565");
            eprintln!(
                "            --music <folder>  time the frames on music that DACOS has run on before"
            );
            eprintln!(
                "            --show        with --music: on the panel, with the stock player paused"
            );
            eprintln!(
                "  {:<10}the interface on the real panel (/dev/fb0), scripted and timed",
                "fbdemo"
            );
            eprintln!("            --seconds <n>  how long to run (default 12; 60 with --live)");
            eprintln!(
                "            --live         the player's own buttons drive it; hold both volume keys to end"
            );
            eprintln!(
                "  {:<10}play files through the DAC; volume keys, Play pauses, skip keys, Power ends",
                "play"
            );
            eprintln!("            --volume <0-100>     level to start at (default 25, quiet)");
            eprintln!("            --max-volume <0-100> level the keys cannot pass (default 52)");
            eprintln!(
                "            --wav <out.wav>      decode one file to a WAV file instead of playing"
            );
            eprintln!(
                "            --check              decode without playing; print speed and a checksum"
            );
            eprintln!(
                "  {:<10}quiet tones at changing rates; times each change of the card's set-up",
                "ratetest"
            );
            eprintln!(
                "            --way <reopen|keep>  close and open the device at each change, or keep it open"
            );
            eprintln!(
                "            --rounds <1-20>      how many times through the tones (default 1)"
            );
            eprintln!("            --volume <0-40>      level (default 25, quiet)");
            eprintln!(
                "  {:<10}the interface and the audio together on a music folder: pick a song, it plays",
                "run"
            );
            eprintln!(
                "            --music <folder>     where the music is (the card's top folder)"
            );
            eprintln!(
                "            --library <file>     keep the index here instead of scanning every time"
            );
            eprintln!(
                "  {:<10}<file>...: have the DACOS that runs take in songs that were copied to the card",
                "add"
            );
            eprintln!(
                "  {:<10}make the small album covers for --music <folder> now, timed",
                "covers"
            );
            eprintln!(
                "  {:<10}listen to the songs in --music <folder> that DACOS does not know the sound of yet, or to --songs <n> of them, timed",
                "listen"
            );
            eprintln!(
                "  {:<10}the player's Bluetooth (BlueZ): status; scan [--seconds <n>]; connect <address> [--seconds <n>]. The radio is left as found",
                "bt"
            );
            eprintln!(
                "  {:<10}newer versions: look; get --data <folder>; try <https address>, to time a secure download",
                "update"
            );
            eprintln!(
                "  {:<10}compare this program in memory with the card",
                "itself"
            );
            eprintln!(
                "  {:<10}draw Hebrew, Latin and Cyrillic titles off-screen and print a checksum",
                "fonttest"
            );
            ExitCode::from(64)
        }
    }
}
