//! `dacos-sync`: the DACOS companion for the Mac.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use dacos_daily::date::parse_date;
use dacos_daily::{Params, RefreshOptions, demo, refresh};
use dacos_events::{Event, Reader, Writer};
use dacos_library::{ScanOptions, Sounds, Styles, scan};
use dacos_rec::RewardParams;
use dacos_sync::history::{self, Play, Source};
use dacos_sync::import::{ImportOptions, ImportReport, import, library_from_plays};
use dacos_sync::libindex::LibIndex;
use dacos_sync::mixes;
use dacos_sync::replay::{ReplayOptions, replay};
use dacos_sync::report::summarize;
use dacos_sync::timeutil::format_date;

const USAGE: &str = "\
dacos-sync: import listening history and replay the DACOS recommender against it

USAGE
  dacos-sync scan --music <folder> --library <library.tsv> [--forget-missing]
      Read the tags of every audio file under the folder and create or update
      the library index. Tracks keep their ids across rescans, renames and
      moves. Files are only read, never changed.

  dacos-sync library-from-history --out <library.tsv> <history sources>
      Build a stand-in library from the history itself: every distinct track
      that was played. Lets you replay before any music files exist.

  dacos-sync import --library <library.tsv> --out <events.log> <history sources>
                    [--ghosts <ghosts.tsv>] [--utc-offset <hours>]
      Match history to library tracks and write an event log.

  dacos-sync replay --library <library.tsv> --events <events.log>...
                    [--weeks <n>] [--step-days <n>] [--horizon-days <n>] [--json <out.json>]
      Generate the mixes for past dates and compare them with what was played next.

  dacos-sync report --events <events.log>...
      Skip rates and listening time from an event log.

  dacos-sync mixes [--library <library.tsv> [--events <events.log>...]]
                   [--state <today.tsv>] [--sounds <sounds> [--styles <styles>]]
                   [--date YYYY-MM-DD] [--utc-offset <hours>]
      Print today's mixes with the reason for every track. With --state the
      mixes are kept in that file until tomorrow (the simulator reads the same
      file); --force builds them again. --date shows another day and saves
      nothing. With no --library, an invented library and listener are used.

HISTORY SOURCES (each takes a file or a folder, and may be repeated)
  --spotify <path>        Extended streaming history (Streaming_History_Audio_*.json)
  --listenbrainz <path>   ListenBrainz export (.jsonl or .json)
  --lastfm <path>         Scrobbles as CSV
  --apple-music <file>    Music.app Library.xml
  --spread-play-counts    Music.app only: turn play counts into that many plays,
                          spaced evenly since the track was added (invents timestamps)

OTHER
  --force                 Overwrite an existing output file
  --forget-missing        scan: drop tracks whose files are gone instead of
                          keeping them (and their ids) in case they come back
";

#[derive(Default)]
struct Args {
    sources: Vec<(Source, PathBuf)>,
    spread_play_counts: bool,
    library: Option<PathBuf>,
    music: Option<PathBuf>,
    forget_missing: bool,
    out: Option<PathBuf>,
    ghosts: Option<PathBuf>,
    events: Vec<PathBuf>,
    json: Option<PathBuf>,
    state: Option<PathBuf>,
    sounds: Option<PathBuf>,
    styles: Option<PathBuf>,
    date: Option<String>,
    utc_offset_hours: f32,
    weeks: Option<usize>,
    step_days: Option<u32>,
    horizon_days: Option<u32>,
    force: bool,
}

fn parse_args(mut raw: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut args = Args::default();
    while let Some(flag) = raw.next() {
        let mut value = |what: &str| raw.next().ok_or(format!("{flag} needs {what}"));
        let number = |text: String| {
            text.parse::<f32>()
                .map_err(|_| format!("`{text}` is not a number"))
        };
        match flag.as_str() {
            "--spotify" => args
                .sources
                .push((Source::Spotify, value("a path")?.into())),
            "--listenbrainz" => args
                .sources
                .push((Source::ListenBrainz, value("a path")?.into())),
            "--lastfm" => args.sources.push((Source::LastFm, value("a path")?.into())),
            "--apple-music" => args
                .sources
                .push((Source::AppleMusic, value("a file")?.into())),
            "--spread-play-counts" => args.spread_play_counts = true,
            "--library" => args.library = Some(value("a file")?.into()),
            "--music" => args.music = Some(value("a folder")?.into()),
            "--forget-missing" => args.forget_missing = true,
            "--out" => args.out = Some(value("a file")?.into()),
            "--ghosts" => args.ghosts = Some(value("a file")?.into()),
            "--events" => args.events.push(value("a file")?.into()),
            "--json" => args.json = Some(value("a file")?.into()),
            "--state" => args.state = Some(value("a file")?.into()),
            "--sounds" => args.sounds = Some(value("a file")?.into()),
            "--styles" => args.styles = Some(value("a file")?.into()),
            "--date" => args.date = Some(value("a date")?),
            "--utc-offset" => args.utc_offset_hours = number(value("hours")?)?,
            "--weeks" => args.weeks = Some(number(value("a number")?)? as usize),
            "--step-days" => args.step_days = Some(number(value("a number")?)? as u32),
            "--horizon-days" => args.horizon_days = Some(number(value("a number")?)? as u32),
            "--force" => args.force = true,
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    Ok(args)
}

fn need<'a>(value: &'a Option<PathBuf>, flag: &str) -> Result<&'a Path, String> {
    value.as_deref().ok_or(format!("{flag} is required"))
}

