//! The QR code of a link. It is made here, so that its picture can be drawn, saved and printed
//! without asking anybody.

use std::fmt::Write;

/// The white edge that a phone needs to find the code, in modules.
const EDGE: usize = 3;

/// How many modules the two codes are wide, how many bytes they hold for the address and how
/// these are split, and how many bytes put mistakes right in each part. A reader can lose about
/// 15 percent of the picture.
const SIZES: [Size; 2] = [
    Size {
        side: 29,
        parts: 1,
        part: 44,
        mends: 26,
    },
    Size {
        side: 33,
        parts: 2,
        part: 32,
        mends: 18,
    },
];

struct Size {
    side: usize,
    parts: usize,
    /// The bytes of one part.
    part: usize,
    /// The bytes behind it that put mistakes right.
    mends: usize,
}

/// The pattern that says how the code is written: 15 percent, and every other module turned
/// over like a chess board.
const WRITTEN_AS: u16 = 0b101_0100_0001_0010;

/// A code: a square of black and white modules, without its white edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrCode {
    side: usize,
    black: Vec<bool>,
}

impl QrCode {
    /// The code of an address of up to 62 bytes, which every link of WhatsApp fits in.
    pub fn of(address: &str) -> Option<QrCode> {
        // The kind and the length take up one and a half bytes.
        let size = SIZES
            .iter()
            .find(|size| address.len() + 2 <= size.parts * size.part)?;
        let mut code = Drawing::new(size.side);
        code.marks();
        code.fill(&spread(size, &packed(address, size.parts * size.part)));
        Some(QrCode {
            side: size.side,
            black: code
                .cells
                .into_iter()
                .map(|cell| cell == Some(true))
                .collect(),
        })
    }

    /// How many modules it is wide and high.
    pub fn side(&self) -> usize {
        self.side
    }

    /// Whether the module in this row and column is black.
    pub fn is_black(&self, row: usize, column: usize) -> bool {
        column < self.side && self.black.get(row * self.side + column) == Some(&true)
    }

    /// The code with its white edge as an SVG file, which stays sharp at any size.
    pub fn svg(&self) -> String {
        let whole = self.side + 2 * EDGE;
        let mut path = String::new();
        for row in 0..self.side {
            for column in (0..self.side).filter(|column| self.is_black(row, *column)) {
                let (x, y) = (column + EDGE, row + EDGE);
                // Writing into a text can't fail.
                let _ = write!(path, "M{x} {y}h1v1h-1z");
            }
        }
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {whole} {whole}\" \
             shape-rendering=\"crispEdges\"><path fill=\"#fff\" d=\"M0 0h{whole}v{whole}H0z\"/>\
             <path d=\"{path}\"/></svg>\n"
        )
    }

    /// The code with its white edge as a picture of at least this many pixels: how many it is
    /// wide and high, and a byte for each, 0 for black and 255 for white.
    pub fn picture(&self, at_least: u32) -> (u32, Vec<u8>) {
        let whole = self.side + 2 * EDGE;
        let scale = (at_least as usize).div_ceil(whole).max(1);
        let side = whole * scale;
        let module = |pixel: usize| (pixel / scale).checked_sub(EDGE);
        let pixels = (0..side * side).map(|at| {
            let black = match (module(at / side), module(at % side)) {
                (Some(row), Some(column)) => self.is_black(row, column),
                _ => false,
            };
            if black { 0 } else { 255 }
        });
        (side as u32, pixels.collect())
    }
}

/// The address as the code holds it: what kind of text it is, how long, and the bytes, filled
/// up to `room`.
fn packed(address: &str, room: usize) -> Vec<u8> {
    let bytes = address.as_bytes();
    let length = bytes.len() as u8;
    let mut packed = vec![0b0100_0000 | length >> 4];
    let mut half = length << 4;
    for byte in bytes {
        packed.push(half | byte >> 4);
        half = byte << 4;
    }
    packed.push(half);
    let fill = [0b1110_1100, 0b0001_0001].into_iter().cycle();
    let missing = room - packed.len();
    packed.extend(fill.take(missing));
    packed
}

/// Takes the parts in turn, a byte of each, with the bytes that put mistakes right at the end.
fn spread(size: &Size, packed: &[u8]) -> Vec<u8> {
    let parts: Vec<&[u8]> = packed.chunks(size.part).collect();
    let mends: Vec<Vec<u8>> = parts.iter().map(|part| mending(part, size.mends)).collect();
    let data = (0..size.part).flat_map(|at| parts.iter().map(move |part| part[at]));
    let mends = (0..size.mends).flat_map(|at| mends.iter().map(move |mend| mend[at]));
    data.chain(mends).collect()
}

/// Multiplies in the field of 256 numbers that QR codes count in.
fn times(a: u8, b: u8) -> u8 {
    let (mut a, mut b, mut product) = (a, b, 0);
    while b > 0 {
        if b & 1 == 1 {
            product ^= a;
        }
        let over = a & 0x80 != 0;
        a <<= 1;
        if over {
            a ^= 0x1d;
        }
        b >>= 1;
    }
    product
}

