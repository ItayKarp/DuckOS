//! The network: an EfficientNet, whose weights are read from a file.
//!
//! The file holds the weights in 8 bits with a scale for each output channel,
//! which loses nothing that can be measured; the arithmetic is in `f32`.
//! Everything in 8 bits would be a seventh faster and was tried: the songs it
//! called alike were not (docs/recommendation-engine.md §2.3).
//!
//! Pictures are `[height][width][channels]`.

use std::path::Path;

unsafe extern "C" {
    fn listen_pointwise(
        x: *const f32,
        n: i32,
        inputs: i32,
        w: *const f32,
        bias: *const f32,
        o: *mut f32,
        stride: i32,
    );
    fn listen_depthwise3(
        x: *const f32,
        row: i32,
        c: i32,
        w: *const f32,
        bias: *const f32,
        step: i32,
        n: i32,
        o: *mut f32,
    );
    fn listen_depthwise5(
        x: *const f32,
        row: i32,
        c: i32,
        w: *const f32,
        bias: *const f32,
        step: i32,
        n: i32,
        o: *mut f32,
    );
    fn listen_swish(x: *mut f32, n: i32, table: *const f32);
    fn listen_dot(a: *const f32, b: *const f32, n: i32) -> f32;
}

/// The first bytes of a file of weights (os/model/make.py writes it).
pub const MAGIC: &[u8; 8] = b"DACNET1\0";
/// Bytes worked on at a time, so that they stay in the fast memory.
const TILE: usize = 8 * 1024;

/// Rounded up to four: the channels are worked on in fours.
fn fours(n: usize) -> usize {
    n.next_multiple_of(4)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    expand: usize,
    kernel: usize,
    channels: usize,
    step: usize,
    /// Channels of the look at the whole picture.
    squeeze: usize,
}

/// Where a layer is in the file.
#[derive(Debug, Clone, Copy)]
struct Layer {
    /// The scales, then the biases, then the weights.
    at: usize,
    outputs: usize,
    weights: usize,
}

#[derive(Debug)]
struct Parts {
    expand: Option<Layer>,
    each: Layer,
    squeeze: Layer,
    excite: Layer,
    project: Layer,
}

#[derive(Debug)]
pub struct Net {
    file: Vec<u8>,
    /// Tells these weights from any others.
    pub id: u32,
    /// Numbers that come out.
    pub outputs: usize,
    stem: Layer,
    stem_channels: usize,
    blocks: Vec<(Block, Parts)>,
    head: Layer,
    head_channels: usize,
    turn: Layer,
    swish: Vec<f32>,
    /// The weights of the layer at work.
    unpacked: Vec<f32>,
}

/// A place in the file while it is read.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn number(&mut self, most: usize) -> Result<usize, String> {
        let bytes = self
            .bytes
            .get(self.at..self.at + 4)
            .ok_or("it is cut off")?;
        self.at += 4;
        let n = u32::from_le_bytes(bytes.try_into().unwrap()) as usize;
        if n > most {
            return Err(format!("a size of {n} in it"));
        }
        Ok(n)
    }

    fn layer(&mut self, outputs: usize, weights: usize) -> Result<Layer, String> {
        let layer = Layer {
            at: self.at,
            outputs,
            weights,
        };
        self.at += outputs * 8 + fours(weights);
        if self.at > self.bytes.len() {
            return Err("it is cut off".into());
        }
        Ok(layer)
    }
}

impl Net {
    /// Reads a file of weights into memory, 4 MB. Left on the card and read
    /// as they are needed they would cost nothing, but the player's card is
    /// now and then read wrong (docs/hardware.md): here that is found by the
    /// checksum, once and for all.
    pub fn open(path: &Path) -> Result<Net, String> {
        let said = |why: String| format!("{}: {why}", path.display());
        Net::read(std::fs::read(path).map_err(|e| said(e.to_string()))?).map_err(said)
    }

