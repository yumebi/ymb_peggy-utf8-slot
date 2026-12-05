//! "あいまい検索" (fuzzy search): the original treats characters as the same when their entries in a table agree
//! after the attribute bits selected by the `F` option are cleared (width, hiragana/katakana, case, ...).  The table
//! is extracted from the user's own pgrep.exe (see build.rs); without it this module does nothing.

use std::collections::HashMap;

#[cfg(has_fuzzy)]
static TABLE: &[u8] = include_bytes!("../fuzzy_table.bin");
#[cfg(not(has_fuzzy))]
static TABLE: &[u8] = &[];

/// Bits 16..24 of the option flags.
pub const FUZZY_MASK: u32 = 0x01FF_0000;

pub struct Fuzzy {
    classes: Vec<Vec<Vec<u8>>>,
    by_code: HashMap<u32, usize>,
    /// the user's dictionary (option bit 24): consulted before the table
    dict: Option<std::sync::Arc<HashMap<u32, Vec<Vec<u8>>>>>,
}

/// Bit 24: use the dictionary file named by `IJI`.
pub const DICT_BIT: u32 = 0x0100_0000;

/// The dictionary is read once, the first time it is needed, with the file name `IJI` had then.
static DICT: std::sync::OnceLock<Option<std::sync::Arc<HashMap<u32, Vec<Vec<u8>>>>>> = std::sync::OnceLock::new();

/// One line per group: 2 to 16 double-byte characters in a row; every character of the line stands for all of them.
fn load_dict(path: &[u8]) -> Option<HashMap<u32, Vec<Vec<u8>>>> {
    // a name made of white space only means "no dictionary"
    if path.iter().all(|b| matches!(b, b' ' | b'\t' | 0x0A..=0x0D)) {
        return None;
    }
    let data = crate::search::open_path(path)?;
    // text mode: CRLF reads as LF; lines are read in pieces of at most 254 bytes
    let mut norm = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if data[i] == b'\r' && data.get(i + 1) == Some(&b'\n') {
            i += 1;
            continue;
        }
        norm.push(data[i]);
        i += 1;
    }
    let mut map: HashMap<u32, Vec<Vec<u8>>> = HashMap::new();
    for raw in norm.split_inclusive(|&b| b == b'\n') {
        for piece in raw.chunks(254) {
            let mut p = 0;
            while p < piece.len() && matches!(piece[p], b' ' | b'\t' | b'\r' | b'\n' | 0x0C) {
                p += 1;
            }
            let mut chars: Vec<Vec<u8>> = Vec::new();
            while chars.len() < 16 && p + 1 < piece.len() && crate::cp::is_lead(piece[p]) && piece[p + 1] >= 0x21 {
                chars.push(piece[p..p + 2].to_vec());
                p += 2;
            }
            if chars.len() >= 2 {
                for c in &chars {
                    map.insert(((c[0] as u32) << 8) | c[1] as u32, chars.clone());
                }
            }
        }
    }
    if map.is_empty() {
        None
    } else {
        Some(map)
    }
}

/// The character code the original keys its map with: the single byte, or lead << 8 | second byte.
fn code_of(text: &[u8]) -> u32 {
    match text.len() {
        0 => 0,
        1 => text[0] as u32,
        _ => ((text[0] as u32) << 8) | text[1] as u32,
    }
}

/// Builds the classes for the selected attribute bits (None when no bit is selected or there is nothing to apply).
/// `iji` is the argument of the last IJI command: the dictionary file.
pub fn build(flags: u32, iji: &[u8]) -> Option<Fuzzy> {
    let mask = flags & FUZZY_MASK;
    if mask == 0 {
        return None;
    }
    let dict = if mask & DICT_BIT != 0 { DICT.get_or_init(|| load_dict(iji).map(std::sync::Arc::new)).clone() } else { None };
    let mut f = Fuzzy { classes: Vec::new(), by_code: HashMap::new(), dict };
    if mask & 0x00FF_0000 == 0 || TABLE.len() < 8 || &TABLE[..4] != b"FZY1" {
        return if f.dict.is_some() { Some(f) } else { None };
    }
    let n = u32::from_le_bytes(TABLE[4..8].try_into().ok()?) as usize;
    let mut p = 8usize;
    let mut groups: HashMap<u32, Vec<Vec<u8>>> = HashMap::new();
    for _ in 0..n {
        let len = *TABLE.get(p)? as usize;
        let text = TABLE.get(p + 1..p + 1 + len)?.to_vec();
        let key = u32::from_le_bytes(TABLE.get(p + 1 + len..p + 5 + len)?.try_into().ok()?);
        p += 5 + len;
        groups.entry(key & !mask).or_default().push(text);
    }
    for (_, members) in groups {
        if members.len() < 2 {
            continue;
        }
        let idx = f.classes.len();
        for m in &members {
            f.by_code.insert(code_of(m), idx);
        }
        f.classes.push(members);
    }
    Some(f)
}

impl Fuzzy {
    /// The alternatives (each one or two characters as CP932 bytes) for a character code.
    pub fn lookup(&self, code: u32) -> Option<&Vec<Vec<u8>>> {
        if let Some(d) = &self.dict {
            if let Some(a) = d.get(&code) {
                return Some(a);
            }
        }
        self.by_code.get(&code).map(|&i| &self.classes[i])
    }
}
