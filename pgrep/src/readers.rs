//! Line readers for the encodings pgrep.exe understands, ported from the original: each reader turns a file into
//! lines of CP932 bytes plus a terminator type (0 none, 1 CR, 2 LF, 3 CRLF).  The behaviours that look odd (what a
//! broken sequence does, how a long line is cut, where a BOM is skipped) are the original's.

use crate::cp;

pub const EOF: i32 = -1;

/// A byte source with the `ungetc` the original relies on.
pub struct Src<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Src<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Src { data, pos: 0 }
    }
    pub fn consumed(&self) -> usize {
        self.pos
    }
    /// A well-formed 4-byte UTF-8 sequence starting with `lead` (already read): consumes the 3 continuation bytes and
    /// returns the code point; consumes nothing otherwise.
    pub fn utf8_tail4(&mut self, lead: u8) -> Option<u32> {
        let t = self.data.get(self.pos..self.pos + 3)?;
        if t.iter().any(|b| b & 0xC0 != 0x80) {
            return None;
        }
        let ok = match lead {
            0xF0 => t[0] >= 0x90,
            0xF1..=0xF3 => true,
            0xF4 => t[0] <= 0x8F,
            _ => false,
        };
        if !ok {
            return None;
        }
        self.pos += 3;
        Some(((lead as u32 & 7) << 18) | ((t[0] as u32 & 0x3F) << 12) | ((t[1] as u32 & 0x3F) << 6) | (t[2] as u32 & 0x3F))
    }
    #[inline]
    pub fn getc(&mut self) -> i32 {
        if self.pos < self.data.len() {
            let b = self.data[self.pos];
            self.pos += 1;
            b as i32
        } else {
            EOF
        }
    }
    #[inline]
    pub fn ungetc(&mut self, c: i32) {
        if c != EOF && self.pos > 0 {
            self.pos -= 1;
        }
    }
}

pub struct Line {
    pub bytes: Vec<u8>,
    pub term: u8,
}

pub trait Reader {
    fn next_line(&mut self) -> Line;
}

/// Units kept per line: the unit buffer starts with room for 65536 and only grows (up to 65000) beyond that, so
/// the original ends up keeping 65536.
const UNIT_CAP: usize = 0x10000;

// ---- tables copied from the original's data -----------------------------------------------------------------------

/// DAT_0040e020: bit0 EUC/JIS lead (A1-FE), bit1 EUC/JIS trail (A1-FE), bit2 0x8E, bit3 half-width kana (A1-DF),
/// bit4 Shift_JIS lead (81-9F, E0-FC, 8E), bit5 Shift_JIS trail (40-7E, 80-FC).
pub static E020: [u8; 256] = build_e020();

const fn build_e020() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut i = 0x21;
    while i < 0x40 {
        t[i] = 0xC0;
        i += 1;
    }
    i = 0x40;
    while i < 0x7F {
        t[i] = 0xE0;
        i += 1;
    }
    t[0x80] = 0x20;
    i = 0x81;
    while i < 0xA0 {
        t[i] = 0x30;
        i += 1;
    }
    t[0x8E] = 0x34;
    t[0xA0] = 0x20;
    i = 0xA1;
    while i < 0xE0 {
        t[i] = 0x2B;
        i += 1;
    }
    i = 0xE0;
    while i < 0xFD {
        t[i] = 0x33;
        i += 1;
    }
    t[0xFD] = 0x03;
    t[0xFE] = 0x03;
    t
}

/// DAT_0040a3e0 (indexed by lead & 0x7f): which Shift_JIS lead bytes can be followed by a trail byte.
static A3E0: [u8; 128] = [
    1, 1, 1, 1, 1, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, //
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, //
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, //
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0, 0,
];