    fn read(file: Vec<u8>) -> Result<Net, String> {
        let bytes = &file[..];
        if bytes.len() < 16 || &bytes[..8] != MAGIC {
            return Err("no weights for this DACOS".into());
        }
        let (body, sum) = bytes.split_at(bytes.len() - 4);
        let id = crc32(body);
        if id != u32::from_le_bytes(sum.try_into().unwrap()) {
            return Err("damaged, or read wrong".into());
        }
        let mut r = Reader { bytes: body, at: 8 };
        let stem_channels = r.number(1024)?;
        let head_channels = r.number(4096)?;
        let outputs = r.number(4096)?;
        let mut shapes = Vec::new();
        for _ in 0..r.number(64)? {
            let block = Block {
                expand: r.number(16)?,
                kernel: r.number(5)?,
                channels: r.number(1024)?,
                step: r.number(2)?,
                squeeze: r.number(1024)?,
            };
            if !matches!(block.kernel, 3 | 5) || block.expand == 0 || block.step == 0 {
                return Err(format!("a layer this cannot do: {block:?}"));
            }
            shapes.push(block);
        }
        let of_four = |c: usize| c > 0 && c.is_multiple_of(4);
        if !of_four(stem_channels)
            || !of_four(head_channels)
            || !shapes.iter().all(|b| of_four(b.channels))
        {
            return Err("a number of channels this cannot do".into());
        }
        let stem = r.layer(stem_channels, 9 * stem_channels)?;
        let mut c = stem_channels;
        let mut blocks = Vec::new();
        for block in shapes {
            let wide = c * block.expand;
            let expand = if block.expand > 1 {
                Some(r.layer(wide, c * wide)?)
            } else {
                None
            };
            let parts = Parts {
                expand,
                each: r.layer(wide, block.kernel * block.kernel * wide)?,
                squeeze: r.layer(block.squeeze, wide * block.squeeze)?,
                excite: r.layer(wide, block.squeeze * wide)?,
                project: r.layer(block.channels, wide * block.channels)?,
            };
            c = block.channels;
            blocks.push((block, parts));
        }
        let head = r.layer(head_channels, c * head_channels)?;
        let turn = r.layer(outputs, head_channels * outputs)?;
        if r.at != body.len() {
            return Err("more in it than there should be".into());
        }
        let swish = |x: f32| x / (1.0 + (-x).exp());
        Ok(Net {
            id,
            outputs,
            stem,
            stem_channels,
            blocks,
            head,
            head_channels,
            turn,
            swish: (0..=1024).map(|i| swish(i as f32 / 64.0 - 8.0)).collect(),
            unpacked: Vec::new(),
            file,
        })
    }

    /// The scales and the biases of a layer, and its weights.
    fn layer(&self, layer: Layer) -> (Vec<f32>, Vec<f32>, &[i8]) {
        let bytes = &self.file[layer.at..];
        let floats = |at: usize| -> Vec<f32> {
            let bytes = &bytes[at * 4..(at + layer.outputs) * 4];
            let fours = bytes.as_chunks::<4>().0;
            fours.iter().map(|&four| f32::from_le_bytes(four)).collect()
        };
        let weights = &bytes[layer.outputs * 8..layer.outputs * 8 + layer.weights];
        // SAFETY: the same bytes, seen as signed ones.
        let weights = unsafe { std::slice::from_raw_parts(weights.as_ptr().cast(), weights.len()) };
        (floats(0), floats(layer.outputs), weights)
    }

    /// A convolution of one place at a time.
    fn pointwise(&mut self, layer: Layer, x: &[f32], inputs: usize) -> Vec<f32> {
        let mut unpacked = std::mem::take(&mut self.unpacked);
        let (scales, bias, weights) = self.layer(layer);
        unpacked.clear();
        for (group, scale) in weights
            .chunks_exact(inputs * 4)
            .zip(scales.as_chunks::<4>().0)
        {
            for four in group.as_chunks::<4>().0 {
                unpacked.extend((0..4).map(|j| f32::from(four[j]) * scale[j]));
            }
        }
        let outputs = layer.outputs;
        let n = x.len() / inputs;
        let mut out = vec![0.0; n * outputs];
        let tile = (TILE / 4 / inputs).max(2) & !1;
        for from in (0..n).step_by(tile) {
            let count = tile.min(n - from);
            for j in (0..outputs).step_by(4) {
                // SAFETY: `count` places from `from` on are in both pictures,
                // the four channels from `j` on in `out`, whose number is a
                // multiple of four, and in the weights and biases.
                unsafe {
                    listen_pointwise(
                        x.as_ptr().add(from * inputs),
                        count as i32,
                        inputs as i32,
                        unpacked.as_ptr().add(j * inputs),
                        bias.as_ptr().add(j),
                        out.as_mut_ptr().add(from * outputs + j),
                        outputs as i32,
                    );
                }
            }
        }
        self.unpacked = unpacked;
        out
    }

