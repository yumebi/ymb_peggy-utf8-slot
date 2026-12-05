//! Peggy's own regular expression dialect (see the Peggy help "正規表現"), reimplemented to behave like the
//! original pgrep.exe.  Matching works on CP932 bytes (a double-byte character is one unit) and only has to answer
//! "does this line match?", so greedy/lazy only matter for backtracking order, not for the result.

use crate::cp::{self, char_at, is_lead, is_word_byte, FLAGS};
use crate::fuzzy::{self, Fuzzy};

pub const F_CASE: u32 = 0x01; // "C": case sensitive
pub const F_WORD: u32 = 0x10; // "W": whole word

#[derive(Debug, Clone)]
struct Class {
    ranges: Vec<(u16, u16)>, // (lo, hi); lo > hi means "character type hi" (a POSIX class)
    neg: bool,
}

#[derive(Debug, Clone)]
enum Node {
    Lit(u32),
    Any,
    Class(Class),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    Group(Box<Node>),
    Rep { n: Box<Node>, min: u32, max: u32, lazy: bool },
    Bol,
    Eol,
    WordBoundary(bool),
    WordStart,
    WordEnd,
    NoWordBefore,
    NoWordAfter,
    Look { n: Box<Node>, neg: bool },
}

pub struct Pattern {
    root: Node,
    case_sens: bool,
    anchored: bool,
    /// Bytes a match can start with (None when it cannot be told): lets the search skip impossible positions.
    first: Option<Box<[bool; 256]>>,
}

// ---- character classes --------------------------------------------------------------------------------------

const W: &[(u16, u16)] = &[(0x41, 0x5A), (0x61, 0x7A), (0x30, 0x39), (0x5F, 0x5F)];
const S: &[(u16, u16)] = &[(0x09, 0x0D), (0x20, 0x20), (0x8140, 0x8140)];
const D: &[(u16, u16)] = &[(0x30, 0x39)];
const Z: &[(u16, u16)] = &[(0x8140, 0xFCFC)];
const K: &[(u16, u16)] = &[(0x889F, 0xFCFC)];
const H: &[(u16, u16)] = &[(0x829F, 0x82F1), (0x815B, 0x815B)];
const J: &[(u16, u16)] = &[(0x8340, 0x8396), (0x815B, 0x815B)];
const Y: &[(u16, u16)] = &[(0x00A1, 0x00DF)];
// the explicit upper-case tables (used inside brackets: [\W])
const W_UP: &[(u16, u16)] = &[(0x00, 0x2F), (0x3A, 0x40), (0x5B, 0x5E), (0x60, 0x60), (0x7B, 0xFFFF)];
const S_UP: &[(u16, u16)] = &[(0x00, 0x08), (0x0E, 0x1F), (0x21, 0x813F), (0x8141, 0xFFFF)];
const D_UP: &[(u16, u16)] = &[(0x00, 0x2F), (0x3A, 0xFFFF)];
const Z_UP: &[(u16, u16)] = &[(0x00, 0x813F), (0xFCFD, 0xFFFF)];
const K_UP: &[(u16, u16)] = &[(0x00, 0x889E), (0xFCFD, 0xFFFF)];
const H_UP: &[(u16, u16)] = &[(0x00, 0x815A), (0x815C, 0x829E), (0x82F2, 0xFFFF)];
const J_UP: &[(u16, u16)] = &[(0x00, 0x815A), (0x815C, 0x833F), (0x8397, 0xFFFF)];
const Y_UP: &[(u16, u16)] = &[(0x00, 0xA0), (0xE0, 0xFFFF)];

fn shorthand(c: u8) -> Option<&'static [(u16, u16)]> {
    Some(match c {
        b'w' => W,
        b's' => S,
        b'd' => D,
        b'z' => Z,
        b'k' => K,
        b'h' => H,
        b'j' => J,
        b'y' => Y,
        b'W' => W_UP,
        b'S' => S_UP,
        b'D' => D_UP,
        b'Z' => Z_UP,
        b'K' => K_UP,
        b'H' => H_UP,
        b'J' => J_UP,
        b'Y' => Y_UP,
        _ => return None,
    })
}

