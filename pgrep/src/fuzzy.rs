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
}

/// The character code the original keys its map with: the single byte, or lead << 8 | second byte.
fn code_of(text: &[u8]) -> u32 {
    match text.len() {
        0 => 0,
        1 => text[0] as u32,
        _ => ((text[0] as u32) << 8) | text[1] as u32,
    }
}

/// Builds the classes for the selected attribute bits (None when no bit is selected or there is no table).
pub fn build(flags: u32) -> Option<Fuzzy> {
    let mask = flags & FUZZY_MASK;
    if mask == 0 || TABLE.len() < 8 || &TABLE[..4] != b"FZY1" {
        return None;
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
    let mut f = Fuzzy { classes: Vec::new(), by_code: HashMap::new() };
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
        self.by_code.get(&code).map(|&i| &self.classes[i])
    }
}
