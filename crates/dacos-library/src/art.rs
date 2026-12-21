//! Album covers: finding an album's picture, scaling it to the sizes the
//! panel shows, and keeping the result so that it is done once.
//!
//! The picture is `cover.jpg` (or one of a few other usual names) in the
//! album's folder, or else the one inside a track. Both are typically 1000
//! pixels across, and the player has some 17 MB of memory free while it
//! runs, so a picture is never held whole if that can be helped: a JPEG is
//! decoded at a fraction of its size and a PNG is shrunk row by row. One
//! that would still take too much is refused.
//!
//! What is kept, one small file an album, is a copy that can be deleted at
//! any time: it is made again from the music.

use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use lofty::picture::PictureType;
use lofty::prelude::*;

/// The names a cover goes by in an album's folder, best first.
const NAMES: [&str; 4] = ["cover", "folder", "front", "album"];
const EXTENSIONS: [&str; 3] = ["jpg", "jpeg", "png"];

/// The most memory decoding one picture may take, in bytes.
const MOST_MEMORY: usize = 8 << 20;
/// Pictures larger than this each way are not opened at all.
const MOST_PIXELS: u32 = 8192;

const MAGIC: &[u8; 8] = b"DCOV0001";
const HEADER: usize = 8 + 8 + 2 + 2;

/// Where one album's picture is to be looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// One of the album's files.
    pub track: PathBuf,
    /// The folder holds this album and no other, so a picture in it is this
    /// album's.
    pub own_folder: bool,
}

/// An album's cover at both sizes, square, in the panel's colours (RGB565),
/// dithered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scaled {
    pub thumb: Vec<u16>,
    pub full: Vec<u16>,
}

/// The sides of the two sizes, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sides {
    pub thumb: usize,
    pub full: usize,
}

/// FNV-1a: the same on every machine and in every version, unlike the
/// standard library's hasher, which is what a name on a card needs.
fn hash(parts: &[&[u8]]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for part in parts {
        // The end of each part counts too, so that "ab","c" is not "a","bc".
        for &b in part.iter().chain(&[0xff]) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// The name of the file an album's scaled cover is kept in. `key` says which
/// album, and does not change from run to run: its folder, for most.
pub fn kept_name(key: &str) -> String {
    format!("{:016x}.cover", hash(&[key.as_bytes()]))
}

/// The pictures in `folder` that go by a cover's name, best first.
fn folder_pictures(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<(usize, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let extension = path.extension()?.to_str()?.to_ascii_lowercase();
            let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
            let rank = NAMES.iter().position(|n| *n == stem)?;
            (EXTENSIONS.contains(&extension.as_str())).then_some((rank, path))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, path)| path).collect()
}

/// Says which files a kept cover was made from. Another picture, or one
/// added or taken away, gives another stamp.
fn stamp(files: &[PathBuf]) -> u64 {
    let mut h = 0;
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let meta = std::fs::metadata(path).ok();
        let size = meta.as_ref().map_or(0, |m| m.len());
        let mtime = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        h = hash(&[
            &u64::to_le_bytes(h),
            name.as_bytes(),
            &size.to_le_bytes(),
            &mtime.to_le_bytes(),
        ]);
    }
    h
}

/// The cover of the album at `source`, at both sizes.
///
/// `kept` is the file the result is kept in; it is used if it was made from
/// the same picture, and written otherwise. An album with no picture is
/// `Ok(None)`; one whose pictures cannot be read is an error.
pub fn cover(source: &Source, sides: Sides, kept: Option<&Path>) -> Result<Option<Scaled>, String> {
    let mut files = match source.track.parent() {
        Some(folder) if source.own_folder => folder_pictures(folder),
        _ => Vec::new(),
    };
    files.push(source.track.clone());
    let stamp = stamp(&files);
    if let Some(scaled) = kept.and_then(|path| read_kept(path, stamp, sides)) {
        return Ok(Some(scaled));
    }

    let mut why = None;
    for file in &files {
        let square = if *file == source.track {
            match embedded(file) {
                Ok(Some(data)) => decode(Cursor::new(data), sides.full),
                Ok(None) => continue,
                Err(e) => Err(e),
            }
        } else {
            File::open(file)
                .map_err(|e| e.to_string())
                .and_then(|f| decode(BufReader::new(f), sides.full))
        };
        match square {
            Ok(square) => {
                let scaled = Scaled {
                    thumb: to_panel(&resample(&square, sides.thumb), sides.thumb),
                    full: to_panel(&resample(&square, sides.full), sides.full),
                };
                if let Some(path) = kept {
                    // Without it the cover is only made again next time.
                    let _ = write_kept(path, stamp, sides, &scaled);
                }
                return Ok(Some(scaled));
            }
            Err(e) => {
                why.get_or_insert(format!("{}: {e}", file.display()));
            }
        }
    }
    why.map_or(Ok(None), Err)
}