/// The POSIX-style names accepted inside brackets, in the original's table order (including its three misspelt
/// negated names `[^:graph:]`, `[^:print:]`, `[^:punct:]`).  The value is a character-type index (see `ctype`) or a
/// range list.
enum Named {
    Type(u16),
    Ranges(&'static [(u16, u16)]),
}

const NAMED: &[(&str, Named)] = &[
    (":alnum:]", Named::Type(0)),
    (":alpha:]", Named::Type(1)),
    (":ascii:]", Named::Type(2)),
    (":blank:]", Named::Type(3)),
    (":cntrl:]", Named::Type(4)),
    (":digit:]", Named::Type(5)),
    (":graph:]", Named::Type(6)),
    (":lower:]", Named::Type(7)),
    (":print:]", Named::Type(8)),
    (":punct:]", Named::Type(9)),
    (":space:]", Named::Type(10)),
    (":upper:]", Named::Type(11)),
    (":xdigit:]", Named::Type(12)),
    (":^alnum:]", Named::Type(13)),
    (":^alpha:]", Named::Type(14)),
    (":^ascii:]", Named::Type(15)),
    (":^blank:]", Named::Type(16)),
    (":^cntrl:]", Named::Type(17)),
    (":^digit:]", Named::Type(18)),
    ("^:graph:]", Named::Type(19)),
    (":^lower:]", Named::Type(20)),
    ("^:print:]", Named::Type(21)),
    ("^:punct:]", Named::Type(22)),
    (":^space:]", Named::Type(23)),
    (":^upper:]", Named::Type(24)),
    (":^xdigit:]", Named::Type(25)),
    (":zenkaku:]", Named::Ranges(Z)),
    (":kanji:]", Named::Ranges(K)),
    (":hirakana:]", Named::Ranges(H)),
    (":katakana:]", Named::Ranges(J)),
    (":hankakukana:]", Named::Ranges(Y)),
    (":^zenkaku:]", Named::Ranges(Z_UP)),
    (":^kanji:]", Named::Ranges(K_UP)),
    (":^hirakana:]", Named::Ranges(H_UP)),
    (":^katakana:]", Named::Ranges(J_UP)),
    (":^hankakukana:]", Named::Ranges(Y_UP)),
];

fn mbc_alpha(c: u32) -> bool {
    matches!(c, 0x41..=0x5A | 0x61..=0x7A | 0xA6..=0xDF)
}
fn mbc_digit(c: u32) -> bool {
    matches!(c, 0x30..=0x39)
}
fn mbc_punct(c: u32) -> bool {
    matches!(c, 0x21..=0x2F | 0x3A..=0x40 | 0x5B..=0x60 | 0x7B..=0x7E | 0xA1..=0xA5)
}
fn mbc_graph(c: u32) -> bool {
    matches!(c, 0x21..=0x7E | 0xA1..=0xDF)
}
fn mbc_space(c: u32) -> bool {
    matches!(c, 0x09..=0x0D | 0x20)
}

/// The original's character-type test (single-byte characters only; the "^" types are true for everything else).
fn ctype(c: u32, idx: u16) -> bool {
    let sb = c < 0x100;
    match idx {
        0 => sb && (mbc_alpha(c) || mbc_digit(c)),
        1 => sb && mbc_alpha(c),
        2 => sb && c < 0x80,
        3 => c == 0x20 || c == 0x09,
        4 => sb && (c < 0x20 || c == 0x7F || c == 0x80),
        5 => sb && mbc_digit(c),
        6 => sb && mbc_graph(c),
        7 => sb && matches!(c, 0x61..=0x7A),
        8 => sb && (mbc_graph(c) || c == 0x20 || c == 0x09),
        9 => sb && mbc_punct(c),
        10 => sb && mbc_space(c),
        11 => sb && matches!(c, 0x41..=0x5A),
        12 => sb && matches!(c, 0x30..=0x39 | 0x41..=0x46 | 0x61..=0x66),
        13 => !(sb && (mbc_alpha(c) || mbc_digit(c))),
        14 => !(sb && mbc_alpha(c)),
        15 => !(sb && c < 0x80),
        16 => !(c == 0x20 || c == 0x09),
        17 => !(sb && (c < 0x20 || c == 0x7F || c == 0x80)),
        18 => !(sb && mbc_digit(c)),
        19 => !(sb && mbc_graph(c)),
        20 => !(sb && matches!(c, 0x61..=0x7A)),
        21 => !(sb && (mbc_graph(c) || c == 0x20 || c == 0x09)),
        22 => !(sb && mbc_punct(c)),
        23 => !(sb && mbc_space(c)),
        24 => !(sb && matches!(c, 0x41..=0x5A)),
        25 => !(sb && matches!(c, 0x30..=0x39 | 0x41..=0x46 | 0x61..=0x66)),
        _ => false,
    }
}

impl Class {
    fn in_ranges(&self, c: u32) -> bool {
        let c16 = c as u16;
        self.ranges.iter().any(|&(lo, hi)| (lo <= c16 && c16 <= hi && c <= 0xFFFF) || (hi < lo && ctype(c, hi)))
    }

