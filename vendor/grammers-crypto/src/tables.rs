//! AES-256 in IGE mode by tables, for decrypting only. Not part of the
//! original crate: see `DACOS.md`.

use std::sync::LazyLock;

/// A block, as its four columns.
type Block = [u32; 4];
/// The key for each round, in the order decrypting needs them.
type RoundKeys = [Block; 15];

pub static TABLES: LazyLock<Tables> = LazyLock::new(Tables::new);

pub struct Tables {
    /// What a byte does to its column in a round, for each of its places.
    rounds: [[u32; 256]; 4],
    sbox: [u8; 256],
    inverse: [u8; 256],
}

/// Doubles in the field that AES calculates in.
fn double(a: u8) -> u8 {
    (a << 1) ^ if a & 0x80 != 0 { 0x1b } else { 0 }
}

fn multiply(mut a: u8, mut b: u8) -> u8 {
    let mut product = 0;
    while b != 0 {
        if b & 1 != 0 {
            product ^= a;
        }
        a = double(a);
        b >>= 1;
    }
    product
}

#[inline(always)]
fn block_of(bytes: &[u8]) -> Block {
    let column = |i: usize| [bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]];
    [0, 4, 8, 12].map(|i| u32::from_le_bytes(column(i)))
}

#[inline(always)]
fn xor(a: Block, b: Block) -> Block {
    [a[0] ^ b[0], a[1] ^ b[1], a[2] ^ b[2], a[3] ^ b[3]]
}

/// One byte of a column.
#[inline(always)]
fn byte(column: u32, place: u32) -> usize {
    (column >> (8 * place) & 0xff) as usize
}

impl Tables {
    fn new() -> Tables {
        let (mut sbox, mut inverse) = ([0; 256], [0; 256]);
        // `p` goes through all numbers but 0, and `q` is always 1 / p.
        let (mut p, mut q) = (1u8, 1u8);
        loop {
            p ^= double(p);
            q ^= q << 1;
            q ^= q << 2;
            q ^= q << 4;
            if q & 0x80 != 0 {
                q ^= 0x09;
            }
            let turned = (1..5).fold(q, |all, by| all ^ q.rotate_left(by));
            sbox[usize::from(p)] = turned ^ 0x63;
            if p == 1 {
                break;
            }
        }
        sbox[0] = 0x63;
        for (i, &s) in sbox.iter().enumerate() {
            inverse[usize::from(s)] = i as u8;
        }
        let column =
            |i: usize| u32::from_le_bytes([14, 9, 13, 11].map(|by| multiply(inverse[i], by)));
        let first: [u32; 256] = std::array::from_fn(column);
        let rounds = [0, 8, 16, 24].map(|by| first.map(|c| c.rotate_left(by)));
        Tables {
            rounds,
            sbox,
            inverse,
        }
    }

    fn round_keys(&self, key: &[u8; 32]) -> RoundKeys {
        let substitute =
            |c: u32| u32::from_le_bytes(c.to_le_bytes().map(|b| self.sbox[usize::from(b)]));
        let mut columns = [0u32; 60];
        columns[..4].copy_from_slice(&block_of(&key[..16]));
        columns[4..8].copy_from_slice(&block_of(&key[16..]));
        let mut constant = 1;
        for i in 8..60 {
            let mut c = columns[i - 1];
            if i % 8 == 0 {
                c = substitute(c.rotate_right(8)) ^ u32::from(constant);
                constant = double(constant);
            } else if i % 8 == 4 {
                c = substitute(c);
            }
            columns[i] = columns[i - 8] ^ c;
        }
        // Backwards, and all but the first and the last mixed as the block
        // is in a round.
        let mixed = |c: u32| {
            (0..4).fold(0, |all, place| {
                all ^ self.rounds[place as usize][usize::from(self.sbox[byte(c, place)])]
            })
        };
        std::array::from_fn(|round| {
            let at = 4 * (14 - round);
            let key = [
                columns[at],
                columns[at + 1],
                columns[at + 2],
                columns[at + 3],
            ];
            if round == 0 || round == 14 {
                key
            } else {
                key.map(mixed)
            }
        })
    }

    #[inline(always)]
    fn decrypt(&self, keys: &RoundKeys, block: Block) -> Block {
        let [t0, t1, t2, t3] = &self.rounds;
        let mut b = xor(block, keys[0]);
        for key in &keys[1..14] {
            let column = |w: u32, x: u32, y: u32, z: u32| {
                t0[byte(w, 0)] ^ t1[byte(x, 1)] ^ t2[byte(y, 2)] ^ t3[byte(z, 3)]
            };
            b = [
                column(b[0], b[3], b[2], b[1]) ^ key[0],
                column(b[1], b[0], b[3], b[2]) ^ key[1],
                column(b[2], b[1], b[0], b[3]) ^ key[2],
                column(b[3], b[2], b[1], b[0]) ^ key[3],
            ];
        }
        let last = |w: u32, x: u32, y: u32, z: u32| {
            let t = &self.inverse;
            u32::from_le_bytes([t[byte(w, 0)], t[byte(x, 1)], t[byte(y, 2)], t[byte(z, 3)]])
        };
        let b = [
            last(b[0], b[3], b[2], b[1]),
            last(b[1], b[0], b[3], b[2]),
            last(b[2], b[1], b[0], b[3]),
            last(b[3], b[2], b[1], b[0]),
        ];
        xor(b, keys[14])
    }

    /// In place, and `buffer` is whole blocks.
    pub fn ige_decrypt(&self, buffer: &mut [u8], key: &[u8; 32], iv: &[u8; 32]) {
        let keys = self.round_keys(key);
        let (mut before, mut plain) = (block_of(&iv[..16]), block_of(&iv[16..]));
        for bytes in buffer.chunks_exact_mut(16) {
            let block = block_of(bytes);
            plain = xor(self.decrypt(&keys, xor(block, plain)), before);
            before = block;
            for (to, column) in bytes.chunks_exact_mut(4).zip(plain) {
                to.copy_from_slice(&column.to_le_bytes());
            }
        }
    }
}
