//! The "slot" scheme of utf8slot.dll: a character CP932 cannot hold is stood for by an unused two-byte code of CP932
//! (the "slot").  The assignment is shared with Peggy through `%APPDATA%\PeggyUtf8Slot\slots.dat`, so what pgrep prints
//! means the same thing to Peggy, and patterns and file names Peggy sends can be turned back into real characters.
//!
//! The rules are the DLL's (src/slot.c): slots are the undefined (or private-use) cells of CP932, those with lead byte
//! F0-F9 first; a character is native when WideCharToMultiByte (no best fit) maps it to a non-slot code; records of
//! (code point, slot pair) are appended to the file and merged from other processes before a new slot is taken.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Globalization::{MultiByteToWideChar, WideCharToMultiByte};

const MAXSLOT: usize = 4096;
const TAG: u16 = 0x5A5A;
const WC_NO_BEST_FIT_CHARS: u32 = 0x400;
const MB_ERR_INVALID_CHARS: u32 = 8;
const NONE: u32 = 0xFF00_0000;

struct Table {
    pair: Vec<u16>,        // slot index -> pair
    cp: Vec<u32>,          // slot index -> code point (0 = free)
    pair2slot: Vec<i16>,   // pair -> slot index
    touched: Vec<bool>,
    hash: HashMap<u32, usize>,
    alloc: usize,
    evict: usize,
    path: Option<std::path::PathBuf>,
    off: u64,
}

static TABLE: OnceLock<Mutex<Table>> = OnceLock::new();
static ENABLED: OnceLock<bool> = OnceLock::new();
/// BMP character -> native CP932 code (cached): 0 unknown, NONE not representable, 0x01000000|b single byte, 0x02000000|pair
static NATIVE: [AtomicU32; 65536] = [const { AtomicU32::new(0) }; 65536];

/// Slots are used unless PGREP_NO_SLOTS is set (then the output is exactly the original's: '?' for what CP932 lacks).
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("PGREP_NO_SLOTS").is_none())
}

fn is_lead(b: u8) -> bool {
    matches!(b, 0x81..=0x9F | 0xE0..=0xFC)
}

fn table() -> &'static Mutex<Table> {
    TABLE.get_or_init(|| Mutex::new(Table::new()))
}

impl Table {
    fn new() -> Table {
        let mut t = Table {
            pair: Vec::new(),
            cp: Vec::new(),
            pair2slot: vec![-1; 65536],
            touched: Vec::new(),
            hash: HashMap::new(),
            alloc: 0,
            evict: 0,
            path: None,
            off: 0,
        };
        for pass in 0..2 {
            for l in 0x81u32..=0xFC {
                if !is_lead(l as u8) || (pass == 0) != (0xF0..=0xF9).contains(&l) {
                    continue;
                }
                for tr in 0x40u32..=0xFC {
                    if tr == 0x7F {
                        continue;
                    }
                    let b = [l as u8, tr as u8];
                    let mut w = [0u16; 2];
                    let n = unsafe { MultiByteToWideChar(932, MB_ERR_INVALID_CHARS, b.as_ptr(), 2, w.as_mut_ptr(), 2) };
                    let free = n == 0 || (n == 1 && (0xE000..=0xF8FF).contains(&w[0]));
                    if free && t.pair.len() < MAXSLOT {
                        t.pair2slot[((l << 8) | tr) as usize] = t.pair.len() as i16;
                        t.pair.push(((l << 8) | tr) as u16);
                    }
                }
            }
        }
        t.cp = vec![0; t.pair.len()];
        t.touched = vec![false; t.pair.len()];
        t.path = persist_path();
        t.reload(false);
        t
    }

    fn assign(&mut self, cp: u32, s: usize) {
        let old = self.cp[s];
        if old != 0 {
            self.hash.remove(&old);
        }
        self.cp[s] = cp;
        self.hash.insert(cp, s);
    }

    /// Reads what other processes appended since the last look.  `merge`: never take a slot this process has used.
    fn reload(&mut self, merge: bool) {
        let Some(path) = self.path.clone() else { return };
        let Ok(data) = std::fs::read(&path) else { return };
        if (data.len() as u64) < self.off {
            self.off = 0;
        }
        let start = (self.off as usize) / 8 * 8;
        for rec in data[start..].chunks_exact(8) {
            let cp = u32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]);
            let pair = u16::from_le_bytes([rec[4], rec[5]]);
            let tag = u16::from_le_bytes([rec[6], rec[7]]);
            if tag != TAG || cp < 0x80 || cp > 0x10FFFF {
                continue;
            }
            let s = self.pair2slot[pair as usize];
            if s < 0 {
                continue;
            }
            let s = s as usize;
            if merge && self.touched[s] && self.cp[s] != cp {
                continue;
            }
            match self.hash.get(&cp).copied() {
                Some(o) if o == s => continue,
                Some(o) => {
                    if merge && self.touched[o] {
                        continue;
                    }
                    self.hash.remove(&cp);
                    self.cp[o] = 0;
                }
                None => {}
            }
            self.assign(cp, s);
        }
        self.off = (start + (data.len() - start) / 8 * 8) as u64;
    }

    fn slot_for(&mut self, cp: u32) -> Option<usize> {
        if let Some(&s) = self.hash.get(&cp) {
            self.touched[s] = true;
            return Some(s);
        }
        self.reload(true);
        if let Some(&s) = self.hash.get(&cp) {
            self.touched[s] = true;
            return Some(s);
        }
        while self.alloc < self.cp.len() && self.cp[self.alloc] != 0 {
            self.alloc += 1;
        }
        let s = if self.alloc < self.cp.len() {
            self.alloc
        } else {
            while self.evict < self.cp.len() && self.touched[self.evict] {
                self.evict += 1;
            }
            if self.evict >= self.cp.len() {
                return None;
            }
            self.evict
        };
        self.assign(cp, s);
        self.touched[s] = true;
        if let Some(p) = &self.path {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                let mut rec = [0u8; 8];
                rec[..4].copy_from_slice(&cp.to_le_bytes());
                rec[4..6].copy_from_slice(&self.pair[s].to_le_bytes());
                rec[6..8].copy_from_slice(&TAG.to_le_bytes());
                let _ = f.write_all(&rec);
                if let Ok(m) = f.metadata() {
                    self.off = m.len();
                }
            }
        }
        Some(s)
    }
}