/// DAT_0040a358: 17 records of 8 bytes describing the ISO-2022-JP escape sequences.
static A358: [u8; 136] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1b, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, //
    0x28, 0x03, 0x05, 0x01, 0x1b, 0x00, 0x00, 0x00, 0x24, 0x04, 0x09, 0x01, 0x1b, 0x00, 0x00, 0x00, //
    0x29, 0x00, 0x0e, 0x01, 0x1b, 0x00, 0x00, 0x00, 0x42, 0x06, 0x00, 0x02, 0x1b, 0x28, 0x00, 0x00, //
    0x4a, 0x07, 0x00, 0x0a, 0x1b, 0x28, 0x00, 0x00, 0x49, 0x08, 0x00, 0x12, 0x1b, 0x28, 0x00, 0x00, //
    0x48, 0x00, 0x00, 0x0a, 0x1b, 0x28, 0x00, 0x00, 0x42, 0x0a, 0x00, 0x1a, 0x1b, 0x24, 0x00, 0x00, //
    0x40, 0x0b, 0x00, 0x1a, 0x1b, 0x24, 0x00, 0x00, 0x29, 0x00, 0x0c, 0x02, 0x1b, 0x24, 0x00, 0x00, //
    0x42, 0x0d, 0x00, 0x9b, 0x1b, 0x24, 0x29, 0x00, 0x40, 0x00, 0x00, 0x9b, 0x1b, 0x24, 0x29, 0x00, //
    0x42, 0x0f, 0x00, 0x82, 0x1b, 0x29, 0x00, 0x00, 0x4a, 0x10, 0x00, 0x8a, 0x1b, 0x29, 0x00, 0x00, //
    0x49, 0x00, 0x00, 0x92, 0x1b, 0x29, 0x00, 0x00,
];

/// DAT_0040a460: base64 value + 1 for UTF-7 characters (0 = not a base64 character).
pub fn b64(c: u8) -> u8 {
    match c {
        b'A'..=b'Z' => c - b'A' + 1,
        b'a'..=b'z' => c - b'a' + 27,
        b'0'..=b'9' => c - b'0' + 53,
        b'+' => 0x3F,
        b'/' => 0x40,
        _ => 0,
    }
}

// ---- EUC-JP / JIS -> Shift_JIS -------------------------------------------------------------------------------------

/// NEC/IBM extension rows (0xED/0xEE) as the original remaps them (FUN_00401110).
fn nec_ibm(b1: &mut u8, b2: &mut u8) {
    let v = ((*b1 as u32) << 8) | *b2 as u32;
    if !(v > 0xED3F && v < 0xEEFD) {
        return;
    }
    let nv = if v < 0xED63 {
        v + 0xD1C
    } else if v < 0xED7F {
        v + 0xD1D
    } else if v < 0xEDE1 {
        v + 0xD1C
    } else if v < 0xEDFD {
        v + 0xD5F
    } else if v < 0xEE63 {
        v + 0xD1C
    } else if v < 0xEE7F {
        v + 0xD1D
    } else if v < 0xEEE1 {
        v + 0xD1C
    } else if v < 0xEEED {
        v + 0xD5F
    } else if v < 0xEEF9 {
        v + 0xB51
    } else if v == 0xEEF9 {
        0x81CA
    } else {
        v + 0xB5B
    };
    *b1 = (nv >> 8) as u8;
    *b2 = nv as u8;
}

/// FUN_004010a0: a JIS X 0208 pair (both bytes with the high bit set) to Shift_JIS.
fn jis_to_sjis(lead: u8, trail: u8) -> (u8, u8) {
    let mut u = (lead & 0x7F) as u32;
    let mut t = trail & 0x7F;
    if u > 0x5E {
        u += 0x80;
    }
    let (b1, b2);
    if u & 1 == 0 {
        b2 = t.wrapping_add(0x7E);
        b1 = (((u.wrapping_sub(0x30)) >> 1) as u8).wrapping_sub(0x78);
    } else {
        if t > 0x5F {
            t = t.wrapping_add(1);
        }
        b2 = t.wrapping_add(0x1F);
        b1 = (((u.wrapping_sub(0x31)) >> 1) as u8).wrapping_sub(0x77);
    }
    let (mut b1, mut b2) = (b1, b2);
    if b1 == 0xED || b1 == 0xEE {
        nec_ibm(&mut b1, &mut b2);
    }
    (b1, b2)
}