/// The bytes that put mistakes in this part right (Reed-Solomon).
fn mending(part: &[u8], count: usize) -> Vec<u8> {
    // The polynomial whose zeros are the first powers of 2, without its leading 1.
    let mut divisor = vec![0; count];
    divisor[count - 1] = 1;
    let mut root = 1;
    for _ in 0..count {
        for at in 0..count {
            let next = divisor.get(at + 1).copied().unwrap_or(0);
            divisor[at] = times(divisor[at], root) ^ next;
        }
        root = times(root, 2);
    }
    let mut rest = vec![0; count];
    for byte in part {
        let lead = byte ^ rest.remove(0);
        rest.push(0);
        for (rest, factor) in rest.iter_mut().zip(&divisor) {
            *rest ^= times(*factor, lead);
        }
    }
    rest
}

/// A code while it is drawn. A cell is empty until something is in it.
struct Drawing {
    side: usize,
    cells: Vec<Option<bool>>,
}

impl Drawing {
    fn new(side: usize) -> Drawing {
        Drawing {
            side,
            cells: vec![None; side * side],
        }
    }

    fn set(&mut self, row: usize, column: usize, black: bool) {
        self.cells[row * self.side + column] = Some(black);
    }

    /// Draws everything that is the same in every code of this size.
    fn marks(&mut self) {
        let far = self.side - 7;
        for (top, left) in [(0, 0), (0, far), (far, 0)] {
            self.corner(top, left);
        }
        let middle = self.side - 7;
        for row in 0..5_usize {
            for column in 0..5_usize {
                let from_middle = row.abs_diff(2).max(column.abs_diff(2));
                self.set(middle - 2 + row, middle - 2 + column, from_middle != 1);
            }
        }
        for at in 8..self.side - 8 {
            self.set(6, at, at % 2 == 0);
            self.set(at, 6, at % 2 == 0);
        }
        for bit in 0..15 {
            let black = WRITTEN_AS >> (14 - bit) & 1 == 1;
            let (row, column) = match bit {
                0..=5 => (8, bit),
                6 => (8, 7),
                7 => (8, 8),
                8 => (7, 8),
                _ => (14 - bit, 8),
            };
            self.set(row, column, black);
            match bit {
                0..=6 => self.set(self.side - 1 - bit, 8, black),
                _ => self.set(8, self.side - 15 + bit, black),
            }
        }
        self.set(self.side - 8, 8, true);
    }

    /// One of the three large squares, with the white line around it.
    fn corner(&mut self, top: usize, left: usize) {
        for row in 0..9_usize {
            for column in 0..9_usize {
                // The square begins behind the white line.
                let place = |at: usize, from: usize| (at + from).checked_sub(1);
                let (Some(y), Some(x)) = (place(row, top), place(column, left)) else {
                    continue;
                };
                if y < self.side && x < self.side {
                    let from_middle = row.abs_diff(4).max(column.abs_diff(4));
                    self.set(y, x, matches!(from_middle, 0 | 1 | 3));
                }
            }
        }
    }

    /// Writes the bytes into what is still empty, two columns at a time, up and down in turn.
    fn fill(&mut self, bytes: &[u8]) {
        let mut bits = bytes
            .iter()
            .flat_map(|byte| (0..8).rev().map(move |bit| byte >> bit & 1 == 1));
        let mut up = true;
        // The column with the dotted line is left out.
        let pairs = (0..self.side).rev().filter(|column| *column != 6);
        let pairs: Vec<usize> = pairs.collect();
        for pair in pairs.chunks(2) {
            for at in 0..self.side {
                let row = if up { self.side - 1 - at } else { at };
                for column in pair {
                    if self.cells[row * self.side + column].is_none() {
                        let bit = bits.next().unwrap_or(false);
                        self.set(row, *column, bit ^ ((row + column) % 2 == 0));
                    }
                }
            }
            up = !up;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_gets_the_smallest_code_that_holds_it() {
        let side = |length| QrCode::of(&"a".repeat(length)).map(|code| code.side());
        assert_eq!(side(42), Some(29));
        assert_eq!(side(43), Some(33));
        assert_eq!(side(62), Some(33));
        assert_eq!(side(63), None);
    }

    /// The example that the standard for QR codes works through.
    #[test]
    fn mistakes_are_put_right_as_the_standard_says() {
        let part = [
            0x10, 0x20, 0x0c, 0x56, 0x61, 0x80, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11,
            0xec, 0x11,
        ];
        let mends = [0xa5, 0x24, 0xd4, 0xc1, 0xed, 0x36, 0xc7, 0x87, 0x2c, 0x55];
        assert_eq!(mending(&part, mends.len()), mends);
    }
}