    /// Membership as the original's matcher computes it, including its case folding of ASCII letters.
    fn matches(&self, c: u32, case_sens: bool) -> bool {
        if case_sens || c > 0xFF || FLAGS[c as usize] & 3 == 0 {
            return self.in_ranges(c) != self.neg;
        }
        let a = self.in_ranges(c);
        let b = self.in_ranges(c ^ 0x20);
        if self.neg {
            !a && !b
        } else {
            a || b
        }
    }
}

// ---- parser -------------------------------------------------------------------------------------------------

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
    items: u32,
    depth: u32,
    atoms: u32,
    anchored: bool,
    flags: u32,
    term: u32, // the character that ends this compile (0 at top level, ')' for a look-ahead body)
    fz: Option<&'a Fuzzy>,
}

type PResult<T> = Result<T, ()>;

impl<'a> Parser<'a> {
    fn peek_byte(&self) -> u8 {
        self.s.get(self.pos).copied().unwrap_or(0)
    }

    /// Next character; 0 at the end of the pattern (without advancing).
    fn next_char(&mut self) -> u32 {
        let b = self.peek_byte();
        self.pos += 1;
        if is_lead(b) && self.peek_byte() != 0 {
            let t = self.peek_byte();
            self.pos += 1;
            return ((b as u32) << 8) | t as u32;
        }
        if b == 0 {
            self.pos -= 1;
        }
        b as u32
    }

    /// The C-style escape after a backslash (`\t`, `\x61`, `\141`, ...).  Returns None at the end of the pattern.
    fn escape(&mut self) -> Option<u32> {
        let b = self.peek_byte();
        if b == 0 {
            return None;
        }
        self.pos += 1;
        match b {
            b'0'..=b'7' => {
                let mut v = (b - b'0') as u32;
                let mut n = 0;
                while n < 2 {
                    let d = self.peek_byte();
                    if !(b'0'..=b'7').contains(&d) {
                        break;
                    }
                    v = (v << 3) | (d - b'0') as u32;
                    self.pos += 1;
                    n += 1;
                }
                Some(v & 0xFF)
            }
            b'x' | b'X' => {
                let mut v = 0u32;
                let mut n = 0;
                loop {
                    let d = self.peek_byte();
                    let h = match d {
                        b'0'..=b'9' => d - b'0',
                        b'a'..=b'f' => d - b'a' + 10,
                        b'A'..=b'F' => d - b'A' + 10,
                        _ => break,
                    };
                    v = (v << 4) | h as u32;
                    self.pos += 1;
                    n += 1;
                    if n > 1 {
                        return Some(v);
                    }
                }
                Some(v)
            }
            b'a' => Some(7),
            b'b' => Some(8),
            b'e' => Some(0x1B),
            b'f' => Some(0x0C),
            b'n' => Some(0x0A),
            b'r' => Some(0x0D),
            b't' => Some(9),
            b'v' => Some(0x0B),
            _ => {
                if is_lead(b) && self.peek_byte() != 0 {
                    let t = self.peek_byte();
                    self.pos += 1;
                    Some(((b as u32) << 8) | t as u32)
                } else {
                    Some(b as u32)
                }
            }
        }
    }

    fn lit(&mut self, seq: &mut Vec<Node>, code: u32) {
        seq.push(Node::Lit(code));
        self.atoms += 1;
    }

    /// A literal character that may stand for a group of equivalent characters (fuzzy search).
    fn lit_fuzzy(&mut self, seq: &mut Vec<Node>, code: u32) {
        if let Some(f) = self.fz {
            let nb = self.peek_byte();
            let mut alts = None;
            if (0xDE..=0xDF).contains(&nb) && (0xB6..=0xCE).contains(&code) {
                // half-width kana followed by a voiced / semi-voiced mark counts as one character
                if let Some(a) = f.lookup((code << 8) | nb as u32) {
                    alts = Some(a);
                    self.pos += 1;
                }
            }
            if alts.is_none() {
                alts = f.lookup(code);
            }
            if let Some(a) = alts {
                seq.push(alternatives(a));
                self.atoms += 1;
                return;
            }
        }
        self.lit(seq, code);
    }