/// Refuses to overwrite a file unless `--force` was given.
fn writable(path: &Path, force: bool) -> Result<(), String> {
    if path.exists() && !force {
        return Err(format!(
            "{} already exists; pass --force to overwrite it",
            path.display()
        ));
    }
    Ok(())
}

fn read_history(args: &Args) -> Result<Vec<Play>, String> {
    if args.sources.is_empty() {
        return Err(
            "no history source given (--spotify, --listenbrainz, --lastfm or --apple-music)"
                .to_string(),
        );
    }
    let mut plays = Vec::new();
    for (source, path) in &args.sources {
        let (found, files) = history::read_path(*source, path, args.spread_play_counts)?;
        println!(
            "{}: {} plays in {} file(s) under {}",
            source.name(),
            found.len(),
            files,
            path.display()
        );
        if files == 0 {
            eprintln!(
                "  warning: no {} history files were found there",
                source.name()
            );
        }
        plays.extend(found);
    }
    Ok(plays)
}

fn read_events(paths: &[PathBuf]) -> Result<Vec<Event>, String> {
    if paths.is_empty() {
        return Err("--events is required".to_string());
    }
    let mut events = Vec::new();
    for path in paths {
        let context = |e: std::io::Error| format!("{}: {e}", path.display());
        for event in Reader::open(path).map_err(context)? {
            events.push(event.map_err(context)?);
        }
    }
    Ok(events)
}

fn print_import_report(report: &ImportReport) {
    println!(
        "\n  {:<14}{:>8}{:>10}{:>8}{:>8}{:>8}{:>11}{:>8}",
        "", "plays", "by id", "exact", "loose", "fuzzy", "unmatched", "rate"
    );
    let row = |name: &str, c: &dacos_sync::import::SourceCounts| {
        println!(
            "  {:<14}{:>8}{:>10}{:>8}{:>8}{:>8}{:>11}{:>7.1}%",
            name,
            c.plays,
            c.by_identifier,
            c.exact,
            c.loose,
            c.fuzzy,
            c.plays - c.matched(),
            c.match_rate() * 100.0
        );
    };
    for (source, counts) in &report.sources {
        row(source.name(), counts);
    }
    let total = report.total();
    if report.sources.len() > 1 {
        row("all", &total);
    }
    if total.match_rate() < 0.6 {
        println!(
            "\n  Only {:.0}% of plays matched a library track. Below about 60%, replay results\n  \
             say little about this library.",
            total.match_rate() * 100.0
        );
    }
    if !report.unmatched_artists.is_empty() {
        println!("\n  Most-played artists with no match in the library:");
        for (artist, plays) in report.unmatched_artists.iter().take(10) {
            println!("    {plays:>6}  {artist}");
        }
    }
}

