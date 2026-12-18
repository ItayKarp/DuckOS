//! The DACOS multi-call binary.
//!
//! One binary whose applets share text pages (docs/software-architecture.md §6):
//! `dacos audiod`, `dacos shell`, `dacos rec` and, from stage 5, `dacos init`.
//! Those four are not implemented yet. What runs today is `dacos selftest`:
//! the recommender and the interface exercised end to end with no hardware,
//! timed, with checksums to compare against the same run on the Mac. It is
//! the first thing to run on the player. `dacos fbdemo` is the second: the
//! interface on the real panel, driven by a script and timed.

mod fbdemo;
mod keys;
mod selftest;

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
        Some("selftest") => {
            let raw = std::env::args().skip(2).collect::<Vec<_>>();
            let save = match raw.as_slice() {
                [] => None,
                [flag, path] if flag == "--raw" => Some(std::path::PathBuf::from(path)),
                _ => {
                    eprintln!("usage: dacos selftest [--raw <file>]");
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
                "  {:<10}the interface on the real panel (/dev/fb0), scripted and timed",
                "fbdemo"
            );
            eprintln!("            --seconds <n>  how long to run (default 12; 60 with --live)");
            eprintln!(
                "            --live         the player's own buttons drive it; hold both volume keys to end"
            );
            ExitCode::from(64)
        }
    }
}