/// FUN_00401000: a whole EUC-JP line to Shift_JIS.
fn euc_to_sjis(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(src.len());
    let mut i = 0;
    while i < src.len() {
        let b = src[i];
        let next = src.get(i + 1).copied();
        if E020[b as usize] & 1 != 0 && next.map_or(false, |n| E020[n as usize] & 2 != 0) {
            let (a, c) = jis_to_sjis(b, next.unwrap());
            out.push(a);
            out.push(c);
            i += 2;
        } else if b == 0x8E && next.map_or(false, |n| E020[n as usize] & 8 != 0) {
            out.push(next.unwrap());
            i += 2;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

// ---- terminator helper --------------------------------------------------------------------------------------------

/// After a line ended with `c` (CR, LF or EOF) work out the terminator type, consuming the LF of a CRLF.
fn finish_term(src: &mut Src, c: i32) -> u8 {
    if c == 0x0D {
        let n = src.getc();
        if n == 0x0A {
            3
        } else {
            src.ungetc(n);
            1
        }
    } else if c == 0x0A {
        2
    } else {
        0
    }
}

// ---- EUC-JP --------------------------------------------------------------------------------------------------------

pub struct Euc<'a> {
    pub src: Src<'a>,
}

impl Reader for Euc<'_> {
    fn next_line(&mut self) -> Line {
        let mut raw = Vec::new();
        let c = loop {
            let c = self.src.getc();
            if c == EOF || c == 0x0D || c == 0x0A {
                break c;
            }
            if raw.len() < 0x1FBD0 {
                raw.push(c as u8);
            }
        };
        let bytes = if raw.is_empty() { raw } else { euc_to_sjis(&raw) };
        let term = finish_term(&mut self.src, c);
        Line { bytes, term }
    }
}

// ---- ISO-2022-JP ---------------------------------------------------------------------------------------------------

pub struct Jis<'a> {
    pub src: Src<'a>,
    push: Vec<u8>,
    g0: u32,
    g1: u32,
    shift: bool,
}

impl<'a> Jis<'a> {
    pub fn new(src: Src<'a>) -> Self {
        Jis { src, push: Vec::new(), g0: 8, g1: 0x10, shift: false }
    }
    fn getc(&mut self) -> i32 {
        match self.push.pop() {
            Some(b) => b as i32,
            None => self.src.getc(),
        }
    }
}