fn persist_path() -> Option<std::path::PathBuf> {
    if std::env::var("SLOT_PERSIST").map_or(false, |v| v.starts_with('0')) {
        return None;
    }
    if let Some(p) = std::env::var_os("SLOT_PERSIST_FILE") {
        return Some(p.into());
    }
    let appdata = std::env::var_os("APPDATA")?;
    let dir = std::path::Path::new(&appdata).join("PeggyUtf8Slot");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("slots.dat"))
}

/// The CP932 code of a BMP character when it has a real one (cached).
fn native(c: u16) -> u32 {
    let cached = NATIVE[c as usize].load(Ordering::Relaxed);
    if cached != 0 {
        return cached;
    }
    let mut buf = [0u8; 4];
    let mut used: i32 = 0;
    let n = unsafe { WideCharToMultiByte(932, WC_NO_BEST_FIT_CHARS, &c, 1, buf.as_mut_ptr(), 4, std::ptr::null(), &mut used) };
    let v = if n == 1 && used == 0 {
        0x0100_0000 | buf[0] as u32
    } else if n == 2 && used == 0 {
        let pair = ((buf[0] as usize) << 8) | buf[1] as usize;
        if table().lock().unwrap().pair2slot[pair] >= 0 {
            NONE
        } else {
            0x0200_0000 | pair as u32
        }
    } else {
        NONE
    };
    NATIVE[c as usize].store(v, Ordering::Relaxed);
    v
}

/// UTF-16 -> CP932 bytes, slots for what CP932 cannot hold ('?' when the table is full).
pub fn wide_to_ansi(w: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(w.len() * 2);
    let mut i = 0;
    while i < w.len() {
        let u = w[i];
        i += 1;
        if u < 0x80 {
            out.push(u as u8);
            continue;
        }
        let mut cp = u as u32;
        let mut surrogate = false;
        if (0xD800..0xDC00).contains(&u) && i < w.len() && (0xDC00..0xE000).contains(&w[i]) {
            cp = 0x10000 + (((u as u32) - 0xD800) << 10) + (w[i] as u32 - 0xDC00);
            i += 1;
            surrogate = true;
        }
        let r = if surrogate { NONE } else { native(u) };
        match r >> 24 {
            1 => out.push(r as u8),
            2 => {
                out.push((r >> 8) as u8);
                out.push(r as u8);
            }
            _ => {
                let mut t = table().lock().unwrap();
                match t.slot_for(cp) {
                    Some(s) => {
                        let p = t.pair[s];
                        out.push((p >> 8) as u8);
                        out.push(p as u8);
                    }
                    None => out.push(b'?'),
                }
            }
        }
    }
    out
}

/// CP932 bytes (with slot pairs) -> UTF-16: slot pairs become the characters they stand for.
pub fn ansi_to_wide(b: &[u8]) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::with_capacity(b.len());
    let t = table().lock().unwrap();
    let mut i = 0;
    let mut seg = 0;
    let flush = |out: &mut Vec<u16>, s: &[u8]| {
        if s.is_empty() {
            return;
        }
        let n = unsafe { MultiByteToWideChar(932, 0, s.as_ptr(), s.len() as i32, std::ptr::null_mut(), 0) };
        if n > 0 {
            let at = out.len();
            out.resize(at + n as usize, 0);
            unsafe { MultiByteToWideChar(932, 0, s.as_ptr(), s.len() as i32, out[at..].as_mut_ptr(), n) };
        }
    };
    while i < b.len() {
        if is_lead(b[i]) && i + 1 < b.len() {
            let s = t.pair2slot[((b[i] as usize) << 8) | b[i + 1] as usize];
            if s >= 0 && t.cp[s as usize] != 0 {
                flush(&mut out, &b[seg..i]);
                let cp = t.cp[s as usize];
                if cp >= 0x10000 {
                    let c = cp - 0x10000;
                    out.push((0xD800 + (c >> 10)) as u16);
                    out.push((0xDC00 + (c & 0x3FF)) as u16);
                } else {
                    out.push(cp as u16);
                }
                i += 2;
                seg = i;
                continue;
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    flush(&mut out, &b[seg..]);
    out
}