    /// A convolution of each channel by itself.
    fn depthwise(
        &mut self,
        layer: Layer,
        block: Block,
        x: &[f32],
        (height, width): (usize, usize),
    ) -> Vec<f32> {
        let (c, k, step) = (layer.outputs, block.kernel, block.step);
        let mut unpacked = std::mem::take(&mut self.unpacked);
        let (scales, bias, weights) = self.layer(layer);
        unpacked.clear();
        for each in weights.chunks_exact(c) {
            unpacked.extend(each.iter().zip(&scales).map(|(&w, s)| f32::from(w) * s));
        }
        let edge = k / 2;
        let (rows, columns) = (height.div_ceil(step), width.div_ceil(step));
        let row = (width + 2 * edge) * c;
        let mut out = vec![0.0; rows * columns * c];
        // Only the rows at work get their edges.
        let mut edged = vec![0.0; k * row];
        for (y, out) in out.chunks_exact_mut(columns * c).enumerate() {
            for (dy, edged) in edged.chunks_exact_mut(row).enumerate() {
                match (y * step + dy).checked_sub(edge).filter(|&y| y < height) {
                    Some(from) => edged[edge * c..(edge + width) * c]
                        .copy_from_slice(&x[from * width * c..(from + 1) * width * c]),
                    None => edged.fill(0.0),
                }
            }
            let work = if k == 3 {
                listen_depthwise3
            } else {
                listen_depthwise5
            };
            // SAFETY: `columns` places, `step` apart and `k` wide, are in the
            // `k` edged rows, and `columns` places of `c` in `out`.
            unsafe {
                work(
                    edged.as_ptr(),
                    row as i32,
                    c as i32,
                    unpacked.as_ptr(),
                    bias.as_ptr(),
                    step as i32,
                    columns as i32,
                    out.as_mut_ptr(),
                );
            }
        }
        self.unpacked = unpacked;
        out
    }

    /// Every output from every input, for a single place.
    fn dense(&self, layer: Layer, x: &[f32]) -> Vec<f32> {
        let (scales, bias, weights) = self.layer(layer);
        let mut row = vec![0.0; x.len()];
        let rows = weights.chunks_exact(x.len()).zip(scales.iter().zip(&bias));
        rows.map(|(weights, (scale, bias))| {
            for (to, &w) in row.iter_mut().zip(weights) {
                *to = f32::from(w);
            }
            bias + scale * dot(x, &row)
        })
        .collect()
    }

    fn swish(&self, x: &mut [f32]) {
        // SAFETY: the table has 1025 numbers, as the loop expects.
        unsafe { listen_swish(x.as_mut_ptr(), x.len() as i32, self.swish.as_ptr()) }
    }

    /// What `picture` sounds like: the last layer, averaged over the picture.
    /// `stop` is asked between the layers, which take up to a tenth of a
    /// second each on the player; nothing comes out if it says so.
    pub fn run(
        &mut self,
        picture: &[f32],
        (height, width): (usize, usize),
        stop: &dyn Fn() -> bool,
    ) -> Option<Vec<f32>> {
        assert_eq!(picture.len(), height * width);
        // The first layer looks at 3 x 3 places, two apart. Laid side by
        // side they are the inputs of a single place.
        let (mut h, mut w) = (height.div_ceil(2), width.div_ceil(2));
        let mut nine = vec![0.0; h * w * 9];
        for (at, nine) in nine.as_chunks_mut::<9>().0.iter_mut().enumerate() {
            let (y, x) = (at / w * 2, at % w * 2);
            for (d, to) in nine.iter_mut().enumerate() {
                let (y, x) = (y + d / 3, x + d % 3);
                if (1..=height).contains(&y) && (1..=width).contains(&x) {
                    *to = picture[(y - 1) * width + x - 1];
                }
            }
        }
        let mut x = self.pointwise(self.stem, &nine, 9);
        drop(nine);
        self.swish(&mut x);
        let mut c = self.stem_channels;
        // Taken out, so that `self` is free for the work.
        let blocks = std::mem::take(&mut self.blocks);
        let mut stopped = false;
        for (block, parts) in &blocks {
            if stop() {
                stopped = true;
                break;
            }
            let kept = (block.step == 1 && c == block.channels).then(|| x.clone());
            if let Some(layer) = parts.expand {
                x = self.pointwise(layer, &x, c);
                self.swish(&mut x);
            }
            x = self.depthwise(parts.each, *block, &x, (h, w));
            (h, w) = (h.div_ceil(block.step), w.div_ceil(block.step));
            self.swish(&mut x);
            let wide = parts.each.outputs;
            let mut a = self.dense(parts.squeeze, &mean(&x, wide));
            self.swish(&mut a);
            let mut gate = self.dense(parts.excite, &a);
            gate.iter_mut().for_each(|g| *g = 1.0 / (1.0 + (-*g).exp()));
            for place in x.chunks_exact_mut(wide) {
                place.iter_mut().zip(&gate).for_each(|(v, g)| *v *= g);
            }
            x = self.pointwise(parts.project, &x, wide);
            if let Some(kept) = kept {
                x.iter_mut().zip(&kept).for_each(|(a, b)| *a += b);
            }
            c = block.channels;
        }
        self.blocks = blocks;
        if stopped || stop() {
            return None;
        }
        let mut x = self.pointwise(self.head, &x, c);
        self.swish(&mut x);
        Some(mean(&x, self.head_channels))
    }

