//! `dacos covers`: makes the small covers for a whole card now, and says how
//! long each took.
//!
//! DACOS makes them as they are first seen, so this is never needed. It is
//! for measuring, and for a card with a great deal of new music on it.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use dacos_daily::{CardCovers, Sources, catalog};
use dacos_library::{LibIndex, ScanOptions, scan};
use dacos_ui_model::covers::{Covers, Sides, Size};

/// The sizes the screens use; `Ui::cover_sides` is where they come from.
pub const SIDES: Sides = Sides {
    thumb: 36,
    full: 132,
};

/// Makes every cover of the music in `music`, keeping them in `data`. The
/// index kept there is read, to save opening files, but not changed.
pub fn run(music: &Path, data: &Path) -> Result<String, String> {
    let saved = LibIndex::read(&data.join("library.tsv")).unwrap_or_default();
    let (index, report) = scan(music, &saved, &ScanOptions::default())
        .map_err(|e| format!("{}: {e}", music.display()))?;
    let catalog = catalog(&index, None, 0, 0);
    let sources = Sources::new(&catalog, &index, music);
    let (begun, ready) = mpsc::channel();
    let mut covers = CardCovers::start(sources, SIDES, Some(data.join("covers")), move || {
        let _ = begun.send(());
    });
    let _ = ready.recv();

    let (mut times, mut without) = (Vec::new(), Vec::new());
    for album in catalog.albums() {
        let started = Instant::now();
        covers.ask(album.id, Size::Full);
        let cover = loop {
            if let Some((_, _, cover)) = covers.take() {
                break cover;
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        times.push(started.elapsed().as_secs_f64() * 1000.0);
        if cover.is_none() {
            without.push(album.title.as_str());
        }
    }
    times.sort_by(f64::total_cmp);
    let at = |part: f64| times[((times.len() - 1) as f64 * part) as usize];
    let mut text = format!("{} songs, {} albums\n", report.files, times.len());
    if !times.is_empty() {
        text += &format!(
            "covers   {} of {}; each {:.0} ms (middle), {:.0} ms (slowest); {:.1} s in all\n",
            times.len() - without.len(),
            times.len(),
            at(0.5),
            at(1.0),
            times.iter().sum::<f64>() / 1000.0
        );
    }
    for title in without {
        text += &format!("  no cover: {title}\n");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sizes_are_the_ones_the_screens_use() {
        let app = dacos_ui_model::App::new(
            dacos_ui_model::catalog::demo(),
            Box::new(dacos_ui_model::FakePlayer::new()),
        );
        assert_eq!(dacos_ui::Ui::new(app).unwrap().cover_sides(), SIDES);
    }
}
