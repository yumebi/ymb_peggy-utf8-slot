//! CP932 (Windows-31J) helpers.  Peggy's search tool works on CP932 bytes: a line is a byte string in which a
//! double-byte character is a lead byte (81-9F, E0-FC) followed by a trail byte.

use windows_sys::Win32::Globalization::{MultiByteToWideChar, WideCharToMultiByte};

pub const CP932: u32 = 932;

#[inline]
pub fn is_lead(b: u8) -> bool {
    matches!(b, 0x81..=0x9F | 0xE0..=0xFC)
}

/// The character starting at `i`: its code (lead << 8 | trail, or the single byte) and its length in bytes.
/// A lead byte at the very end of the buffer is a single byte, as in the original.
#[inline]
pub fn char_at(buf: &[u8], i: usize) -> (u32, usize) {
    let b = buf[i];
    if is_lead(b) && i + 1 < buf.len() {
        (((b as u32) << 8) | buf[i + 1] as u32, 2)
    } else {
        (b as u32, 1)
    }
}

/// Start of the character that ends right before `i` (`i` > 0).  CP932 trail bytes overlap the lead range, so
/// the boundary is found by walking forward from a byte that can never be a trail byte.
pub fn prev_char_start(buf: &[u8], i: usize) -> usize {
    debug_assert!(i > 0 && i <= buf.len());
    let mut s = i - 1;
    while s > 0 {
        let b = buf[s - 1];
        if b < 0x40 || b == 0x7F {
            break;
        }
        s -= 1;
    }
    // `s` is a character boundary (start of buffer, or just after a byte that cannot be a trail byte)
    let mut p = s;
    let mut last = s;
    while p < i {
        last = p;
        p += if is_lead(buf[p]) && p + 1 < buf.len() { 2 } else { 1 };
    }
    last
}

/// UTF-16 -> CP932.  With slots (the default) a character CP932 lacks becomes its slot code; with PGREP_NO_SLOTS it is
/// the original's behaviour: WideCharToMultiByte with the default flags (best fit allowed), '?' for the rest.
pub fn wide_to_cp932(w: &[u16]) -> (Vec<u8>, bool) {
    if w.is_empty() {
        return (Vec::new(), false);
    }
    if crate::slots::enabled() {
        return (crate::slots::wide_to_ansi(w), false);
    }
    unsafe {
        let mut used: i32 = 0;
        let n = WideCharToMultiByte(CP932, 0, w.as_ptr(), w.len() as i32, std::ptr::null_mut(), 0, std::ptr::null(), &mut used);
        if n <= 0 {
            return (Vec::new(), false);
        }
        let mut out = vec![0u8; n as usize];
        used = 0;
        WideCharToMultiByte(CP932, 0, w.as_ptr(), w.len() as i32, out.as_mut_ptr(), n, std::ptr::null(), &mut used);
        (out, used != 0)
    }
}

/// CP932 -> UTF-16 (for opening files whose names arrive as CP932 bytes).
pub fn cp932_to_wide(b: &[u8]) -> Vec<u16> {
    if b.is_empty() {
        return Vec::new();
    }
    if crate::slots::enabled() {
        return crate::slots::ansi_to_wide(b);
    }
    unsafe {
        let n = MultiByteToWideChar(CP932, 0, b.as_ptr(), b.len() as i32, std::ptr::null_mut(), 0);
        if n <= 0 {
            return Vec::new();
        }
        let mut out = vec![0u16; n as usize];
        MultiByteToWideChar(CP932, 0, b.as_ptr(), b.len() as i32, out.as_mut_ptr(), n);
        out
    }
}

/// The 256-entry character flag table of the original (copied from its data): bit 0 upper, bit 1 lower, bit 2 blank,
/// bit 3 digit, bit 4 hex digit, bit 5 underscore; the remaining bits are not used by the search.
pub const fn flag_table() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        let c = i as u8;
        t[i] = match c {
            b'A'..=b'F' => 0x11,
            b'G'..=b'Z' => 0x01,
            b'a'..=b'f' => 0x12,
            b'g'..=b'z' => 0x02,
            b'0'..=b'9' => 0x08,
            b'_' => 0x20,
            b'\t' | b' ' => 0x04,
            0x0A..=0x0D => 0x80,
            b'"' | b'#' | b'\'' | b'.' | b'/' | b'<' => 0x40,
            _ => 0,
        };
        i += 1;
    }
    t
}

pub static FLAGS: [u8; 256] = flag_table();

/// Word character as far as `\b \< \>` and the whole-word option are concerned (bits upper|lower|digit|underscore).
#[inline]
pub fn is_word_byte(b: u8) -> bool {
    FLAGS[b as usize] & 0x2B != 0
}
