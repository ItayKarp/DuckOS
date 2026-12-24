//! The DACOS event log.
//!
//! An append-only file of fixed 16-byte records, one per finished play or
//! explicit feedback action. It is the one dataset DACOS cannot regenerate, so
//! the format is frozen here and guarded by a golden-bytes test.
//!
//! # File layout (little-endian)
//!
//! ```text
//! header, 16 bytes
//!   0..4    magic "DCEV"
//!   4       format version (1)
//!   5       record size in bytes (16)
//!   6..16   reserved, zero
//!
//! record, 16 bytes
//!   0..4    subject        u32  track id (for HideArtist/UnhideArtist, one of the
//!                               artist's tracks); pool item id for Discover* kinds
//!   4..8    time           u32  Unix seconds (UTC) when the play started / the action happened
//!   8..10   listened_s     u16  seconds actually heard, saturating
//!   10..12  duration_s     u16  track duration in seconds, saturating
//!   12      kind           u8   how the play ended (0x00 finished, 0x01 skipped, 0x02 replaced,
//!                               0x03 stopped, 0x04 failed, 0x05 scrobbled), or which
//!                               feedback action (0x10 and up)
//!   13      context        u8   low nibble: context kind; high nibble: experiment variant (0 = none)
//!   14      env            u8   bits 0-1 output route · bits 2-3 daypart · bit 4 weekend
//!                               bit 5 clock untrusted · bit 6 imported · bit 7 user started
//!   15      context_id     u8   mix slot, playlist number, kind of music, ...
//! ```
//!
//! # Compatibility rules
//!
//! * Unknown `kind`, context and route values are preserved, never rejected, so
//!   an older reader can still scan a newer log.
//! * A later version may grow the record by appending fields. Readers take the
//!   record size from the header and ignore bytes past the 16 they understand.
//! * The meaning of the first 16 bytes never changes within major version 1.
//!
//! Sessions, skip streaks and "what happened next" are derived when the log is
//! scanned; they are not stored.

use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// First four bytes of every event log.
pub const MAGIC: [u8; 4] = *b"DCEV";
/// Format version written by this crate.
pub const VERSION: u8 = 1;
/// Size of the file header in bytes.
pub const HEADER_SIZE: usize = 16;
/// Size of one record in bytes, as written by this crate.
pub const RECORD_SIZE: usize = 16;

/// How a play ended, or which feedback action was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The track played to its end.
    Finished,
    /// The user pressed next or previous.
    Skipped,
    /// The user started something else (another track, album or mix).
    Replaced,
    /// Playback was paused, stopped or powered off and nothing followed.
    /// Censored: not evidence of dislike.
    Stopped,
    /// Decode or I/O error.
    Failed,
    /// Heard, according to a scrobble imported from another service. It says
    /// the track was wanted. It says nothing about whether it would have been
    /// finished, because skipped plays are never scrobbled.
    Scrobbled,
    Like,
    Unlike,
    HideTrack,
    UnhideTrack,
    /// `subject` is one of the artist's tracks, which names the artist for
    /// as long as it is in the library. Artists have no lasting ids: their
    /// numbers change whenever the library gains or loses one.
    HideArtist,
    /// `subject` is one of the artist's tracks, as for `HideArtist`.
    UnhideArtist,
    /// "Not for this mix": `context_id` is the mix slot.
    NotForMix,
    /// What kind of music the song is, against what was made of it:
    /// `context_id` is the number of the kind, 0 to go by the rest again.
    SongIs,
    /// The same of all songs of its artist, whom `subject` names as for
    /// `HideArtist`.
    ArtistIs,
    /// `subject` is a discovery pool item id.
    DiscoverSave,
    /// `subject` is a discovery pool item id.
    DiscoverDismiss,
    /// The QR "get it" screen was opened. `subject` is a pool item id.
    DiscoverGet,
    /// A suggested item later appeared in the library. `subject` is a pool item id.
    DiscoverAcquired,
    /// A value this version does not know. Preserved as-is.
    Unknown(u8),
}