    fn parse(&mut self) -> PResult<Node> {
        let mut alts: Vec<Node> = Vec::new();
        let mut seq: Vec<Node> = Vec::new();
        let mut can_quant = false; // the last element of `seq` may take a quantifier
        loop {
            let code = self.next_char();
            if code == 0 || (code == self.term && (code != 0x29 || self.depth < 1)) {
                break;
            }
            self.items += 1;
            match code {
                0x24 /* $ */ => {
                    let nb = self.peek_byte() as u32;
                    if nb != self.term && nb != 0x7C && nb != 0x29 {
                        self.lit(&mut seq, code);
                        can_quant = true;
                    } else {
                        seq.push(Node::Eol);
                        self.atoms += 1;
                        can_quant = false;
                    }
                }
                0x5E /* ^ */ => {
                    if self.items == 1 {
                        self.anchored = true;
                        seq.push(Node::Bol);
                        self.atoms += 1;
                        can_quant = false;
                    } else {
                        self.lit(&mut seq, code);
                        can_quant = true;
                    }
                }
                0x28 /* ( */ => {
                    if self.peek_byte() == b'?' && matches!(self.s.get(self.pos + 1), Some(b'=') | Some(b'!')) {
                        let neg = self.s[self.pos + 1] == b'!';
                        self.pos += 2;
                        let mut sub = Parser { s: self.s, pos: self.pos, items: 0, depth: 0, atoms: 0, anchored: false, flags: self.flags & !0x1A, term: 0x29, fz: self.fz };
                        let n = sub.parse_top()?;
                        self.pos = sub.pos;
                        seq.push(Node::Look { n: Box::new(n), neg });
                        self.atoms += 1;
                        can_quant = false;
                    } else {
                        if self.depth * 2 + 2 > 0x3D {
                            return Err(());
                        }
                        let non_capturing = self.peek_byte() == b'?' && self.s.get(self.pos + 1) == Some(&b':');
                        if non_capturing {
                            self.pos += 2;
                        }
                        self.items = 0;
                        let d0 = self.depth;
                        self.depth += 1;
                        let inner = self.parse()?;
                        if self.depth != d0 {
                            return Err(()); // the pattern ended inside the group
                        }
                        seq.push(Node::Group(Box::new(inner)));
                        can_quant = true;
                    }
                }
                0x29 /* ) */ => {
                    // only reached when depth >= 1 (otherwise the terminator test above ends the pattern)
                    if self.depth >= 1 {
                        self.depth -= 1;
                        break_group(&mut alts, &mut seq);
                        return Ok(finish(alts));
                    }
                    return Err(());
                }
                0x2A | 0x2B | 0x3F | 0x7B /* * + ? { */ => {
                    if !can_quant {
                        return Err(());
                    }
                    let (min, max) = match code {
                        0x2A => (0, 0xFFFF),
                        0x2B => (1, 0xFFFF),
                        0x3F => (0, 1),
                        _ => self.braces()?,
                    };
                    let mut lazy = false;
                    if self.peek_byte() == b'?' {
                        self.pos += 1;
                        lazy = min != max;
                    }
                    let last = seq.pop().ok_or(())?;
                    seq.push(Node::Rep { n: Box::new(last), min, max, lazy });
                    can_quant = false;
                }
                0x2E /* . */ => {
                    seq.push(Node::Any);
                    self.atoms += 1;
                    can_quant = true;
                }
                0x5B /* [ */ => {
                    match self.bracket()? {
                        Some(n) => {
                            seq.push(n);
                            self.atoms += 1;
                            can_quant = true;
                        }
                        None => {} // "[]": consumed, nothing created (the previous atom stays quantifiable)
                    }
                }
                0x5C /* \ */ => {
                    let nb = self.peek_byte();
                    match nb {
                        b'b' | b'B' => {
                            self.pos += 1;
                            seq.push(Node::WordBoundary(nb == b'b'));
                            self.atoms += 1;
                            can_quant = false;
                        }
                        b'<' | b'>' => {
                            self.pos += 1;
                            seq.push(if nb == b'<' { Node::WordStart } else { Node::WordEnd });
                            self.atoms += 1;
                            can_quant = false;
                        }
                        b'i' => {
                            self.pos += 1;
                            let first = Class { ranges: vec![(0x41, 0x5A), (0x61, 0x7A), (0x5F, 0x5F)], neg: false };
                            let rest = Class { ranges: W.to_vec(), neg: false };
                            seq.push(Node::WordStart);
                            seq.push(Node::Class(first));
                            seq.push(Node::Rep { n: Box::new(Node::Class(rest)), min: 0, max: 0xFFFF, lazy: false });
                            seq.push(Node::WordEnd);
                            self.atoms += 1;
                            can_quant = false;
                        }
                        b'l' => {
                            self.pos += 1;
                            let first = Class { ranges: vec![(0x41, 0x5A), (0x61, 0x7A), (0x5F, 0x5F)], neg: false };
                            let rest = Class { ranges: W.to_vec(), neg: false };
                            let blank = Class { ranges: vec![(0x09, 0x09), (0x20, 0x20)], neg: false };
                            seq.push(Node::WordStart);
                            seq.push(Node::Class(first));
                            seq.push(Node::Rep { n: Box::new(Node::Class(rest)), min: 0, max: 0xFFFF, lazy: false });
                            seq.push(Node::Rep { n: Box::new(Node::Class(blank)), min: 0, max: 0xFFFF, lazy: false });
                            seq.push(Node::Lit(0x3A));
                            self.atoms += 1;
                            can_quant = false;
                        }
                        b'q' => {
                            self.pos += 1;
                            let notq = Class { ranges: vec![(0x22, 0x22), (0x5C, 0x5C)], neg: true };
                            seq.push(Node::Lit(0x22));
                            seq.push(Node::Rep { n: Box::new(Node::Class(notq.clone())), min: 0, max: 0xFFFF, lazy: false });
                            let inner = Node::Seq(vec![
                                Node::Lit(0x5C),
                                Node::Any,
                                Node::Rep { n: Box::new(Node::Class(notq)), min: 0, max: 0xFFFF, lazy: false },
                            ]);
                            seq.push(Node::Rep { n: Box::new(Node::Group(Box::new(inner))), min: 0, max: 0xFFFF, lazy: false });
                            seq.push(Node::Lit(0x22));
                            self.atoms += 1;
                            can_quant = false;
                        }
                        c if b"wsdzkhjy".contains(&c) => {
                            self.pos += 1;
                            seq.push(Node::Class(Class { ranges: shorthand(c).unwrap().to_vec(), neg: false }));
                            self.atoms += 1;
                            can_quant = true;
                        }
                        c if b"WSDZKHJY".contains(&c) => {
                            self.pos += 1;
                            seq.push(Node::Class(Class { ranges: shorthand(c.to_ascii_lowercase()).unwrap().to_vec(), neg: true }));
                            self.atoms += 1;
                            can_quant = true;
                        }
                        _ => {
                            let c = self.escape().ok_or(())?;
                            self.lit_fuzzy(&mut seq, c);
                            can_quant = true;
                        }
                    }
                }
                0x7C /* | */ => {
                    alts.push(Node::Seq(std::mem::take(&mut seq)));
                    self.items = 0;
                    can_quant = false;
                }
                _ => {
                    self.lit_fuzzy(&mut seq, code);
                    can_quant = true;
                }
            }
        }
        break_group(&mut alts, &mut seq);
        Ok(finish(alts))
    }