    /// Turns the average of what [`run`](Net::run) gave for the pieces of a
    /// song into the few numbers that are kept: its direction, seen along the
    /// lines in which the network tells styles apart. `None` for nothing.
    pub fn fingerprint(&self, heard: &[f32]) -> Option<Vec<i16>> {
        let length = dot(heard, heard).sqrt();
        if !length.is_normal() {
            return None;
        }
        let unit: Vec<f32> = heard.iter().map(|v| v / length).collect();
        let turned = self.dense(self.turn, &unit);
        let whole = |v: &f32| (v * f32::from(i16::MAX)).round() as i16;
        Some(turned.iter().map(whole).collect())
    }
}

pub(crate) fn dot(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    // SAFETY: both have `n` numbers.
    unsafe { listen_dot(a.as_ptr(), b.as_ptr(), n as i32) }
}

fn mean(x: &[f32], channels: usize) -> Vec<f32> {
    let mut sum = vec![0.0; channels];
    for place in x.chunks_exact(channels) {
        sum.iter_mut().zip(place).for_each(|(s, v)| *s += v);
    }
    let places = (x.len() / channels) as f32;
    sum.iter_mut().for_each(|s| *s /= places);
    sum
}

/// The usual CRC-32 (of zip, PNG and Python's `zlib`).
fn crc32(bytes: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|i| {
        (0..8).fold(i as u32, |c, _| {
            if c & 1 == 1 {
                0xedb8_8320 ^ (c >> 1)
            } else {
                c >> 1
            }
        })
    });
    !bytes.iter().fold(!0, |c, &b| {
        table[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8)
    })
}

/// Numbers that look like chance and are always the same.
fn chance(n: usize, mut seed: u32) -> Vec<i8> {
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 7) as i8
    };
    (0..n).map(|_| next()).collect()
}