impl Kind {
    /// Whether `subject` is a track id for this kind of record (it is a
    /// discovery item id for the others). An unknown kind is
    /// not taken for a track.
    pub const fn subject_is_track(self) -> bool {
        matches!(
            self,
            Kind::Finished
                | Kind::Skipped
                | Kind::Replaced
                | Kind::Stopped
                | Kind::Failed
                | Kind::Scrobbled
                | Kind::Like
                | Kind::Unlike
                | Kind::HideTrack
                | Kind::UnhideTrack
                | Kind::HideArtist
                | Kind::UnhideArtist
                | Kind::NotForMix
                | Kind::SongIs
                | Kind::ArtistIs
        )
    }

    pub const fn to_u8(self) -> u8 {
        match self {
            Kind::Finished => 0x00,
            Kind::Skipped => 0x01,
            Kind::Replaced => 0x02,
            Kind::Stopped => 0x03,
            Kind::Failed => 0x04,
            Kind::Scrobbled => 0x05,
            Kind::Like => 0x10,
            Kind::Unlike => 0x11,
            Kind::HideTrack => 0x12,
            Kind::UnhideTrack => 0x13,
            Kind::HideArtist => 0x14,
            Kind::UnhideArtist => 0x15,
            Kind::NotForMix => 0x16,
            Kind::SongIs => 0x17,
            Kind::ArtistIs => 0x18,
            Kind::DiscoverSave => 0x20,
            Kind::DiscoverDismiss => 0x21,
            Kind::DiscoverGet => 0x22,
            Kind::DiscoverAcquired => 0x23,
            Kind::Unknown(v) => v,
        }
    }

    pub const fn from_u8(v: u8) -> Kind {
        match v {
            0x00 => Kind::Finished,
            0x01 => Kind::Skipped,
            0x02 => Kind::Replaced,
            0x03 => Kind::Stopped,
            0x04 => Kind::Failed,
            0x05 => Kind::Scrobbled,
            0x10 => Kind::Like,
            0x11 => Kind::Unlike,
            0x12 => Kind::HideTrack,
            0x13 => Kind::UnhideTrack,
            0x14 => Kind::HideArtist,
            0x15 => Kind::UnhideArtist,
            0x16 => Kind::NotForMix,
            0x17 => Kind::SongIs,
            0x18 => Kind::ArtistIs,
            0x20 => Kind::DiscoverSave,
            0x21 => Kind::DiscoverDismiss,
            0x22 => Kind::DiscoverGet,
            0x23 => Kind::DiscoverAcquired,
            other => Kind::Unknown(other),
        }
    }

    /// True for records that describe a play (as opposed to a feedback action).
    /// Unknown values below 0x10 are reserved for future play endings.
    pub const fn is_play(self) -> bool {
        self.to_u8() < 0x10
    }
}

/// What the user was playing from. Stored in four bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Context {
    None,
    /// A Daily Mix; `context_id` is the slot.
    Mix,
    Album,
    Artist,
    Search,
    /// Whole-library shuffle.
    ShuffleAll,
    Playlist,
    Discover,
    /// Track or album radio.
    Radio,
    Folder,
    /// A queue the user assembled by hand.
    Queue,
    /// A value (0..=15) this version does not know.
    Unknown(u8),
}

impl Context {
    pub const fn to_u8(self) -> u8 {
        match self {
            Context::None => 0,
            Context::Mix => 1,
            Context::Album => 2,
            Context::Artist => 3,
            Context::Search => 4,
            Context::ShuffleAll => 5,
            Context::Playlist => 6,
            Context::Discover => 7,
            Context::Radio => 8,
            Context::Folder => 9,
            Context::Queue => 10,
            Context::Unknown(v) => v & 0x0f,
        }
    }

    pub const fn from_u8(v: u8) -> Context {
        match v & 0x0f {
            0 => Context::None,
            1 => Context::Mix,
            2 => Context::Album,
            3 => Context::Artist,
            4 => Context::Search,
            5 => Context::ShuffleAll,
            6 => Context::Playlist,
            7 => Context::Discover,
            8 => Context::Radio,
            9 => Context::Folder,
            10 => Context::Queue,
            other => Context::Unknown(other),
        }
    }
}

/// Where the sound went. Stored in two bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Route {
    /// 3.5 mm single-ended.
    #[default]
    SingleEnded,
    /// 4.4 mm balanced.
    Balanced,
    Bluetooth,
    /// USB digital out or anything else.
    Other,
}