/// The picture inside an audio file: the front cover, or the first there is.
fn embedded(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let file = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let pictures = || file.tags().iter().flat_map(|t| t.pictures());
    Ok(pictures()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| pictures().next())
        .map(|p| p.data().to_vec()))
}

/// A square picture, red, green and blue, eight bits each.
struct Square {
    side: usize,
    rgb: Vec<u8>,
}

/// Cuts the middle square out of a picture given row by row, and shrinks it
/// by a whole number on the way, to no less than twice what is wanted.
struct Squeeze {
    left: usize,
    top: usize,
    /// Pixels each way that become one.
    step: usize,
    side: usize,
    sums: Vec<u32>,
    rgb: Vec<u8>,
}

impl Squeeze {
    fn new(width: usize, height: usize, wanted: usize) -> Squeeze {
        let across = width.min(height);
        let step = (across / (2 * wanted)).max(1);
        let side = across / step;
        Squeeze {
            left: (width - side * step) / 2,
            top: (height - side * step) / 2,
            step,
            side,
            sums: vec![0; side * 3],
            rgb: Vec::with_capacity(side * side * 3),
        }
    }

    /// Takes row `y`; `at` gives the colour of one of its pixels.
    fn row(&mut self, y: usize, at: impl Fn(usize) -> [u8; 3]) {
        let Some(y) = y.checked_sub(self.top) else {
            return;
        };
        if y >= self.side * self.step {
            return;
        }
        let mut x = self.left;
        for sum in self.sums.as_chunks_mut::<3>().0 {
            for _ in 0..self.step {
                for (sum, c) in sum.iter_mut().zip(at(x)) {
                    *sum += u32::from(c);
                }
                x += 1;
            }
        }
        if (y + 1).is_multiple_of(self.step) {
            let pixels = (self.step * self.step) as u32;
            for sum in &mut self.sums {
                self.rgb.push(((*sum + pixels / 2) / pixels) as u8);
                *sum = 0;
            }
        }
    }

    fn finish(self) -> Result<Square, String> {
        if self.side == 0 || self.rgb.len() != self.side * self.side * 3 {
            return Err("the picture ends early".into());
        }
        Ok(Square {
            side: self.side,
            rgb: self.rgb,
        })
    }
}

/// Whether `picture` is one that DACOS can show, or why not: some are of a
/// kind that takes more memory than there is.
pub fn shows(picture: &[u8]) -> Result<(), String> {
    decode(Cursor::new(picture), 240).map(|_| ())
}

/// A picture in memory, square, `side` pixels each way and in the panel's
/// colours.
pub fn small(picture: &[u8], side: usize) -> Result<Vec<u16>, String> {
    let square = decode(Cursor::new(picture), side)?;
    Ok(to_panel(&resample(&square, side), side))
}

/// Whether a song that goes into `folder` has a picture that DACOS can show:
/// one in the folder, or one inside `song`, which may be elsewhere still.
pub fn has_picture(song: &Path, folder: &Path) -> bool {
    let opens = |path: PathBuf| {
        File::open(path).is_ok_and(|file| decode(BufReader::new(file), 240).is_ok())
    };
    folder_pictures(folder).into_iter().any(opens)
        || matches!(embedded(song), Ok(Some(picture)) if shows(&picture).is_ok())
}

/// Reads a JPEG or a PNG, whatever its file is called.
fn decode(mut input: impl BufRead + Seek, wanted: usize) -> Result<Square, String> {
    let start = input.fill_buf().map_err(|e| e.to_string())?;
    if start.starts_with(&[0xff, 0xd8]) {
        decode_jpeg(input, wanted)
    } else if start.starts_with(b"\x89PNG") {
        decode_png(input, wanted)
    } else {
        Err("not a JPEG or a PNG".into())
    }
}

fn check_size(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > MOST_PIXELS || height > MOST_PIXELS {
        return Err(format!("{width} by {height} pixels"));
    }
    Ok(())
}

