//! Folds a course name's bytes as they stream in into what a course keeps:
//! `A-Z`, `0-9`, space and `-._'`, at most `NAME` bytes.
//!
//! Text is UTF-8, read a byte at a time in pieces of any size. A comma
//! directly between two digits is a `.`; any other comma is a blank. ASCII
//! whitespace and the Unicode blanks `U+00A0`, `U+2007`, `U+2009` and
//! `U+202F` become a blank, and blanks collapse to one with none at either
//! end. ASCII letters become capitals. German umlauts and sharp S are
//! written out, and the other Latin letters of `U+00C0..=U+017F` become
//! their base letter; combining marks, emoji, everything else and bytes
//! that do not decode as UTF-8 are dropped. A name is cut at `NAME` bytes,
//! not dropped, and a letter that folds to two bytes is not split.
//! Folding an already folded name leaves it as it is.
use super::NAME;

/// Folds UTF-8 bytes into a course name, a byte at a time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Folder {
    /// Bits of the code point being read.
    code: u32,
    /// The smallest code point of the length being read.
    min: u32,
    /// Continuation bytes still to come.
    left: u8,
    /// A comma was read, waiting for the character after it.
    comma: bool,
    /// The character before the one being read was an ASCII digit.
    after_digit: bool,
    /// A blank waits for a character after it.
    blank: bool,
    /// No more bytes are kept: the name is `NAME` bytes or a two-letter
    /// fold did not fit.
    full: bool,
    /// Bytes of the name written so far.
    len: u8,
}

impl Folder {
    pub(crate) const fn new() -> Self {
        Self {
            code: 0,
            min: 0,
            left: 0,
            comma: false,
            after_digit: false,
            blank: false,
            full: false,
            len: 0,
        }
    }

    /// Fold one byte, handing each byte of the name so far kept to `put`, in
    /// order and at most `NAME` of them.
    pub(crate) fn push(&mut self, byte: u8, mut put: impl FnMut(u8)) {
        if self.full {
            return;
        }
        if self.left > 0 {
            if byte & 0xC0 == 0x80 {
                self.code = (self.code << 6) | u32::from(byte & 0x3F);
                self.left -= 1;
                if self.left == 0 {
                    let code = self.code;
                    if code >= self.min && code <= 0x10_FFFF && !(0xD800..=0xDFFF).contains(&code) {
                        self.scalar(code, &mut put);
                    }
                }
                return;
            }
            // Not a continuation: drop the incomplete sequence and read this
            // byte afresh.
            self.left = 0;
        }
        match byte {
            0x00..=0x7F => self.scalar(u32::from(byte), &mut put),
            0xC2..=0xDF => self.begin(u32::from(byte & 0x1F), 0x80, 1),
            0xE0..=0xEF => self.begin(u32::from(byte & 0x0F), 0x800, 2),
            0xF0..=0xF4 => self.begin(u32::from(byte & 0x07), 0x1_0000, 3),
            _ => {}
        }
    }

    fn begin(&mut self, code: u32, min: u32, left: u8) {
        self.code = code;
        self.min = min;
        self.left = left;
    }

    fn scalar(&mut self, code: u32, put: &mut impl FnMut(u8)) {
        let digit = matches!(code, 0x30..=0x39);
        if self.comma {
            self.comma = false;
            if self.after_digit && digit {
                self.write(b".", put);
            } else {
                self.blank();
            }
            self.after_digit = false;
        }
        if code == u32::from(b',') {
            self.comma = true;
            return;
        }
        self.after_digit = digit;
        if code < 0x80 {
            self.ascii(code as u8, put);
        } else if (0xC0..=0x17F).contains(&code) {
            self.latin(code, put);
        } else {
            match code {
                0x00A0 | 0x2007 | 0x2009 | 0x202F => self.blank(),
                0x2010..=0x2015 => self.write(b"-", put),
                0x2018 | 0x2019 => self.write(b"'", put),
                0x1E9E => self.write(b"SS", put),
                _ => {}
            }
        }
    }

    fn ascii(&mut self, byte: u8, put: &mut impl FnMut(u8)) {
        let byte = byte.to_ascii_uppercase();
        if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
            self.blank();
        } else if super::name_byte(byte) {
            self.write(&[byte], put);
        }
    }

    fn latin(&mut self, code: u32, put: &mut impl FnMut(u8)) {
        let letter = LATIN[(code - 0xC0) as usize];
        match letter {
            1..=26 => self.write(&[b'A' + letter - 1], put),
            27 => self.write(b"AE", put),
            28 => self.write(b"OE", put),
            29 => self.write(b"UE", put),
            30 => self.write(b"SS", put),
            31 => self.write(b"IJ", put),
            32 => self.write(b"TH", put),
            _ => {}
        }
    }

    fn blank(&mut self) {
        if self.len > 0 {
            self.blank = true;
        }
    }

    fn write(&mut self, bytes: &[u8], put: &mut impl FnMut(u8)) {
        if self.full {
            return;
        }
        let space = usize::from(self.blank && self.len > 0);
        if usize::from(self.len) + space + bytes.len() > NAME {
            self.full = true;
            return;
        }
        if space == 1 {
            put(b' ');
            self.len += 1;
        }
        self.blank = false;
        for &byte in bytes {
            put(byte);
        }
        self.len += bytes.len() as u8;
    }
}

/// The letters a Latin letter in `U+00C0..=U+017F` folds to, by its offset
/// from `U+00C0`: 0 drops it, 1..=26 is `A`..=`Z`, and 27..=32 are `AE`,
/// `OE`, `UE`, `SS`, `IJ` and `TH`.
static LATIN: [u8; 0xC0] = [
    1, 1, 1, 1, 27, 1, 27, 3, 5, 5, 5, 5, 9, 9, 9, 9, // U+00C0
    4, 14, 15, 15, 15, 15, 28, 0, 15, 21, 21, 21, 29, 25, 32, 30, // U+00D0
    1, 1, 1, 1, 27, 1, 27, 3, 5, 5, 5, 5, 9, 9, 9, 9, // U+00E0
    4, 14, 15, 15, 15, 15, 28, 0, 15, 21, 21, 21, 29, 25, 32, 25, // U+00F0
    1, 1, 1, 1, 1, 1, 3, 3, 3, 3, 3, 3, 3, 3, 4, 4, // U+0100
    4, 4, 5, 5, 5, 5, 5, 5, 5, 5, 5, 5, 7, 7, 7, 7, // U+0110
    7, 7, 7, 7, 8, 8, 8, 8, 9, 9, 9, 9, 9, 9, 9, 9, // U+0120
    9, 9, 31, 31, 10, 10, 11, 11, 11, 12, 12, 12, 12, 12, 12, 12, // U+0130
    12, 12, 12, 14, 14, 14, 14, 14, 14, 14, 14, 14, 15, 15, 15, 15, // U+0140
    15, 15, 28, 28, 18, 18, 18, 18, 18, 18, 19, 19, 19, 19, 19, 19, // U+0150
    19, 19, 20, 20, 20, 20, 20, 20, 21, 21, 21, 21, 21, 21, 21, 21, // U+0160
    21, 21, 21, 21, 23, 23, 25, 25, 25, 26, 26, 26, 26, 26, 26, 19, // U+0170
];