impl Route {
    pub const fn to_u8(self) -> u8 {
        match self {
            Route::SingleEnded => 0,
            Route::Balanced => 1,
            Route::Bluetooth => 2,
            Route::Other => 3,
        }
    }

    pub const fn from_u8(v: u8) -> Route {
        match v & 0x03 {
            0 => Route::SingleEnded,
            1 => Route::Balanced,
            2 => Route::Bluetooth,
            _ => Route::Other,
        }
    }
}

/// Local time of day when the play started. Stored in two bits.
///
/// Stored instead of derived because the log holds UTC seconds and the time
/// zone in force at the time is not otherwise known when the log is scanned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Daypart {
    /// 00:00–05:59
    #[default]
    Night,
    /// 06:00–11:59
    Morning,
    /// 12:00–17:59
    Afternoon,
    /// 18:00–23:59
    Evening,
}

impl Daypart {
    pub const fn to_u8(self) -> u8 {
        match self {
            Daypart::Night => 0,
            Daypart::Morning => 1,
            Daypart::Afternoon => 2,
            Daypart::Evening => 3,
        }
    }

    pub const fn from_u8(v: u8) -> Daypart {
        match v & 0x03 {
            0 => Daypart::Night,
            1 => Daypart::Morning,
            2 => Daypart::Afternoon,
            _ => Daypart::Evening,
        }
    }

    /// The daypart for a local hour (0..=23).
    pub const fn from_local_hour(hour: u8) -> Daypart {
        match hour {
            0..=5 => Daypart::Night,
            6..=11 => Daypart::Morning,
            12..=17 => Daypart::Afternoon,
            _ => Daypart::Evening,
        }
    }
}

/// Highest experiment variant id that fits in the record.
pub const MAX_VARIANT: u8 = 15;

/// One decoded record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Event {
    /// Track id for plays and track feedback; see [`Kind`] for the exceptions.
    pub subject: u32,
    /// Unix seconds (UTC).
    pub time: u32,
    /// Seconds actually heard. Zero for feedback records.
    pub listened_s: u16,
    /// Track duration in seconds. Zero for feedback records.
    pub duration_s: u16,
    pub kind: Kind,
    pub context: Context,
    /// Experiment variant, 0 = none, at most [`MAX_VARIANT`].
    pub variant: u8,
    pub route: Route,
    pub daypart: Daypart,
    pub weekend: bool,
    /// The wall clock had not been set from a trusted source when this was written.
    pub clock_untrusted: bool,
    /// Imported from another service's history, not heard on this device.
    pub imported: bool,
    /// The user explicitly picked this track (as opposed to it auto-advancing).
    pub user_started: bool,
    /// Mix slot, playlist number, ...
    pub context_id: u8,
}

impl Event {
    /// A play record with everything else at its default.
    pub fn play(track: u32, time: u32, listened_s: u16, duration_s: u16, kind: Kind) -> Event {
        Event {
            subject: track,
            time,
            listened_s,
            duration_s,
            kind,
            context: Context::None,
            variant: 0,
            route: Route::default(),
            daypart: Daypart::default(),
            weekend: false,
            clock_untrusted: false,
            imported: false,
            user_started: false,
            context_id: 0,
        }
    }

    /// A feedback record (like, hide, ...).
    pub fn feedback(subject: u32, time: u32, kind: Kind) -> Event {
        Event::play(subject, time, 0, 0, kind)
    }

    /// Fraction of the track that was heard, 0.0..=1.0. Zero when the duration is unknown.
    pub fn fraction(&self) -> f32 {
        if self.duration_s == 0 {
            0.0
        } else {
            (f32::from(self.listened_s) / f32::from(self.duration_s)).min(1.0)
        }
    }

    pub fn encode(&self) -> [u8; RECORD_SIZE] {
        let mut b = [0u8; RECORD_SIZE];
        b[0..4].copy_from_slice(&self.subject.to_le_bytes());
        b[4..8].copy_from_slice(&self.time.to_le_bytes());
        b[8..10].copy_from_slice(&self.listened_s.to_le_bytes());
        b[10..12].copy_from_slice(&self.duration_s.to_le_bytes());
        b[12] = self.kind.to_u8();
        b[13] = self.context.to_u8() | (self.variant.min(MAX_VARIANT) << 4);
        b[14] = self.route.to_u8()
            | (self.daypart.to_u8() << 2)
            | (u8::from(self.weekend) << 4)
            | (u8::from(self.clock_untrusted) << 5)
            | (u8::from(self.imported) << 6)
            | (u8::from(self.user_started) << 7);
        b[15] = self.context_id;
        b
    }