    /// A complete pattern (top level, or a look-ahead body that ends at `term`).
    fn parse_top(&mut self) -> PResult<Node> {
        let n = self.parse()?;
        if self.atoms == 0 {
            return Err(());
        }
        Ok(n)
    }

    /// `{m}`, `{m,}`, `{,n}`, `{m,n}` after the opening brace.
    fn braces(&mut self) -> PResult<(u32, u32)> {
        let mut seen: i64 = -1;
        let mut min: i64 = 0;
        let mut max: i64 = 0xFFFF;
        let digits = |p: &mut Self| -> Option<i64> {
            let start = p.pos;
            while p.peek_byte().is_ascii_digit() {
                p.pos += 1;
            }
            if p.pos == start {
                None
            } else {
                Some(std::str::from_utf8(&p.s[start..p.pos]).ok()?.parse::<i64>().unwrap_or(i64::MAX))
            }
        };
        if let Some(v) = digits(self) {
            seen = v;
            min = v;
            max = v;
        }
        if self.peek_byte() == b',' {
            self.pos += 1;
            max = 0xFFFF;
            if let Some(v) = digits(self) {
                seen = v;
                max = v;
            }
        }
        let close = self.peek_byte();
        self.pos += 1;
        if close == b'}' && min <= max && max < 0x10000 && max > 0 && seen > -1 {
            Ok((min as u32, max as u32))
        } else {
            Err(())
        }
    }