fn run_scan(args: &Args) -> Result<(), String> {
    let music = need(&args.music, "--music")?;
    let library = need(&args.library, "--library")?;
    if !music.is_dir() {
        return Err(format!("{} is not a folder", music.display()));
    }
    let previous = if library.exists() {
        let index = LibIndex::read(library)?;
        if index.tracks.iter().any(|t| t.path.is_empty()) {
            return Err(format!(
                "{} holds tracks that do not come from files (a stand-in library built from history).\n\
                 Scanning into it would mark them all as missing. Give the scan its own --library file.",
                library.display()
            ));
        }
        index
    } else {
        LibIndex::default()
    };
    let known = previous.tracks.len();
    let options = ScanOptions {
        forget_missing: args.forget_missing,
    };
    let (index, report) =
        scan(music, &previous, &options).map_err(|e| format!("{}: {e}", music.display()))?;
    index.write(library)?;

    println!("{} audio files under {}", report.files, music.display());
    println!(
        "  {} new, {} unchanged, {} re-read, {} moved or renamed, {} back after being missing",
        report.new, report.unchanged, report.updated, report.moved, report.returned
    );
    if report.missing > 0 {
        println!(
            "  {} tracks are missing: their files were not found. They keep their ids in case\n  \
             the files come back; --forget-missing drops them.",
            report.missing
        );
    }
    if report.forgotten > 0 {
        println!(
            "  {} missing tracks were dropped; their ids will not be reused.",
            report.forgotten
        );
    }
    if !report.unreadable.is_empty() {
        println!("  {} files could not be read:", report.unreadable.len());
        for (path, error) in report.unreadable.iter().take(10) {
            println!("    {path}: {error}");
        }
        if report.unreadable.len() > 10 {
            println!("    … and {} more", report.unreadable.len() - 10);
        }
    }
    let copies = index.copies();
    if !copies.is_empty() {
        println!(
            "\n{} of the files are second copies of a song (same tags and length, another folder\n\
             or format). Each such song is listed and offered once.",
            copies.len()
        );
    }
    let c = report.coverage;
    if c.tracks > 0 {
        let pct = |n: usize| format!("{:.0}%", n as f64 * 100.0 / c.tracks as f64);
        println!("\nTags on the {} tracks present:", c.tracks);
        println!(
            "  artist {}, title {}, album {}, genre {}, year {}, ISRC {}, MusicBrainz id {}",
            pct(c.artist),
            pct(c.title),
            pct(c.album),
            pct(c.genre),
            pct(c.year),
            pct(c.isrc),
            pct(c.mb_recording)
        );
        if c.genre * 2 < c.tracks {
            println!(
                "  Fewer than half the tracks have a genre. Until audio analysis exists, genres are\n  \
                 what tells one taste from another, so the mixes' themes will be rough."
            );
        }
    }
    println!(
        "\n{} {} with {} tracks",
        if known == 0 { "Wrote" } else { "Updated" },
        library.display(),
        index.tracks.len()
    );
    Ok(())
}

fn library_from_history(args: &Args) -> Result<(), String> {
    let out = need(&args.out, "--out")?;
    writable(out, args.force)?;
    let plays = read_history(args)?;
    let index = library_from_plays(&plays);
    index.write(out)?;
    let tagged = index.tracks.iter().filter(|t| !t.genres.is_empty()).count();
    println!("\nWrote {} tracks to {}", index.tracks.len(), out.display());
    println!(
        "This is a stand-in built from what was played, not your real library: it has no\n\
         owned-but-unheard music, and {tagged} of its tracks have a genre tag. Without genres,\n\
         albums can only be grouped by artist, so the mixes' themes will be arbitrary."
    );
    Ok(())
}

fn run_import(args: &Args) -> Result<(), String> {
    let out = need(&args.out, "--out")?;
    writable(out, args.force)?;
    if let Some(ghosts) = &args.ghosts {
        writable(ghosts, args.force)?;
    }
    let index = LibIndex::read(need(&args.library, "--library")?)?;
    let plays = read_history(args)?;
    let options = ImportOptions {
        utc_offset_hours: args.utc_offset_hours,
        ..ImportOptions::default()
    };
    let imported = import(&index, &plays, &options);
    print_import_report(&imported.report);

    let io = |e: std::io::Error| format!("{}: {e}", out.display());
    let file = std::fs::File::create(out).map_err(io)?;
    let mut writer = Writer::create(std::io::BufWriter::new(file)).map_err(io)?;
    for event in &imported.events {
        writer.append(event).map_err(io)?;
    }
    writer.flush().map_err(io)?;
    match imported.report.period {
        Some((first, last)) => println!(
            "\nWrote {} events ({} to {}) to {}",
            imported.events.len(),
            format_date(i64::from(first)),
            format_date(i64::from(last)),
            out.display()
        ),
        None => println!(
            "\nNo play matched the library; {} is an empty log.",
            out.display()
        ),
    }

    if let Some(path) = &args.ghosts {
        let mut text = String::from("start\tsource\tartist\talbum\ttitle\tlistened_ms\n");
        for g in &imported.ghosts {
            let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
            let listened = g.listened_ms.map_or(String::new(), |ms| ms.to_string());
            text.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\n",
                g.start,
                g.source.name(),
                clean(&g.artist),
                clean(&g.album),
                clean(&g.title),
                listened
            ));
        }
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        println!(
            "Wrote {} unmatched plays to {}",
            imported.ghosts.len(),
            path.display()
        );
    }
    Ok(())
}

