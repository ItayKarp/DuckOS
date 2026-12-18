//! An output that writes a WAV file: what was decoded, to compare elsewhere.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use crate::engine::{Output, Samples};

/// Writes 16-bit or packed 24-bit PCM. One track a file.
pub struct WavOutput {
    file: BufWriter<File>,
    rate: u32,
    channels: u16,
    bytes_a_sample: u16,
    data_bytes: u64,
    started: bool,
}

impl WavOutput {
    pub fn create(path: &Path) -> Result<WavOutput, String> {
        let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(WavOutput {
            file: BufWriter::new(file),
            rate: 0,
            channels: 0,
            bytes_a_sample: 2,
            data_bytes: 0,
            started: false,
        })
    }

    fn header(&self) -> Vec<u8> {
        let block = self.channels * self.bytes_a_sample;
        let data = self.data_bytes.min(u64::from(u32::MAX - 36)) as u32;
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend((36 + data).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        h.extend(1u16.to_le_bytes());
        h.extend(self.channels.to_le_bytes());
        h.extend(self.rate.to_le_bytes());
        h.extend((self.rate * u32::from(block)).to_le_bytes());
        h.extend(block.to_le_bytes());
        h.extend((self.bytes_a_sample * 8).to_le_bytes());
        h.extend(b"data");
        h.extend(data.to_le_bytes());
        h
    }
}

fn io(e: std::io::Error) -> String {
    format!("writing the WAV file: {e}")
}

impl Output for WavOutput {
    fn start(&mut self, rate: u32, channels: u16, wide: bool) -> Result<(), String> {
        if self.started {
            return Err("a WAV file holds one track".into());
        }
        self.started = true;
        self.rate = rate;
        self.channels = channels;
        self.bytes_a_sample = if wide { 3 } else { 2 };
        self.file.write_all(&self.header()).map_err(io)
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        match samples {
            Samples::S16(samples) => {
                for s in samples {
                    self.file.write_all(&s.to_le_bytes()).map_err(io)?;
                }
                self.data_bytes += samples.len() as u64 * 2;
            }
            Samples::S24(samples) => {
                for s in samples {
                    self.file.write_all(&s.to_le_bytes()[..3]).map_err(io)?;
                }
                self.data_bytes += samples.len() as u64 * 3;
            }
        }
        Ok(())
    }

    fn set_attenuation(&mut self, _attenuation: u8) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        let header = self.header();
        self.file.seek(SeekFrom::Start(0)).map_err(io)?;
        self.file.write_all(&header).map_err(io)?;
        self.file.flush().map_err(io)
    }
}

/// An output that plays nothing and keeps a checksum of every sample, to
/// compare a decode on one machine with the same decode on another.
#[derive(Debug, Default)]
pub struct ChecksumOutput {
    hash: u64,
    pub samples: u64,
}

impl ChecksumOutput {
    pub fn new() -> ChecksumOutput {
        ChecksumOutput {
            hash: 0xcbf2_9ce4_8422_2325,
            samples: 0,
        }
    }

    /// FNV-1a over the samples' bytes, little-endian, in order.
    pub fn checksum(&self) -> u64 {
        self.hash
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.hash = (self.hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

impl Output for ChecksumOutput {
    fn start(&mut self, _rate: u32, _channels: u16, _wide: bool) -> Result<(), String> {
        Ok(())
    }

    fn write(&mut self, samples: Samples<'_>) -> Result<(), String> {
        match samples {
            Samples::S16(samples) => {
                for s in samples {
                    self.feed(&s.to_le_bytes());
                }
            }
            Samples::S24(samples) => {
                for s in samples {
                    self.feed(&s.to_le_bytes()[..3]);
                }
            }
        }
        self.samples += samples.len() as u64;
        Ok(())
    }

    fn set_attenuation(&mut self, _attenuation: u8) -> Result<(), String> {
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn resume(&mut self) -> Result<(), String> {
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}
