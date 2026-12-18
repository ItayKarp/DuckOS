//! The DACOS multi-call binary.
//!
//! One binary whose applets share text pages (docs/software-architecture.md §6):
//! `dacos audiod`, `dacos shell`, `dacos rec` and, from stage 5, `dacos init`.
//! Those four are not implemented yet. What runs today is `dacos selftest`:
//! the recommender and the interface exercised end to end with no hardware,
//! timed, with checksums to compare against the same run on the Mac. It is
//! the first thing to run on the player.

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
            ExitCode::from(64)
        }
    }
}