    /// Bracket expression after '['.  Ok(None) for "[]" (nothing is created).
    fn bracket(&mut self) -> PResult<Option<Node>> {
        let mut c = self.next_char();
        if c == 0 {
            return Err(());
        }
        if c == 0x5D {
            return Ok(None);
        }
        let mut neg = false;
        if c == 0x5E {
            c = self.next_char();
            if c == 0 {
                return Err(());
            }
            if c == 0x5D {
                return Ok(Some(Node::Any));
            }
            neg = true;
        }
        let mut ranges: Vec<(u16, u16)> = Vec::new();
        loop {
            if c == 0x5C && shorthand(self.peek_byte()).is_some() {
                let letter = self.peek_byte();
                ranges.extend_from_slice(shorthand(letter).unwrap());
                self.pos += 1;
                c = self.next_char();
            } else if c == 0x5B && self.named(&mut ranges) {
                c = self.next_char();
            } else {
                if c == 0x5C {
                    c = self.escape().ok_or(())?;
                }
                let lo = c;
                let mut n = self.next_char();
                if n == 0x2D {
                    let b = self.peek_byte();
                    if b != 0 && b != b']' {
                        let mut hi = self.next_char();
                        if hi == 0x5C {
                            hi = self.escape().ok_or(())?;
                        }
                        if (lo as u16) <= (hi as u16) {
                            n = self.next_char();
                            ranges.push((lo as u16, hi as u16));
                            c = n;
                            if c == 0 {
                                return Err(());
                            }
                            if c == 0x5D {
                                break;
                            }
                            continue;
                        }
                        return Err(());
                    }
                    // "a-]" : a single 'a', then '-' is processed as the next character
                    ranges.push((lo as u16, lo as u16));
                    c = n;
                    if c == 0x5D {
                        break;
                    }
                    continue;
                }
                if n == 0 {
                    return Err(());
                }
                ranges.push((lo as u16, lo as u16));
                c = n;
            }
            if c == 0 {
                return Err(());
            }
            if c == 0x5D {
                break;
            }
        }
        Ok(Some(Node::Class(Class { ranges, neg })))
    }

    /// `[:name:]` at the cursor (just after the '['): merges the class and advances to the closing ']' of it.
    fn named(&mut self, out: &mut Vec<(u16, u16)>) -> bool {
        if self.peek_byte() != b':' {
            return false; // the original only looks at names when a ':' follows the '['
        }
        let rest = &self.s[self.pos..];
        for (name, kind) in NAMED {
            if rest.starts_with(name.as_bytes()) {
                match kind {
                    Named::Type(t) => out.push((0xFFFF, *t)),
                    Named::Ranges(r) => out.extend_from_slice(r),
                }
                self.pos += name.len() - 1; // stop on the ']' that ends the name; the caller then reads the next character
                // the original lands on the closing ']' and skips it
                self.pos += 1;
                return true;
            }
        }
        false
    }
}

fn alternatives(alts: &[Vec<u8>]) -> Node {
    let branch = |t: &Vec<u8>| {
        let mut seq = Vec::new();
        let mut i = 0;
        while i < t.len() {
            let (c, l) = char_at(t, i);
            seq.push(Node::Lit(c));
            i += l;
        }
        Node::Seq(seq)
    };
    Node::Group(Box::new(Node::Alt(alts.iter().map(branch).collect())))
}

fn break_group(alts: &mut Vec<Node>, seq: &mut Vec<Node>) {
    alts.push(Node::Seq(std::mem::take(seq)));
}

fn finish(mut alts: Vec<Node>) -> Node {
    if alts.len() == 1 {
        alts.pop().unwrap()
    } else {
        Node::Alt(alts)
    }
}

// ---- compile entry points ---------------------------------------------------------------------------------------

/// Whether every alternative starts with '^' (or with a group that does).  Mirrors the original's program analysis.
fn first_is_bol(n: &Node) -> bool {
    match n {
        Node::Alt(v) => v.iter().all(first_is_bol),
        Node::Seq(v) => match v.first() {
            Some(Node::Bol) => true,
            Some(Node::Group(b)) => first_is_bol(b),
            Some(Node::Rep { n, .. }) => matches!(&**n, Node::Group(b) if first_is_bol(b)),
            _ => false,
        },
        Node::Group(b) => first_is_bol(b),
        Node::Bol => true,
        _ => false,
    }
}