/// The file of a small network with made-up weights and one block of each
/// kind, for tests.
#[doc(hidden)]
pub fn made_up(seed: u32) -> Vec<u8> {
    let blocks = [[1, 3, 4, 1, 2], [6, 5, 8, 2, 1], [6, 3, 8, 1, 2]];
    let mut file = MAGIC.to_vec();
    let mut number = |n: usize| file.extend((n as u32).to_le_bytes());
    for n in [8, 16, 6, blocks.len()] {
        number(n);
    }
    blocks.iter().flatten().for_each(|&n| number(n));
    let mut seed = seed * 1000;
    let mut layer = |outputs: usize, weights: usize| {
        seed += 1;
        for j in 0..outputs {
            file.extend((0.01 + j as f32 * 0.0003).to_le_bytes());
        }
        for j in 0..outputs {
            file.extend((j as f32 * 0.02 - 0.05).to_le_bytes());
        }
        file.extend(chance(weights, seed).iter().map(|&w| w as u8));
        file.resize(file.len().next_multiple_of(4), 0);
    };
    layer(8, 72);
    let mut c = 8;
    for [expand, kernel, channels, _, squeeze] in blocks {
        let wide = c * expand;
        if expand > 1 {
            layer(wide, c * wide);
        }
        layer(wide, kernel * kernel * wide);
        layer(squeeze, wide * squeeze);
        layer(wide, squeeze * wide);
        layer(channels, wide * channels);
        c = channels;
    }
    layer(16, c * 16);
    layer(6, 16 * 6);
    let sum = crc32(&file);
    file.extend(sum.to_le_bytes());
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(name: &str, bytes: &[u8]) -> Result<Net, String> {
        let path = std::env::temp_dir().join(format!("dacos-net-{name}-{}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let net = Net::open(&path);
        let _ = std::fs::remove_file(path);
        net
    }

    #[test]
    fn the_sum_is_the_usual_one() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    }

    #[test]
    fn the_fast_loops_give_what_slow_ones_do() {
        let mut net = net("loops", &made_up(1)).unwrap();
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3 * (1.0 + b.abs()), "{a} {b}");
        // 5 x 7 places of 8 channels, into 48.
        let x: Vec<f32> = chance(5 * 7 * 8, 3)
            .iter()
            .map(|&v| f32::from(v) / 64.0)
            .collect();
        let (block, parts) = &net.blocks[1];
        let (block, expand, each) = (*block, parts.expand.unwrap(), parts.each);
        let x4: Vec<f32> = x[..5 * 7 * 4].to_vec();
        let got = net.pointwise(expand, &x4, 4);
        let (scale, bias, w) = net.layer(expand);
        for (at, &got) in got.iter().enumerate() {
            let (p, j) = (at / 24, at % 24);
            let sum: f32 = (0..4)
                .map(|k| x4[p * 4 + k] * f32::from(w[j / 4 * 16 + k * 4 + j % 4]))
                .sum();
            near(got, bias[j] + scale[j] * sum);
        }
        // Each of 24 channels by itself, 5 x 5, two apart.
        let x: Vec<f32> = chance(5 * 7 * 24, 5)
            .iter()
            .map(|&v| f32::from(v) / 64.0)
            .collect();
        let got = net.depthwise(each, block, &x, (5, 7));
        let (scale, bias, w) = net.layer(each);
        assert_eq!(got.len(), 3 * 4 * 24);
        for (at, &got) in got.iter().enumerate() {
            let (y, p, i) = (at / 96, at / 24 % 4, at % 24);
            let mut sum = 0.0;
            for (dy, dx) in (0..5).flat_map(|dy| (0..5).map(move |dx| (dy, dx))) {
                let (y, p) = (y * 2 + dy, p * 2 + dx);
                if (2..7).contains(&y) && (2..9).contains(&p) {
                    let v = x[((y - 2) * 7 + p - 2) * 24 + i];
                    sum += v * f32::from(w[(dy * 5 + dx) * 24 + i]);
                }
            }
            near(got, bias[i] + scale[i] * sum);
        }
    }

    #[test]
    fn it_says_the_same_each_time_and_stops_when_told() {
        let mut net = net("run", &made_up(1)).unwrap();
        let picture: Vec<f32> = chance(20 * 12, 9)
            .iter()
            .map(|&v| f32::from(v) / 90.0)
            .collect();
        let first = net.run(&picture, (20, 12), &|| false).unwrap();
        assert_eq!(first.len(), 16);
        assert!(first.iter().all(|v| v.is_finite()) && first.iter().any(|&v| v != first[0]));
        let asked = std::cell::Cell::new(0);
        let stop = || {
            asked.set(asked.get() + 1);
            asked.get() == 2
        };
        assert_eq!(net.run(&picture, (20, 12), &stop), None);
        assert_eq!(asked.get(), 2, "it did not go on");
        assert_eq!(net.run(&picture, (20, 12), &|| false).unwrap(), first);
        assert_eq!(net.fingerprint(&first).unwrap().len(), 6);
        assert_eq!(net.fingerprint(&[0.0; 16]), None);
    }

    #[test]
    fn a_damaged_file_is_an_error_and_not_a_crash() {
        let good = made_up(1);
        for at in [0, 9, 40, 300, good.len() - 1] {
            let mut bad = good.clone();
            bad[at] ^= 0x10;
            assert!(net("bad", &bad).is_err(), "a wrong byte at {at}");
        }
        for length in [0, 7, 15, 40, good.len() / 2, good.len() - 4] {
            assert!(net("short", &good[..length]).is_err(), "{length} bytes");
        }
    }
}