    /// Decodes the first [`RECORD_SIZE`] bytes of `b`. Never fails: unknown
    /// values are preserved.
    pub fn decode(b: &[u8; RECORD_SIZE]) -> Event {
        Event {
            subject: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            time: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            listened_s: u16::from_le_bytes([b[8], b[9]]),
            duration_s: u16::from_le_bytes([b[10], b[11]]),
            kind: Kind::from_u8(b[12]),
            context: Context::from_u8(b[13] & 0x0f),
            variant: b[13] >> 4,
            route: Route::from_u8(b[14]),
            daypart: Daypart::from_u8(b[14] >> 2),
            weekend: b[14] & (1 << 4) != 0,
            clock_untrusted: b[14] & (1 << 5) != 0,
            imported: b[14] & (1 << 6) != 0,
            user_started: b[14] & (1 << 7) != 0,
            context_id: b[15],
        }
    }
}

fn header_bytes() -> [u8; HEADER_SIZE] {
    let mut h = [0u8; HEADER_SIZE];
    h[0..4].copy_from_slice(&MAGIC);
    h[4] = VERSION;
    h[5] = RECORD_SIZE as u8;
    h
}

/// Validates a header and returns the record size it declares.
fn parse_header(h: &[u8; HEADER_SIZE]) -> io::Result<usize> {
    if h[0..4] != MAGIC {
        return Err(invalid("not a DACOS event log (bad magic)"));
    }
    if h[4] != VERSION {
        return Err(invalid("unsupported event log version"));
    }
    let record_size = usize::from(h[5]);
    if record_size < RECORD_SIZE {
        return Err(invalid("event log record size is smaller than 16 bytes"));
    }
    Ok(record_size)
}

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

/// Writes a new log to any `Write`: the header first, then records.
pub struct Writer<W: Write> {
    inner: W,
}

impl<W: Write> Writer<W> {
    /// Starts a new log by writing the header.
    pub fn create(mut inner: W) -> io::Result<Self> {
        inner.write_all(&header_bytes())?;
        Ok(Writer { inner })
    }

    pub fn append(&mut self, event: &Event) -> io::Result<()> {
        self.inner.write_all(&event.encode())
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }

    pub fn into_inner(self) -> W {
        self.inner
    }
}

/// An event log file opened for appending.
///
/// Opening repairs the one kind of damage a power cut can cause: a partial
/// record at the end of the file is cut off.
pub struct EventLog {
    file: File,
}

impl EventLog {
    /// Opens `path`, creating it with a header if it does not exist or is empty.
    pub fn open(path: impl AsRef<Path>) -> io::Result<EventLog> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let len = file.metadata()?.len();
        if len == 0 {
            file.write_all(&header_bytes())?;
        } else {
            if len < HEADER_SIZE as u64 {
                return Err(invalid("event log is shorter than its header"));
            }
            let mut h = [0u8; HEADER_SIZE];
            file.seek(SeekFrom::Start(0))?;
            file.read_exact(&mut h)?;
            let record_size = parse_header(&h)?;
            if record_size != RECORD_SIZE {
                return Err(invalid(
                    "event log was written with a different record size",
                ));
            }
            let torn = (len - HEADER_SIZE as u64) % RECORD_SIZE as u64;
            if torn != 0 {
                file.set_len(len - torn)?;
            }
        }
        file.seek(SeekFrom::End(0))?;
        Ok(EventLog { file })
    }

    /// Appends one record with a single write.
    pub fn append(&mut self, event: &Event) -> io::Result<()> {
        self.file.write_all(&event.encode())
    }

    /// Flushes file contents to storage. Call at track boundaries or on pause,
    /// not per sample.
    pub fn sync(&self) -> io::Result<()> {
        self.file.sync_data()
    }

    /// Number of records currently in the file.
    pub fn len(&self) -> io::Result<u64> {
        Ok((self.file.metadata()?.len() - HEADER_SIZE as u64) / RECORD_SIZE as u64)
    }

    pub fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }
}