fn wrap_word(body: Node, flags: u32) -> Node {
    if flags & F_WORD != 0 {
        Node::Seq(vec![Node::NoWordBefore, body, Node::NoWordAfter])
    } else {
        body
    }
}

/// Plain (non-regex) search text: every character is a literal.
pub fn compile_literal(pat: &[u8], flags: u32, iji: &[u8]) -> Pattern {
    let fz = fuzzy::build(flags, iji);
    let mut p = Parser { s: pat, pos: 0, items: 0, depth: 0, atoms: 0, anchored: false, flags, term: 0, fz: fz.as_ref() };
    let mut seq = Vec::new();
    loop {
        let c = p.next_char();
        if c == 0 {
            break;
        }
        p.lit_fuzzy(&mut seq, c);
    }
    Pattern::new(wrap_word(Node::Seq(seq), flags), flags & F_CASE != 0, false)
}

pub fn compile_regex(pat: &[u8], flags: u32, iji: &[u8]) -> Result<Pattern, ()> {
    let fz = fuzzy::build(flags, iji);
    let mut p = Parser { s: pat, pos: 0, items: 0, depth: 0, atoms: 0, anchored: false, flags, term: 0, fz: fz.as_ref() };
    let body = p.parse_top()?;
    // the original keeps the "only try position 0" shortcut only while the program really starts with '^'
    let anchored = p.anchored && first_is_bol(&body) && flags & F_WORD == 0;
    Ok(Pattern::new(wrap_word(body, flags), flags & F_CASE != 0, anchored))
}

// ---- matcher --------------------------------------------------------------------------------------------------

struct Ctx<'a> {
    buf: &'a [u8],
    case_sens: bool,
}

impl<'a> Ctx<'a> {
    fn word_before(&self, i: usize) -> bool {
        i > 0 && {
            let s = cp::prev_char_start(self.buf, i);
            is_word_byte(self.buf[s])
        }
    }

    fn word_at(&self, i: usize) -> bool {
        i < self.buf.len() && is_word_byte(self.buf[i])
    }

    fn lit(&self, code: u32, i: usize) -> Option<usize> {
        let buf = self.buf;
        if i >= buf.len() {
            return None;
        }
        if code > 0xFF {
            let (lead, trail) = ((code >> 8) as u8, code as u8);
            if buf[i] == lead && i + 1 < buf.len() && buf[i + 1] == trail {
                return Some(i + 2);
            }
            return None;
        }
        let p = code as u8;
        let t = buf[i];
        if t == p || (!self.case_sens && FLAGS[p as usize] & 3 != 0 && (p ^ 0x20) == t) {
            return Some(i + 1);
        }
        None
    }