impl Reader for Jis<'_> {
    fn next_line(&mut self) -> Line {
        let mut out: Vec<u8> = Vec::new();
        let mut count = 0usize;
        loop {
            let c = self.getc();
            if c == EOF || c == 0x0D || c == 0x0A {
                let term = if c == 0x0D {
                    let n = self.getc();
                    if n == 0x0A {
                        3
                    } else {
                        if n != EOF {
                            self.push.push(n as u8);
                        }
                        1
                    }
                } else if c == 0x0A {
                    2
                } else {
                    0
                };
                return Line { bytes: out, term };
            }
            if c == 0x0E {
                self.shift = true;
                continue;
            }
            if c == 0x0F {
                self.shift = false;
                continue;
            }
            if c == 0x1B {
                let mut ch = self.getc();
                let mut state = 2usize;
                let mut fail_rec = 0usize;
                let mut matched = false;
                'esc: loop {
                    let mut rec;
                    loop {
                        rec = state * 8;
                        if ch != A358[rec] as i32 {
                            break;
                        }
                        let next = A358[rec + 2] as usize;
                        if next == 0 {
                            let flags = A358[rec + 3] as u32;
                            if flags & 0x80 == 0 {
                                self.g0 = flags & 0x78;
                            } else {
                                self.g1 = flags & 0x78;
                            }
                            matched = true;
                            break 'esc;
                        }
                        state = next;
                        ch = self.getc();
                    }
                    let alt = A358[rec + 1] as usize;
                    if alt == 0 {
                        fail_rec = rec;
                        break 'esc;
                    }
                    state = alt;
                }
                if matched {
                    continue;
                }
                // not a sequence this reader knows: give back what was read after the ESC, keep the ESC itself
                if ch != EOF {
                    self.push.push(ch as u8);
                }
                let n = (A358[fail_rec + 3] & 7) as i32 - 1;
                if n > 0 {
                    let mut p = fail_rec + (A358[fail_rec + 3] & 7) as usize + 3;
                    for _ in 0..n {
                        if A358[p] != 0xFF {
                            self.push.push(A358[p]);
                        }
                        p -= 1;
                    }
                }
                count += 1;
                if count < 0xFDE9 {
                    out.push(0x1B);
                }
                continue;
            }
            if c < 0x21 || c == 0x7F {
                count += 1;
                if count < 0xFDE9 {
                    out.push(c as u8);
                }
                continue;
            }
            let mode = if !self.shift && c < 0x80 { self.g0 } else { self.g1 };
            match mode {
                0 | 8 => {
                    let v = (c & 0x7F) as u8;
                    if v < 0x20 {
                        continue;
                    }
                    count += 1;
                    if count < 0xFDE9 {
                        out.push(v);
                    }
                }
                0x10 => {
                    let v = (c | 0x80) as u8;
                    if E020[v as usize] & 8 == 0 {
                        continue;
                    }
                    count += 1;
                    if count < 0xFDE9 {
                        out.push(v);
                    }
                }
                0x18 => {
                    let c2 = self.getc();
                    let l = (c | 0x80) as u8;
                    if c2 == EOF || E020[l as usize] & 1 == 0 || E020[((c2 as u8) | 0x80) as usize] & 2 == 0 {
                        continue;
                    }
                    count += 2;
                    if count < 0xFDE9 {
                        let (a, b) = jis_to_sjis(l, (c2 as u8) | 0x80);
                        out.push(a);
                        out.push(b);
                    }
                }
                _ => continue,
            }
        }
    }
}

// ---- UTF-8 (1 to 3 bytes; longer sequences are invalid, as in the original) --------------------------------------------

pub struct Utf8<'a> {
    pub src: Src<'a>,
}

fn units_to_line(units: &[u16], strip_bom: bool) -> Vec<u8> {
    let mut u = units;
    if strip_bom && !u.is_empty() && u[0] == 0xFEFF {
        u = &u[1..];
    }
    if u.is_empty() {
        return Vec::new();
    }
    cp::wide_to_cp932(u).0
}

