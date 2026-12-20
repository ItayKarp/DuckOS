//! `dacos update`: the parts of an update by hand, for trying them on the
//! player. The page in Settings is still to come (docs/update-plan.md).

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use dacos_net::time::RESOLV_CONF;
use dacos_net::update::{ADDRESS, KEYS, Source, Version};

pub const USAGE: &str =
    "usage: dacos update look | get --data <folder> | try <https address of any file>";

fn running() -> Version {
    Version::parse(env!("DACOS_VERSION")).expect("build.rs gives it its number")
}

/// Looks for a newer version; with a folder, fetches it there. It is not
/// put in: nothing but the listener's choice in DACOS does that.
pub fn look(folder: Option<&Path>) -> Result<(), String> {
    let source = Source::new(ADDRESS, KEYS, Path::new(RESOLV_CONF));
    let found = source.look(running()).map_err(|why| why.to_string())?;
    let Some(release) = found else {
        println!("{} is the newest", running());
        return Ok(());
    };
    println!("{} is newer, {} bytes", release.version, release.size);
    for line in &release.notes {
        println!("  {line}");
    }
    if let Some(folder) = folder {
        let began = Instant::now();
        source
            .fetch(&release, folder, &mut |_| (), &AtomicBool::new(false))
            .map_err(|why| why.to_string())?;
        println!(
            "fetched and checked in {:.1} s",
            began.elapsed().as_secs_f64()
        );
    }
    Ok(())
}

/// Fetches any file over a secure connection and throws it away.
pub fn try_out(address: &str) -> Result<(), String> {
    if !address.starts_with("https://") {
        return Err(USAGE.to_string());
    }
    let source = Source::new(address, KEYS, Path::new(RESOLV_CONF));
    let began = Instant::now();
    let bytes = source.try_out(address).map_err(|why| why.to_string())?;
    let took = began.elapsed().as_secs_f64();
    println!(
        "{bytes} bytes in {took:.1} s, {:.0} kB/s",
        bytes as f64 / 1000.0 / took
    );
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines().filter(|l| l.starts_with("VmHWM")) {
        println!("memory at the most: {}", line[6..].trim());
    }
    Ok(())
}
