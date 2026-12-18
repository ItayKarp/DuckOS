//! The DACOS multi-call binary.
//!
//! One binary whose applets share text pages (docs/software-architecture.md §6):
//! `dacos audiod`, `dacos shell`, `dacos rec` and, from stage 5, `dacos init`.
//! Nothing is implemented yet; stage 1 only fixes the shape.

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
        Some(name) if APPLETS.iter().any(|(n, _)| *n == name) => {
            eprintln!("dacos {name}: not implemented yet");
            ExitCode::from(2)
        }
        _ => {
            eprintln!("usage: dacos <applet>\n");
            for (name, what) in APPLETS {
                eprintln!("  {name:<8}{what}");
            }
            ExitCode::from(64)
        }
    }
}