impl Reader for Utf8<'_> {
    fn next_line(&mut self) -> Line {
        let mut units: Vec<u16> = Vec::new();
        let mut c;
        'line: loop {
            c = self.src.getc();
            if c == EOF || c == 0x0D || c == 0x0A {
                break;
            }
            let unit: Option<u16> = if c < 0x80 {
                Some(c as u16)
            } else if c < 0xF0 {
                if c < 0xE0 {
                    if c > 0xBF {
                        let hi = ((c & 0x1F) << 6) as u32;
                        let c2 = self.src.getc();
                        if c2 == EOF {
                            c = EOF;
                            break 'line;
                        }
                        if c2 & 0xC0 == 0x80 {
                            Some((hi | (c2 & 0x3F) as u32) as u16)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    let hi = ((c as u32) << 12) as u32;
                    let c2 = self.src.getc();
                    if c2 == EOF {
                        c = EOF;
                        break 'line;
                    }
                    if c2 & 0xC0 == 0x80 {
                        let mid = hi | (((c2 & 0x3F) as u32) << 6);
                        let c3 = self.src.getc();
                        if c3 == EOF {
                            c = EOF;
                            break 'line;
                        }
                        if c3 & 0xC0 == 0x80 {
                            Some((mid | (c3 & 0x3F) as u32) as u16)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
            } else if c <= 0xF4 && crate::slots::enabled() {
                // characters beyond the BMP become a surrogate pair (the original drops them); the slot scheme can hold them
                match self.src.utf8_tail4(c as u8) {
                    Some(cp) => {
                        let v = cp - 0x10000;
                        for u in [0xD800 + (v >> 10) as u16, 0xDC00 + (v & 0x3FF) as u16] {
                            if units.len() < UNIT_CAP {
                                units.push(u);
                            }
                        }
                        None
                    }
                    None => None,
                }
            } else {
                None
            };
            if let Some(u) = unit {
                if units.len() < UNIT_CAP {
                    units.push(u);
                }
            }
        }
        let bytes = units_to_line(&units, true);
        let term = finish_term(&mut self.src, c);
        Line { bytes, term }
    }
}

// ---- UTF-16 --------------------------------------------------------------------------------------------------------

pub struct Utf16<'a> {
    pub src: Src<'a>,
    /// true = little endian (the original's `[0x24] != 0`)
    pub le: bool,
    pending: i32,
}

impl<'a> Utf16<'a> {
    pub fn new(src: Src<'a>, le: bool) -> Self {
        Utf16 { src, le, pending: -1 }
    }
    /// FUN_00402160: the next 16-bit unit; a byte-order mark anywhere switches the byte order and is skipped.
    fn getu(&mut self) -> i32 {
        if self.pending >= 0 {
            let v = self.pending;
            self.pending = -1;
            return v;
        }
        loop {
            let a = self.src.getc();
            if a == EOF {
                return EOF;
            }
            let b = self.src.getc();
            if b == EOF {
                return EOF;
            }
            let v = if self.le { ((b as u32) << 8) | a as u32 } else { ((a as u32) << 8) | b as u32 };
            if v != 0xFFFE && v != 0xFEFF {
                return v as i32;
            }
            self.le = (a & 1) != 0;
        }
    }
}

impl Reader for Utf16<'_> {
    fn next_line(&mut self) -> Line {
        let mut units: Vec<u16> = Vec::new();
        let mut c = self.getu();
        if c != EOF {
            loop {
                if c == 0x0D || c == 0x0A {
                    break;
                }
                if units.len() < UNIT_CAP {
                    units.push(c as u16);
                }
                c = self.getu();
                if c == EOF {
                    break;
                }
            }
        }
        let term = if c != 0x0D {
            if c == 0x0A {
                2
            } else {
                0
            }
        } else {
            let n = self.getu();
            if n == 0x0A {
                3
            } else {
                self.pending = n;
                1
            }
        };
        let bytes = if units.is_empty() { Vec::new() } else { cp::wide_to_cp932(&units).0 };
        Line { bytes, term }
    }
}

// ---- UTF-7 ---------------------------------------------------------------------------------------------------------

pub struct Utf7<'a> {
    pub src: Src<'a>,
    in_b64: i32,
    decoded: Vec<u16>,
    idx: usize,
    pending: i32,
}

impl<'a> Utf7<'a> {
    pub fn new(src: Src<'a>) -> Self {
        Utf7 { src, in_b64: 0, decoded: Vec::new(), idx: 0, pending: -1 }
    }