    /// One step of a single-character node, returning the end position.
    fn step(&self, n: &Node, i: usize) -> Option<usize> {
        match n {
            Node::Lit(c) => self.lit(*c, i),
            Node::Any => {
                if i >= self.buf.len() {
                    return None;
                }
                let (c, l) = char_at(self.buf, i);
                if c == 0x0A || c == 0x0D {
                    None
                } else {
                    Some(i + l)
                }
            }
            Node::Class(cl) => {
                if i >= self.buf.len() {
                    return None;
                }
                let (c, l) = char_at(self.buf, i);
                if cl.matches(c, self.case_sens) {
                    Some(i + l)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn m(&self, n: &Node, i: usize, k: &dyn Fn(usize) -> bool) -> bool {
        match n {
            Node::Lit(_) | Node::Any | Node::Class(_) => match self.step(n, i) {
                Some(j) => k(j),
                None => false,
            },
            Node::Seq(v) => self.seq(v, 0, i, k),
            Node::Alt(v) => v.iter().any(|b| self.m(b, i, k)),
            Node::Group(b) => self.m(b, i, k),
            Node::Rep { n: inner, min, max, lazy } => self.rep(inner, *min, *max, *lazy, i, k),
            Node::Bol => (i == 0 || matches!(self.buf[i - 1], 0x0D | 0x0A)) && k(i),
            Node::Eol => (i == self.buf.len() || matches!(self.buf[i], 0x0D | 0x0A)) && k(i),
            Node::WordBoundary(want) => (self.word_before(i) != self.word_at(i)) == *want && k(i),
            Node::WordStart => self.word_at(i) && !self.word_before(i) && k(i),
            Node::WordEnd => !self.word_at(i) && self.word_before(i) && k(i),
            Node::NoWordBefore => !self.word_before(i) && k(i),
            Node::NoWordAfter => !self.word_at(i) && k(i),
            Node::Look { n: inner, neg } => {
                let found = self.m(inner, i, &|_| true);
                found != *neg && k(i)
            }
        }
    }

    fn seq(&self, v: &[Node], idx: usize, i: usize, k: &dyn Fn(usize) -> bool) -> bool {
        if idx == v.len() {
            return k(i);
        }
        self.m(&v[idx], i, &|j| self.seq(v, idx + 1, j, k))
    }

    fn rep(&self, n: &Node, min: u32, max: u32, lazy: bool, i: usize, k: &dyn Fn(usize) -> bool) -> bool {
        if matches!(n, Node::Lit(_) | Node::Any | Node::Class(_)) {
            // single-character body: collect the end positions once instead of recursing per repetition
            let mut ends: Vec<usize> = Vec::new();
            let mut p = i;
            let mut cnt = 0u32;
            while cnt < max {
                match self.step(n, p) {
                    Some(q) => {
                        p = q;
                        ends.push(q);
                        cnt += 1;
                    }
                    None => break,
                }
            }
            if (ends.len() as u32) < min {
                return false;
            }
            let at = |c: usize| if c == 0 { i } else { ends[c - 1] };
            if lazy {
                (min as usize..=ends.len()).any(|c| k(at(c)))
            } else {
                (min as usize..=ends.len()).rev().any(|c| k(at(c)))
            }
        } else {
            self.rep_gen(n, min, max, lazy, 0, i, k)
        }
    }

    fn rep_gen(&self, n: &Node, min: u32, max: u32, lazy: bool, count: u32, i: usize, k: &dyn Fn(usize) -> bool) -> bool {
        let more = |this: &Self| -> bool {
            count < max
                && this.m(n, i, &|j| {
                    if j == i && count >= min {
                        false // an empty repetition cannot make progress
                    } else {
                        this.rep_gen(n, min, max, lazy, count + 1, j, k)
                    }
                })
        };
        if lazy {
            (count >= min && k(i)) || more(self)
        } else {
            more(self) || (count >= min && k(i))
        }
    }
}

/// The set of bytes a match must start with.  Some(true): every match consumes a character starting with a byte of
/// the set; Some(false): the node can be empty (the caller continues with what follows); None: any character.
fn first_set(n: &Node, case_sens: bool, set: &mut [bool; 256]) -> Option<bool> {
    match n {
        Node::Lit(c) => {
            if *c > 0xFF {
                set[(*c >> 8) as usize] = true;
            } else {
                let b = *c as u8;
                set[b as usize] = true;
                if !case_sens && FLAGS[b as usize] & 3 != 0 {
                    set[(b ^ 0x20) as usize] = true;
                }
            }
            Some(true)
        }
        Node::Any | Node::Class(_) => None,
        Node::Seq(v) => {
            for e in v {
                match first_set(e, case_sens, set)? {
                    true => return Some(true),
                    false => {}
                }
            }
            Some(false)
        }
        Node::Alt(v) => {
            let mut all = true;
            for b in v {
                if !first_set(b, case_sens, set)? {
                    all = false;
                }
            }
            Some(all)
        }
        Node::Group(b) => first_set(b, case_sens, set),
        Node::Rep { n, min, .. } => {
            let r = first_set(n, case_sens, set)?;
            Some(r && *min >= 1)
        }
        _ => Some(false), // assertions and look-ahead consume nothing
    }
}

impl Pattern {
    fn new(root: Node, case_sens: bool, anchored: bool) -> Pattern {
        let mut set = [false; 256];
        let first = match first_set(&root, case_sens, &mut set) {
            Some(true) if !anchored => Some(Box::new(set)),
            _ => None,
        };
        Pattern { root, case_sens, anchored, first }
    }

    /// Does the buffer (a line including its CR/LF terminator) contain a match?
    pub fn is_match(&self, buf: &[u8]) -> bool {
        let ctx = Ctx { buf, case_sens: self.case_sens };
        if self.anchored {
            return ctx.m(&self.root, 0, &|_| true);
        }
        let len = buf.len();
        let mut i = 0;
        loop {
            if let Some(f) = &self.first {
                while i < len {
                    let b = buf[i];
                    if f[b as usize] {
                        break;
                    }
                    i += if is_lead(b) && i + 1 < len { 2 } else { 1 };
                }
                if i >= len {
                    return false;
                }
            }
            if ctx.m(&self.root, i, &|_| true) {
                return true;
            }
            if i >= len {
                return false;
            }
            i += char_at(buf, i).1;
        }
    }
}