fn run_replay(args: &Args) -> Result<(), String> {
    let index = LibIndex::read(need(&args.library, "--library")?)?;
    // A song stored twice is one track; a play of either file counts for it.
    let copies = index.copies();
    let events: Vec<_> = read_events(&args.events)?
        .into_iter()
        .map(|e| copies.settle(e))
        .collect();
    if let Some(json) = &args.json {
        writable(json, args.force)?;
    }
    let mut options = ReplayOptions::default();
    if let Some(weeks) = args.weeks {
        options.steps = weeks;
    }
    if let Some(days) = args.step_days {
        // --weeks counts dates; with a shorter step, keep the same span.
        options.steps = options.steps * options.step_days as usize / days.max(1) as usize;
        options.step_days = days;
    }
    if let Some(days) = args.horizon_days {
        options.horizon_days = days;
    }
    let lib = index.to_rec();
    println!(
        "Library: {} tracks, {} albums, {} artists. Events: {}.\n",
        lib.len(),
        lib.albums().len(),
        lib.artists().len(),
        events.len()
    );
    let result = replay(&lib, &events, &options)?;
    print!("{}", result.to_text());
    if let Some(path) = &args.json {
        let text = serde_json::to_string_pretty(&result.to_json()).map_err(|e| e.to_string())?;
        std::fs::write(path, text + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
        println!("\nWrote {}", path.display());
    }
    Ok(())
}

fn run_report(args: &Args) -> Result<(), String> {
    let events = read_events(&args.events)?;
    print!("{}", summarize(&events, &RewardParams::default()).to_text());
    Ok(())
}

fn run_mixes(args: &Args) -> Result<(), String> {
    let offset = (args.utc_offset_hours * 3600.0) as i32;
    let mut now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32);
    if let Some(date) = &args.date {
        let day = parse_date(date).ok_or(format!("`{date}` is not a date (YYYY-MM-DD)"))?;
        // Noon of that day, local time.
        now = (i64::from(day) * 86_400 + 12 * 3600 - i64::from(offset)).max(0) as u32;
    }
    let (index, events) = match &args.library {
        Some(path) => {
            let events = if args.events.is_empty() {
                Vec::new()
            } else {
                read_events(&args.events)?
            };
            (LibIndex::read(path)?, events)
        }
        None if args.events.is_empty() && args.state.is_none() => {
            let index = demo::library();
            let events = demo::history(&index, now);
            println!("(No --library given: an invented library and listener.)\n");
            (index, events)
        }
        None => return Err("--events and --state need --library".to_string()),
    };
    let options = RefreshOptions {
        force: args.force,
        save: args.date.is_none(),
    };
    let got = refresh(
        &index,
        &events,
        args.state.as_deref(),
        now,
        offset,
        &Params {
            sounds: match &args.sounds {
                Some(path) => Sounds::read(path)?,
                None => Sounds::default(),
            },
            styles: match &args.styles {
                Some(path) => Styles::read(path)?,
                None => Styles::default(),
            },
            ..Params::default()
        },
        options,
    )?;
    if let Some(warning) = &got.warning {
        eprintln!("dacos-sync: {warning}");
    }
    let how = match (&args.state, got.loaded, options.save) {
        (Some(path), true, _) => format!("loaded from {}", path.display()),
        (Some(path), false, true) => format!("built now, saved to {}", path.display()),
        _ => "built now, not saved".to_string(),
    };
    print!("{}", mixes::to_text(&index, &got.today, &how, now, offset));
    Ok(())
}

fn main() -> ExitCode {
    let mut raw = std::env::args().skip(1);
    let command = raw.next().unwrap_or_default();
    if matches!(command.as_str(), "" | "-h" | "--help" | "help") {
        print!("{USAGE}");
        return if command.is_empty() {
            ExitCode::from(64)
        } else {
            ExitCode::SUCCESS
        };
    }
    let args = match parse_args(raw) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("dacos-sync: {message}\n\nRun `dacos-sync --help` for usage.");
            return ExitCode::from(64);
        }
    };
    let result = match command.as_str() {
        "scan" => run_scan(&args),
        "library-from-history" => library_from_history(&args),
        "import" => run_import(&args),
        "replay" => run_replay(&args),
        "report" => run_report(&args),
        "mixes" => run_mixes(&args),
        other => {
            eprintln!(
                "dacos-sync: unknown command `{other}`\n\nRun `dacos-sync --help` for usage."
            );
            return ExitCode::from(64);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("dacos-sync: {message}");
            ExitCode::FAILURE
        }
    }
}