    /// FUN_004025e0
    fn getu(&mut self) -> i32 {
        if self.pending >= 0 {
            let v = self.pending;
            self.pending = -1;
            return v;
        }
        while self.decoded.len() <= self.idx {
            if self.in_b64 == 0 {
                let c = self.src.getc();
                if c == b'+' as i32 {
                    self.in_b64 = 1;
                } else if c < 0x80 {
                    return c; // includes EOF
                }
                // a byte >= 0x80 outside a base64 run is dropped
            } else {
                let mut buf: Vec<u8> = Vec::new();
                loop {
                    let c = self.src.getc();
                    if c < 0 || c > 0x7F || b64(c as u8) == 0 {
                        if c == b'-' as i32 {
                            if self.in_b64 == 1 {
                                self.in_b64 = 0;
                                return b'+' as i32;
                            }
                        } else if c >= 0 {
                            self.src.ungetc(c);
                        }
                        self.in_b64 = 0;
                        break;
                    }
                    buf.push(c as u8);
                    self.in_b64 += 1;
                    if buf.len() >= 0x100 {
                        break;
                    }
                }
                self.idx = 0;
                self.decoded.clear();
                let (mut acc, mut bits) = (0u32, 0i32);
                for &ch in &buf {
                    acc = (acc << 6) | (b64(ch) - 1) as u32;
                    bits += 6;
                    if bits > 15 {
                        bits -= 16;
                        self.decoded.push((acc >> bits) as u16);
                    }
                }
            }
        }
        let v = self.decoded[self.idx];
        self.idx += 1;
        v as i32
    }
}

impl Reader for Utf7<'_> {
    fn next_line(&mut self) -> Line {
        let mut units: Vec<u16> = Vec::new();
        let mut c = self.getu();
        if c != EOF {
            loop {
                if c == 0x0D || c == 0x0A {
                    break;
                }
                if units.len() < UNIT_CAP {
                    units.push(c as u16);
                }
                c = self.getu();
                if c == EOF {
                    break;
                }
            }
        }
        let term = if c != 0x0D {
            if c == 0x0A {
                2
            } else {
                0
            }
        } else {
            let n = self.getu();
            if n == 0x0A {
                3
            } else {
                self.pending = n;
                1
            }
        };
        let bytes = if units.is_empty() { Vec::new() } else { cp::wide_to_cp932(&units).0 };
        Line { bytes, term }
    }
}

// ---- automatic detection (FUN_00401260 / FUN_004014a0) ---------------------------------------------------------------

#[derive(Default)]
pub struct Detector {
    b0: u8,
    b1: u8,
    b2: u8,
    b3: u8,
    cnt: i32,
    last: u32,
    nul: [i32; 2],
    result: i32,
    hi: i32,
    sjis_bad: i32,
    sjis_pair: i32,
    sjis_kana: i32,
    euc_bad: i32,
    euc_pair: i32,
    u8_ok: i32,
    u8_bad: i32,
    bom8: bool,
    u7_err: i32,
    u7: i32,
    u7_ok: i32,
    jis_esc: i32,
    first: [u8; 2],
    /// DAT_0040e4e8: 0 lets the detector report UTF-7
    pub u7_disabled: bool,
}

impl Detector {
    pub fn new(u7_disabled: bool) -> Self {
        Detector { u7_disabled, ..Default::default() }
    }

    fn any_state(&self) -> bool {
        self.b0 != 0 || self.b1 != 0 || self.b2 != 0 || self.b3 != 0
    }

    /// the tail shared by the 7-bit paths: the UTF-7 run tracking
    fn u7_tail(&mut self, b: u8) {
        let iv = self.u7;
        if iv == 0 {
            return;
        }
        if b64(b) != 0 {
            self.u7 += 1;
            return;
        }
        if iv > 4 || (b == b'-' && iv == 2) {
            self.u7 = 0;
            self.u7_ok += 1;
            return;
        }
        self.u7_err += 1;
        self.u7 = 0;
    }