/// Scans a log sequentially. Iterating yields records in file order; a partial
/// record at the end is ignored.
pub struct Reader<R: Read> {
    inner: BufReader<R>,
    record_size: usize,
    /// Scratch space for the tail of records longer than 16 bytes.
    extra: Vec<u8>,
}

impl<R: Read> Reader<R> {
    /// Reads and validates the header. Records are read in 64 KB chunks, so
    /// peak memory does not depend on the size of the log.
    pub fn new(inner: R) -> io::Result<Self> {
        let mut inner = BufReader::with_capacity(64 * 1024, inner);
        let mut h = [0u8; HEADER_SIZE];
        inner.read_exact(&mut h)?;
        let record_size = parse_header(&h)?;
        Ok(Reader {
            inner,
            record_size,
            extra: vec![0u8; record_size - RECORD_SIZE],
        })
    }
}

impl Reader<File> {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Reader::new(File::open(path)?)
    }
}

/// Fills `buf` completely, or reports how many bytes were available before the end.
fn read_full<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match r.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

impl<R: Read> Iterator for Reader<R> {
    type Item = io::Result<Event>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut b = [0u8; RECORD_SIZE];
        match read_full(&mut self.inner, &mut b) {
            Ok(n) if n < RECORD_SIZE => return None,
            Ok(_) => {}
            Err(e) => return Some(Err(e)),
        }
        if !self.extra.is_empty() {
            match read_full(&mut self.inner, &mut self.extra) {
                Ok(n) if n < self.record_size - RECORD_SIZE => return None,
                Ok(_) => {}
                Err(e) => return Some(Err(e)),
            }
        }
        Some(Ok(Event::decode(&b)))
    }
}

