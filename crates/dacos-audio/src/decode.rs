//! A file as a stream of integer samples.

use std::path::Path;

use symphonia::core::audio::{AudioBufferRef, SampleBuffer};
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

use crate::engine::Samples;
use crate::file::MusicFile;

/// What a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
    /// Bits a sample in the file: 16, 24, ... Lossy formats count as 16.
    pub bits: u16,
    /// Samples for each channel in the whole file, if the file says.
    pub frames: Option<u64>,
}

impl Format {
    /// More than 16 bits: played as 24 bits in 32-bit words.
    pub fn wide(&self) -> bool {
        self.bits > 16
    }

    pub fn seconds(&self) -> Option<f64> {
        self.frames.map(|f| f as f64 / f64::from(self.rate.max(1)))
    }
}

pub struct Decoder {
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track: u32,
    format: Format,
    narrow: Option<SampleBuffer<i16>>,
    wide: Option<SampleBuffer<i32>>,
    /// 24-bit samples, sign-extended in 32-bit words: what the card takes.
    wide_out: Vec<i32>,
    /// The first block was decoded while opening, to learn the format.
    primed: bool,
    done: bool,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Decoder, String> {
        let file = MusicFile::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(extension);
        }
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                stream,
                // An MP3 begins and ends with silence its encoder adds,
                // which the file says the length of: left out, two tracks
                // of an album follow each other as they were recorded.
                &FormatOptions {
                    enable_gapless: true,
                    ..FormatOptions::default()
                },
                &MetadataOptions::default(),
            )
            .map_err(|e| format!("{}: not a file this can play ({e})", path.display()))?;
        let reader = probed.format;
        let track = reader
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| format!("{}: no audio in it", path.display()))?;
        let params = track.codec_params.clone();
        let decoder = symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| format!("{}: no decoder for it ({e})", path.display()))?;
        let mut this = Decoder {
            track: track.id,
            reader,
            decoder,
            format: Format {
                rate: params.sample_rate.unwrap_or(0),
                channels: params.channels.map_or(0, |c| c.count() as u16),
                bits: params.bits_per_sample.unwrap_or(16) as u16,
                frames: params.n_frames,
            },
            narrow: None,
            wide: None,
            wide_out: Vec::new(),
            primed: false,
            done: false,
        };
        // Some formats only say their rate and channels in the first frame.
        this.decode_one()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        this.primed = true;
        if this.format.rate == 0 || this.format.channels == 0 {
            return Err(format!("{}: no sound could be decoded", path.display()));
        }
        Ok(this)
    }

    pub fn format(&self) -> Format {
        self.format
    }

    /// Goes to `position_ms`, as near as the file lets it without reading
    /// all of it, and says where that is. After an error the file may be
    /// anywhere: open it again.
    pub fn seek(&mut self, position_ms: u32) -> Result<u32, String> {
        let time = Time::new(
            u64::from(position_ms / 1000),
            f64::from(position_ms % 1000) / 1000.0,
        );
        let to = SeekTo::Time {
            time,
            track_id: Some(self.track),
        };
        // Exact, an MP3 would be read from its start up to there.
        let there = self
            .reader
            .seek(SeekMode::Coarse, to)
            .map_err(|e| format!("seeking: {e}"))?;
        self.decoder.reset();
        self.primed = false;
        self.done = false;
        let params = self.reader.tracks().iter().find(|t| t.id == self.track);
        let unit = params.and_then(|t| t.codec_params.time_base);
        Ok(unit.map_or_else(
            || (there.actual_ts * 1000 / u64::from(self.format.rate.max(1))) as u32,
            |unit| {
                let time = unit.calc_time(there.actual_ts);
                (time.seconds * 1000) as u32 + (time.frac * 1000.0) as u32
            },
        ))
    }

    /// Decodes the next packet into the buffers. Returns false at the end.
    fn decode_one(&mut self) -> Result<bool, String> {
        loop {
            let packet = match self.reader.next_packet() {
                Ok(packet) => packet,
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    self.done = true;
                    return Ok(false);
                }
                Err(Error::ResetRequired) => {
                    self.done = true;
                    return Ok(false);
                }
                Err(e) => return Err(format!("reading: {e}")),
            };
            if packet.track_id() != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                // A damaged packet is skipped, as a CD player skips a scratch.
                Err(Error::DecodeError(_)) => continue,
                Err(e) => return Err(format!("decoding: {e}")),
            };
            if decoded.frames() == 0 {
                continue;
            }
            let spec = *decoded.spec();
            self.format.rate = spec.rate;
            self.format.channels = spec.channels.count() as u16;
            if !matches!(
                decoded,
                AudioBufferRef::S16(_)
                    | AudioBufferRef::S24(_)
                    | AudioBufferRef::S32(_)
                    | AudioBufferRef::U8(_)
                    | AudioBufferRef::S8(_)
                    | AudioBufferRef::U16(_)
                    | AudioBufferRef::U24(_)
                    | AudioBufferRef::U32(_)
            ) {
                // Floating point out of the decoder: a lossy format.
                self.format.bits = 16;
            }
            let capacity = decoded.capacity() as u64;
            if self.format.wide() {
                let buffer = match &mut self.wide {
                    Some(b) if b.capacity() >= decoded.capacity() * spec.channels.count() => b,
                    slot => slot.insert(SampleBuffer::new(capacity, spec)),
                };
                buffer.copy_interleaved_ref(decoded);
                // Full-scale 32-bit down to 24 bits in the low end of the word.
                self.wide_out.clear();
                self.wide_out
                    .extend(buffer.samples().iter().map(|s| s >> 8));
            } else {
                let buffer = match &mut self.narrow {
                    Some(b) if b.capacity() >= decoded.capacity() * spec.channels.count() => b,
                    slot => slot.insert(SampleBuffer::new(capacity, spec)),
                };
                buffer.copy_interleaved_ref(decoded);
            }
            return Ok(true);
        }
    }

    /// The next block of samples, all channels interleaved. `None` at the end.
    pub fn next_block(&mut self) -> Result<Option<Samples<'_>>, String> {
        if self.done {
            return Ok(None);
        }
        if self.primed {
            self.primed = false;
        } else if !self.decode_one()? {
            return Ok(None);
        }
        Ok(Some(if self.format.wide() {
            Samples::S24(&self.wide_out)
        } else {
            Samples::S16(self.narrow.as_ref().map_or(&[], |b| b.samples()))
        }))
    }
}