    pub fn feed(&mut self, b: u8) {
        let old = self.cnt;
        self.cnt = old + 1;
        if b > 0x7F {
            self.hi += 1;
        }
        self.last = (self.last << 8) | b as u32;
        let seven_bit_path;
        if b == 0 {
            self.nul[((old + 1) & 1) as usize] += 1;
            seven_bit_path = true;
        } else if b == 0x1B {
            self.b2 = 1;
            seven_bit_path = true;
        } else if b == b'+' {
            if self.u7 == 0 {
                self.u7 = 1;
            }
            seven_bit_path = true;
        } else {
            seven_bit_path = b < 0x80;
        }
        if seven_bit_path {
            if !self.any_state() {
                self.u7_tail(b);
                return;
            }
        }
        // LAB_004012e5
        if b > 0xFD && self.cnt < 3 {
            self.first[(self.cnt - 1) as usize] = b;
        }
        // Shift_JIS
        let e = E020[b as usize];
        if self.b0 == 0 {
            if e & 0x10 == 0 {
                if e & 8 == 0 {
                    if b > 0x7F {
                        self.sjis_bad += 1;
                    }
                } else {
                    self.sjis_kana += 1;
                }
            } else {
                self.b0 = b;
            }
        } else if A3E0[(self.b0 & 0x7F) as usize] == 0 || e & 0x20 == 0 {
            self.b0 = 0;
            self.sjis_bad += 1;
        } else {
            self.b0 = 0;
            self.sjis_pair += 1;
        }
        // EUC-JP
        if self.b1 == 0 {
            if e & 5 == 0 {
                if b > 0x7F {
                    self.euc_bad += 1;
                }
            } else {
                self.b1 = b;
            }
        } else {
            let p = E020[self.b1 as usize];
            if (p & 1 == 0 || e & 2 == 0) && (p & 4 == 0 || e & 8 == 0) {
                self.b1 = 0;
                self.euc_bad += 1;
            } else {
                self.b1 = 0;
                self.euc_pair += 1;
            }
        }
        // ISO-2022-JP escape sequences
        if self.b2 != 0 {
            let mut exp = A358[self.b2 as usize * 8];
            let mut done = false;
            while exp != b {
                let nb = A358[self.b2 as usize * 8 + 1];
                self.b2 = nb;
                if nb == 0 {
                    done = true;
                    break;
                }
                exp = A358[nb as usize * 8];
            }
            if !done {
                let nb = A358[self.b2 as usize * 8 + 2];
                self.b2 = nb;
                if nb == 0 {
                    self.jis_esc += 1;
                }
            }
        }
        // UTF-8
        if self.last == 0x00EF_BBBF && self.cnt == 3 {
            self.bom8 = true;
        }
        let mut u7_error_now = false;
        let mut goto_tail = false;
        if self.b3 == 0 {
            if b > 0xEF {
                self.u8_bad += 1;
                u7_error_now = b > 0x7F;
            } else if b > 0xDF {
                self.b3 = 2;
                u7_error_now = b > 0x7F;
            } else if b > 0xBF {
                self.b3 = 1;
                u7_error_now = b > 0x7F;
            } else if b > 0x7F {
                self.u8_bad += 1;
                u7_error_now = true;
            } else {
                goto_tail = true;
            }
        } else {
            self.b3 -= 1;
            if b & 0xC0 == 0x80 {
                if self.b3 == 0 {
                    self.u8_ok += 1;
                }
            } else {
                self.u8_bad += 1;
            }
            u7_error_now = b > 0x7F;
            goto_tail = !u7_error_now;
        }
        if u7_error_now {
            self.u7_err += 1;
            self.u7 = 0;
            return;
        }
        if goto_tail {
            self.u7_tail(b);
        }
    }