fn decode_jpeg(input: impl Read, wanted: usize) -> Result<Square, String> {
    use jpeg_decoder::{CodingProcess, Decoder, PixelFormat};
    let mut decoder = Decoder::new(input);
    decoder.read_info().map_err(|e| e.to_string())?;
    let info = decoder.info().ok_or("no size given")?;
    let (width, height) = (u32::from(info.width), u32::from(info.height));
    check_size(width, height)?;
    let channels = match info.pixel_format {
        PixelFormat::L8 => 1,
        PixelFormat::RGB24 => 3,
        other => return Err(format!("colours stored as {other:?}")),
    };
    // A progressive picture has to be gathered whole, two bytes a point,
    // before any of it can be drawn.
    let points = width as usize * height as usize * channels;
    if info.coding_process == CodingProcess::DctProgressive && points * 2 > MOST_MEMORY {
        return Err(format!(
            "a progressive JPEG of {width} by {height} pixels takes too much memory"
        ));
    }
    decoder.set_max_decoding_buffer_size(MOST_MEMORY);
    // An eighth, a quarter or half the size, whichever is still enough. The
    // shorter side is the one that has to be.
    let wanted_px = wanted as u32;
    let shorter = width.min(height);
    let ask = |side: u32| (side * wanted_px).div_ceil(shorter).min(side) as u16;
    let (w, h) = decoder
        .scale(ask(width), ask(height))
        .map_err(|e| e.to_string())?;
    let (w, h) = (usize::from(w), usize::from(h));
    let pixels = decoder.decode().map_err(|e| e.to_string())?;
    if pixels.len() < w * h * channels {
        return Err("the picture ends early".into());
    }
    let mut squeeze = Squeeze::new(w, h, wanted);
    for (y, row) in pixels.chunks_exact(w * channels).enumerate() {
        match channels {
            1 => squeeze.row(y, |x| [row[x]; 3]),
            _ => squeeze.row(y, |x| [row[x * 3], row[x * 3 + 1], row[x * 3 + 2]]),
        }
    }
    squeeze.finish()
}

fn decode_png(input: impl BufRead + Seek, wanted: usize) -> Result<Square, String> {
    let mut decoder = png::Decoder::new(input);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let (width, height) = (reader.info().width, reader.info().height);
    check_size(width, height)?;
    let interlaced = reader.info().interlaced;
    let channels = reader.output_color_type().0.samples();
    let (width, height) = (width as usize, height as usize);
    let pixel = |row: &[u8], x: usize| {
        let p = &row[x * channels..][..channels];
        // What can be seen through is seen on black.
        let over = |c: u8, a: u8| (u16::from(c) * u16::from(a) / 255) as u8;
        match *p {
            [l] => [l; 3],
            [l, a] => [over(l, a); 3],
            [r, g, b] => [r, g, b],
            [r, g, b, a] => [over(r, a), over(g, a), over(b, a)],
            _ => [0; 3],
        }
    };
    let mut squeeze = Squeeze::new(width, height, wanted);
    if interlaced {
        let size = reader.output_buffer_size().unwrap_or(usize::MAX);
        if size > MOST_MEMORY {
            return Err(format!(
                "an interlaced PNG of {width} by {height} pixels takes too much memory"
            ));
        }
        let mut whole = vec![0; size];
        reader.next_frame(&mut whole).map_err(|e| e.to_string())?;
        for (y, row) in whole.chunks_exact(width * channels).enumerate() {
            squeeze.row(y, |x| pixel(row, x));
        }
    } else {
        let mut y = 0;
        while let Some(row) = reader.next_row().map_err(|e| e.to_string())? {
            squeeze.row(y, |x| pixel(row.data(), x));
            y += 1;
        }
    }
    squeeze.finish()
}

/// `from` at `side` pixels each way: every new pixel is the average of the
/// part of the old picture it covers, by area.
fn resample(from: &Square, side: usize) -> Vec<u8> {
    let old = from.side;
    // In units of 1/side of an old pixel, new pixel `i` covers
    // [i·old, (i+1)·old) and old pixel `j` covers [j·side, (j+1)·side).
    let parts = |i: usize| {
        let (start, end) = (i * old, (i + 1) * old);
        (start / side..end.div_ceil(side)).map(move |j| {
            let weight = end.min((j + 1) * side) - start.max(j * side);
            (j, weight as u64)
        })
    };
    let total = (old * old) as u64;
    let mut out = Vec::with_capacity(side * side * 3);
    for y in 0..side {
        for x in 0..side {
            let mut sum = [0u64; 3];
            for (row, down) in parts(y) {
                for (column, across) in parts(x) {
                    let pixel = &from.rgb[(row * old + column) * 3..][..3];
                    for (sum, &c) in sum.iter_mut().zip(pixel) {
                        *sum += down * across * u64::from(c);
                    }
                }
            }
            out.extend(sum.map(|s| ((s + total / 2) / total) as u8));
        }
    }
    out
}