/// Reads a whole log into memory. Convenient for tests and the Mac tools; the
/// player scans with [`Reader`] instead.
pub fn read_all<R: Read>(r: R) -> io::Result<Vec<Event>> {
    Reader::new(r)?.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn sample() -> Event {
        Event {
            subject: 0x0102_0304,
            time: 1_797_000_000,
            listened_s: 215,
            duration_s: 240,
            kind: Kind::Finished,
            context: Context::Mix,
            variant: 3,
            route: Route::Balanced,
            daypart: Daypart::Evening,
            weekend: true,
            clock_untrusted: false,
            imported: true,
            user_started: true,
            context_id: 2,
        }
    }

    /// The format is frozen. If this test fails, the change breaks every log
    /// already written: add a new version instead of editing the layout.
    #[test]
    fn golden_bytes_are_frozen() {
        assert_eq!(
            header_bytes(),
            [b'D', b'C', b'E', b'V', 1, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        let bytes = sample().encode();
        assert_eq!(
            bytes,
            [
                0x04,
                0x03,
                0x02,
                0x01, // subject
                0x40,
                0x0b,
                0x1c,
                0x6b, // time 1_797_000_000 = 0x6b1c_0b40
                0xd7,
                0x00, // listened 215
                0xf0,
                0x00,        // duration 240
                0x00,        // Finished
                0x31,        // variant 3 | Mix
                0b1101_1101, // user_started | imported | weekend | Evening | Balanced
                0x02,        // slot 2
            ]
        );
        assert_eq!(Event::decode(&bytes), sample());
    }

    #[test]
    fn every_field_round_trips() {
        let kinds = (0u8..=255).map(Kind::from_u8);
        for (i, kind) in kinds.enumerate() {
            let i = i as u32;
            let e = Event {
                subject: i.wrapping_mul(2_654_435_761),
                time: u32::MAX - i,
                listened_s: (i * 257) as u16,
                duration_s: (i * 263) as u16,
                kind,
                context: Context::from_u8(i as u8),
                variant: (i % 16) as u8,
                route: Route::from_u8(i as u8),
                daypart: Daypart::from_u8((i / 4) as u8),
                weekend: i.is_multiple_of(2),
                clock_untrusted: i.is_multiple_of(3),
                imported: i.is_multiple_of(5),
                user_started: i.is_multiple_of(7),
                context_id: i as u8,
            };
            assert_eq!(Event::decode(&e.encode()), e);
            assert_eq!(kind.to_u8(), i as u8, "kind byte is preserved");
        }
    }

    #[test]
    fn unknown_values_are_preserved_not_rejected() {
        assert_eq!(Kind::from_u8(0x7f), Kind::Unknown(0x7f));
        assert_eq!(Kind::from_u8(0x05), Kind::Scrobbled);
        assert!(Kind::Scrobbled.is_play());
        assert!(Kind::from_u8(0x0e).is_play());
        assert!(!Kind::Like.is_play());
        assert_eq!(Context::from_u8(13), Context::Unknown(13));
    }

    #[test]
    fn fraction_is_clamped_and_safe() {
        assert_eq!(Event::play(1, 0, 10, 0, Kind::Finished).fraction(), 0.0);
        assert_eq!(Event::play(1, 0, 300, 200, Kind::Finished).fraction(), 1.0);
        assert!((Event::play(1, 0, 60, 240, Kind::Skipped).fraction() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn dayparts_cover_the_day() {
        assert_eq!(Daypart::from_local_hour(0), Daypart::Night);
        assert_eq!(Daypart::from_local_hour(5), Daypart::Night);
        assert_eq!(Daypart::from_local_hour(6), Daypart::Morning);
        assert_eq!(Daypart::from_local_hour(12), Daypart::Afternoon);
        assert_eq!(Daypart::from_local_hour(18), Daypart::Evening);
        assert_eq!(Daypart::from_local_hour(23), Daypart::Evening);
    }

    #[test]
    fn write_then_read_in_memory() {
        let mut w = Writer::create(Vec::new()).unwrap();
        let events: Vec<Event> = (0..1000)
            .map(|i| Event::play(i, 1_700_000_000 + i * 200, 180, 200, Kind::Finished))
            .collect();
        for e in &events {
            w.append(e).unwrap();
        }
        let bytes = w.into_inner();
        assert_eq!(bytes.len(), HEADER_SIZE + 1000 * RECORD_SIZE);
        assert_eq!(read_all(Cursor::new(bytes)).unwrap(), events);
    }

    #[test]
    fn reader_rejects_foreign_files() {
        assert!(Reader::new(Cursor::new(b"not an event log".to_vec())).is_err());
        let mut wrong_version = header_bytes();
        wrong_version[4] = 2;
        assert!(Reader::new(Cursor::new(wrong_version.to_vec())).is_err());
        assert!(Reader::new(Cursor::new(b"DCEV".to_vec())).is_err());
    }

    #[test]
    fn reader_ignores_a_torn_tail() {
        let mut w = Writer::create(Vec::new()).unwrap();
        w.append(&sample()).unwrap();
        let mut bytes = w.into_inner();
        bytes.extend_from_slice(&[1, 2, 3, 4, 5]);
        assert_eq!(read_all(Cursor::new(bytes)).unwrap(), vec![sample()]);
    }

    #[test]
    fn reader_skips_fields_added_by_a_later_version() {
        let mut h = header_bytes();
        h[5] = 20;
        let mut bytes = h.to_vec();
        for i in 0..3u32 {
            bytes.extend_from_slice(&Event::play(i, i, 1, 2, Kind::Skipped).encode());
            bytes.extend_from_slice(&[0xaa; 4]);
        }
        let got = read_all(Cursor::new(bytes)).unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[2].subject, 2);
    }

    #[test]
    fn file_log_appends_across_opens_and_repairs_a_torn_record() {
        let dir = std::env::temp_dir().join(format!("dacos-events-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.log");
        let _ = std::fs::remove_file(&path);

        {
            let mut log = EventLog::open(&path).unwrap();
            assert!(log.is_empty().unwrap());
            log.append(&Event::play(1, 100, 10, 20, Kind::Finished))
                .unwrap();
            log.append(&Event::play(2, 200, 10, 20, Kind::Skipped))
                .unwrap();
            log.sync().unwrap();
        }
        // Simulate a power cut in the middle of the third record.
        {
            let mut f = OpenOptions::new().append(true).open(&path).unwrap();
            f.write_all(&[0xff; 7]).unwrap();
        }
        {
            let mut log = EventLog::open(&path).unwrap();
            assert_eq!(log.len().unwrap(), 2, "torn record was cut off");
            log.append(&Event::feedback(2, 300, Kind::Like)).unwrap();
        }
        let events: Vec<Event> = Reader::open(&path).unwrap().map(Result::unwrap).collect();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].subject, 1);
        assert_eq!(events[2].kind, Kind::Like);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