    /// FUN_004014a0
    pub fn evaluate(&mut self, fin: bool) -> i32 {
        if self.result != 0 {
            return self.result;
        }
        let bom16 = self.first[0] as u16 | ((self.first[1] as u16) << 8);
        if bom16 != 0xFFFE && bom16 != 0xFEFF {
            if self.bom8 && self.u8_bad == 0 {
                return self.set(6);
            }
            if self.jis_esc > 1 {
                return self.set(5);
            }
            if !fin && self.u8_bad + self.euc_bad + self.sjis_bad < 0x32 {
                return 0;
            }
            let th = if fin { 1 } else { 5 };
            if self.u8_bad == 0 && th <= self.euc_bad && th <= self.sjis_bad {
                return self.set(6);
            }
            if self.euc_bad == 0 && th <= self.u8_bad && th <= self.sjis_bad {
                return self.set(4);
            }
            if self.sjis_bad == 0 && th <= self.u8_bad && th <= self.euc_bad {
                return self.set(3);
            }
            let (n0, n1) = (self.nul[0], self.nul[1]);
            if n0 + n1 == 0 || self.sjis_bad < th || self.euc_bad < th || self.u8_bad < th {
                if !fin {
                    return 0;
                }
                if self.u8_ok > 0 && self.u8_bad == 0 && self.euc_bad != 0 && (self.sjis_bad != 0 || self.sjis_pair <= self.sjis_kana * 5) {
                    return self.set(6);
                }
                if self.euc_bad <= self.sjis_bad && self.sjis_pair < self.sjis_kana {
                    return self.set(4);
                }
                let sum = self.sjis_bad + self.euc_bad;
                let diff = self.euc_bad - self.sjis_bad;
                if sum != 0 {
                    let q = (sum + ((sum >> 31) & 3)) >> 2;
                    if q < diff {
                        return self.set(3);
                    }
                    if -q != diff && q <= -diff {
                        return self.set(4);
                    }
                    let d2 = self.euc_pair - self.sjis_kana;
                    let ge = d2 - self.sjis_pair >= 0;
                    if d2 != self.sjis_pair && ge {
                        return self.set(4);
                    }
                    if ge && !self.u7_disabled && self.u7_ok > 9 && (self.cnt + ((self.cnt >> 31) & 0x1FF)) >> 9 < self.u7_ok && self.u7_err * 0x100 < self.u7_ok {
                        return self.set(8);
                    }
                    return self.set(3);
                }
                if !self.u7_disabled && self.u7_ok > 9 && (self.cnt + ((self.cnt >> 31) & 0x1FF)) >> 9 < self.u7_ok && (self.u7_err + self.hi) * 0x100 < self.u7_ok {
                    return self.set(8);
                }
                return self.set(3);
            }
            let div = if fin { 8 } else { 32 };
            let q = (n0 + n1) / div;
            if q == 0 {
                if !fin {
                    return 0;
                }
                return self.set(1);
            }
            if q <= n0 && q <= n1 {
                return self.set(1);
            }
            // UTF-16 without a BOM: guess the byte order from where the zero bytes fall
            let v: u16 = (((n1 <= n0) as u16).wrapping_sub(1) & 0xFF).wrapping_sub(0x101);
            self.first = [v as u8, (v >> 8) as u8];
        }
        self.set(7)
    }

    fn set(&mut self, v: i32) -> i32 {
        self.result = v;
        v
    }

    /// FUN_00401750: the byte order mark said big endian.
    pub fn is_big_endian(&self) -> bool {
        (self.first[0] as u16 | ((self.first[1] as u16) << 8)) == 0xFFFE
    }
}

/// FUN_00403210's detection: feed up to 128 KB, asking for a verdict every 512 bytes.
pub fn detect(data: &[u8], u7_disabled: bool) -> i32 {
    let mut det = Detector::new(u7_disabled);
    let mut left: i32 = 0x20000;
    let mut r = 0;
    let mut pos = 0;
    let mut early = false;
    while pos < data.len() {
        det.feed(data[pos]);
        pos += 1;
        left -= 1;
        if left < 1 {
            break;
        }
        if (left & 0x1FF) == 0 {
            r = det.evaluate(false);
            if r != 0 {
                early = true;
                break;
            }
        }
    }
    let _ = (r, early);
    let mut v = det.evaluate(true);
    if v == 7 && det.is_big_endian() {
        v = 10;
    }
    v
}