/// The panel's 16-bit colours, dithered so that a soft sky does not turn
/// into bands.
fn to_panel(rgb: &[u8], side: usize) -> Vec<u16> {
    const DITHER: [[u32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    rgb.as_chunks::<3>()
        .0
        .iter()
        .enumerate()
        .map(|(at, pixel)| {
            let round = DITHER[at / side % 4][at % side % 4];
            // Full white stays full white, so the steps are spread over 255.
            let level = |c: u8, most: u32| (u32::from(c) * most * 16 + round * 255) / (255 * 16);
            let [r, g, b] = *pixel;
            (level(r, 31) << 11 | level(g, 63) << 5 | level(b, 31)) as u16
        })
        .collect()
}

fn read_kept(path: &Path, stamp: u64, sides: Sides) -> Option<Scaled> {
    let data = std::fs::read(path).ok()?;
    let (header, pixels) = data.split_at_checked(HEADER)?;
    if header != header_for(stamp, sides) {
        return None;
    }
    let (thumb, full) = (sides.thumb * sides.thumb, sides.full * sides.full);
    if pixels.len() != (thumb + full) * 2 {
        return None;
    }
    let mut pixels = pixels
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&p| u16::from_le_bytes(p));
    Some(Scaled {
        thumb: pixels.by_ref().take(thumb).collect(),
        full: pixels.collect(),
    })
}

fn header_for(stamp: u64, sides: Sides) -> [u8; HEADER] {
    let mut header = [0; HEADER];
    header[..8].copy_from_slice(MAGIC);
    header[8..16].copy_from_slice(&stamp.to_le_bytes());
    header[16..18].copy_from_slice(&(sides.thumb as u16).to_le_bytes());
    header[18..20].copy_from_slice(&(sides.full as u16).to_le_bytes());
    header
}

/// Written beside its place and moved there, so that a card pulled out in
/// the middle leaves no half a cover.
fn write_kept(path: &Path, stamp: u64, sides: Sides, scaled: &Scaled) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut data = header_for(stamp, sides).to_vec();
    for pixel in scaled.thumb.iter().chain(&scaled.full) {
        data.extend(pixel.to_le_bytes());
    }
    let beside = path.with_extension("tmp");
    File::create(&beside)?.write_all(&data)?;
    std::fs::rename(&beside, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDES: Sides = Sides { thumb: 4, full: 10 };

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let path =
                std::env::temp_dir().join(format!("dacos-art-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Folder(path)
        }
        /// A source whose track is not there: only the folder can help.
        fn source(&self) -> Source {
            Source {
                track: self.0.join("01 - Song.flac"),
                own_folder: true,
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn png_of(width: u32, height: u32, at: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| at(x, y))
            .collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&data).unwrap();
        writer.finish().unwrap();
        out
    }

    const RED: u16 = 0xf800;
    const BLUE: u16 = 0x001f;

    /// Within a step or two of `want` in each colour.
    fn near(got: u16, want: u16) -> bool {
        let parts = |p: u16| [p >> 11, p >> 6 & 0x1f, p & 0x1f];
        parts(got)
            .iter()
            .zip(parts(want))
            .all(|(g, w)| g.abs_diff(w) <= 2)
    }

    #[test]
    fn the_middle_square_of_a_wide_picture_is_used() {
        let folder = Folder::new("wide");
        // Blue, a red square in the middle, blue.
        let picture = png_of(90, 30, |x, _| {
            if (30..60).contains(&x) {
                [255, 0, 0]
            } else {
                [0, 0, 255]
            }
        });
        std::fs::write(folder.0.join("cover.png"), picture).unwrap();
        let got = cover(&folder.source(), SIDES, None).unwrap().unwrap();
        assert_eq!((got.thumb.len(), got.full.len()), (16, 100));
        assert!(got.thumb.iter().chain(&got.full).all(|&p| p == RED));
    }

    #[test]
    fn a_picture_keeps_its_orientation_at_any_size() {
        // Red above, blue below; larger than wanted, odd, and smaller.
        for side in [97, 23, 6] {
            let data = png_of(side, side, |_, y| {
                if y < side / 2 {
                    [255, 0, 0]
                } else {
                    [0, 0, 255]
                }
            });
            let square = decode(Cursor::new(data), 10).unwrap();
            let full = to_panel(&resample(&square, 10), 10);
            assert!(full[..30].iter().all(|&p| p == RED), "{side}: {full:04x?}");
            assert!(full[70..].iter().all(|&p| p == BLUE), "{side}: {full:04x?}");
        }
    }

    #[test]
    fn jpegs_of_both_kinds_are_read_whatever_they_are_called() {
        // Red above, blue below, 64 by 64.
        for (kind, data) in [
            (
                "baseline",
                &include_bytes!("../tests/data/baseline.jpg")[..],
            ),
            (
                "progressive",
                &include_bytes!("../tests/data/progressive.jpg")[..],
            ),
        ] {
            let square = decode(Cursor::new(data), 10).unwrap();
            let full = to_panel(&resample(&square, 10), 10);
            assert!(near(full[5], RED), "{kind}: {:04x}", full[5]);
            assert!(near(full[95], BLUE), "{kind}: {:04x}", full[95]);
        }
        // A PNG that somebody named .jpg, as three on the owner's card were.
        let folder = Folder::new("misnamed");
        let picture = png_of(20, 20, |_, _| [255, 0, 0]);
        std::fs::write(folder.0.join("Cover.JPG"), picture).unwrap();
        let got = cover(&folder.source(), SIDES, None).unwrap().unwrap();
        assert!(got.full.iter().all(|&p| p == RED));
    }

    #[test]
    fn the_best_name_wins_and_a_bad_file_is_passed_over() {
        let folder = Folder::new("names");
        let write = |name: &str, colour: [u8; 3]| {
            std::fs::write(folder.0.join(name), png_of(20, 20, |_, _| colour)).unwrap();
        };
        write("folder.png", [0, 0, 255]);
        write("booklet.png", [0, 255, 0]);
        let first = |source: &Source| cover(source, SIDES, None).unwrap().unwrap().full[0];
        assert_eq!(first(&folder.source()), BLUE);
        write("cover.png", [255, 0, 0]);
        assert_eq!(first(&folder.source()), RED);
        std::fs::write(folder.0.join("cover.png"), b"not a picture").unwrap();
        assert_eq!(first(&folder.source()), BLUE);
    }

    #[test]
    fn a_folder_of_several_albums_lends_its_picture_to_none() {
        let folder = Folder::new("shared");
        std::fs::write(
            folder.0.join("cover.png"),
            png_of(20, 20, |_, _| [255, 0, 0]),
        )
        .unwrap();
        let source = Source {
            own_folder: false,
            ..folder.source()
        };
        // Only the track is asked, and here it cannot be read.
        assert!(cover(&source, SIDES, None).is_err());
    }

    #[test]
    fn a_kept_cover_is_used_until_the_picture_changes() {
        let folder = Folder::new("kept");
        let kept = folder.0.join("covers").join(kept_name("Artists/A/B"));
        let write = |side: u32, colour: [u8; 3]| {
            let data = png_of(side, side, |_, _| colour);
            std::fs::write(folder.0.join("cover.png"), data).unwrap();
        };
        write(20, [255, 0, 0]);
        let made = cover(&folder.source(), SIDES, Some(&kept)).unwrap();
        assert!(kept.exists());

        // Marked, to see that it is the kept one that comes back.
        let mut data = std::fs::read(&kept).unwrap();
        *data.last_mut().unwrap() ^= 1;
        std::fs::write(&kept, &data).unwrap();
        let again = cover(&folder.source(), SIDES, Some(&kept)).unwrap();
        assert_ne!(again, made);

        // Cut short (a card pulled out): made again.
        std::fs::write(&kept, &data[..data.len() / 2]).unwrap();
        assert_eq!(cover(&folder.source(), SIDES, Some(&kept)).unwrap(), made);

        // Another picture.
        write(40, [0, 0, 255]);
        let new = cover(&folder.source(), SIDES, Some(&kept))
            .unwrap()
            .unwrap();
        assert!(new.full.iter().all(|&p| p == BLUE));
    }

    #[test]
    fn white_stays_white_and_black_stays_black() {
        assert_eq!(to_panel(&[255; 48], 4), [0xffff; 16]);
        assert_eq!(to_panel(&[0; 48], 4), [0; 16]);
    }

    #[test]
    fn kept_names_never_change() {
        // Files on cards are called this.
        assert_eq!(
            kept_name("Artists/Air/Moon Safari"),
            kept_name("Artists/Air/Moon Safari")
        );
        assert_ne!(kept_name("a"), kept_name("b"));
        assert_eq!(kept_name(""), "af64724c8602eb6e.cover");
    }
}
