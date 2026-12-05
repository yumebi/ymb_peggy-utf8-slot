//! Searching one file, and running many files (and big files in pieces) in parallel with the output kept in order.
//!
//! The semantics are those of the original (line splitting, what is matched, what is printed); the code only avoids
//! copying where the result is provably the same: a line that is plain ASCII is searched in place.

use crate::cp;
use crate::readers::{self, Line, Reader, Src};
use crate::regex::Pattern;
use memchr::{memchr, memchr2};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Longest line the raw-byte reader keeps (longer lines are cut).
const LINE_CAP: usize = 65000;
/// Raw bytes the EUC reader keeps per line.
const EUC_CAP: usize = 0x1FBD0;
/// Files at least this big are split into pieces searched on several threads.
const SPLIT_MIN: usize = 4 << 20;
/// Stack of a worker thread (deep patterns on long lines recurse).
pub const STACK: usize = 256 << 20;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Raw,
    Euc,
    Jis,
    Utf8,
    Utf16Le,
    Utf16Be,
    Utf7,
    Auto,
}

pub struct Job {
    pub path: Vec<u8>,
    pub kind: Kind,
    pub pat: Option<Arc<Pattern>>,
    pub u7_disabled: bool,
}

/// A matching line: its number within the piece searched, and the text to print.
struct Hit {
    line: usize,
    text: Vec<u8>,
}

fn cstr(b: &[u8]) -> &[u8] {
    match memchr(0, b) {
        Some(p) => &b[..p],
        None => b,
    }
}

pub fn open_path(path: &[u8]) -> Option<Vec<u8>> {
    use std::os::windows::ffi::OsStringExt;
    let w = cp::cp932_to_wide(path);
    std::fs::read(std::ffi::OsString::from_wide(&w)).ok()
}

/// A file's bytes: read into memory, or (for big files) mapped, so a multi-gigabyte file does not have to fit in RAM.
pub enum Data {
    Mem(Vec<u8>),
    Map(memmap2::Mmap),
}

impl std::ops::Deref for Data {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Data::Mem(v) => v,
            Data::Map(m) => m,
        }
    }
}

/// Files at least this big are mapped instead of read.
const MMAP_MIN: u64 = 128 << 20;

pub fn open_data(path: &[u8]) -> Option<Data> {
    use std::os::windows::ffi::OsStringExt;
    let w = cp::cp932_to_wide(path);
    let os = std::ffi::OsString::from_wide(&w);
    let file = std::fs::File::open(&os).ok()?;
    let len = file.metadata().ok()?.len();
    if len >= MMAP_MIN {
        // SAFETY: the file is only read; if another process truncates it during the search the read faults, as a
        // streaming reader would simply stop early - big files that are being rewritten are not a supported case
        if let Ok(m) = unsafe { memmap2::Mmap::map(&file) } {
            return Some(Data::Map(m));
        }
    }
    drop(file);
    std::fs::read(&os).ok().map(Data::Mem)
}

pub fn missing_message(path: &[u8]) -> Vec<u8> {
    let mut v = cp::wide_to_cp932(&"ファイルが開けません: ".encode_utf16().collect::<Vec<u16>>()).0;
    v.extend_from_slice(path);
    v.extend_from_slice(b"\r\n");
    v
}

fn format_hits(out: &mut Vec<u8>, path: &[u8], base: usize, hits: &[Hit]) {
    for h in hits {
        out.extend_from_slice(path);
        out.push(b':');
        out.extend_from_slice((base + h.line).to_string().as_bytes());
        out.extend_from_slice(b": ");
        out.extend_from_slice(&h.text);
        out.extend_from_slice(b"\r\n");
    }
}

// ---- line extraction ----------------------------------------------------------------------------------------------

/// The next line of `rest` as the raw readers cut it: (content+terminator length, terminator length of the type).
/// Returns None for the empty remainder.
#[inline]
fn raw_line(rest: &[u8]) -> (usize, usize) {
    match memchr2(b'\r', b'\n', rest) {
        None => (rest.len(), 0),
        Some(k) => {
            if rest[k] == b'\n' {
                (k + 1, 1)
            } else if rest.get(k + 1) == Some(&b'\n') {
                (k + 2, 2)
            } else {
                (k + 1, 1)
            }
        }
    }
}

/// A raw line longer than the 65000-byte buffer: the original keeps the first 65000 bytes and may lose the LF of a CRLF.
fn raw_line_capped(rest: &[u8]) -> (Vec<u8>, usize, usize) {
    let mut line: Vec<u8> = Vec::new();
    let mut term = 0usize;
    let mut pos = 0usize;
    while pos < rest.len() {
        let c = rest[pos];
        pos += 1;
        if line.len() < LINE_CAP {
            line.push(c);
        }
        if c == b'\r' {
            term = 1;
            if pos < rest.len() && rest[pos] == b'\n' {
                pos += 1;
                if line.len() < LINE_CAP {
                    line.push(b'\n');
                    term = 2;
                }
            }
            break;
        }
        if c == b'\n' {
            term = 1;
            break;
        }
    }
    (line, term, pos)
}

/// Shift_JIS / ASCII / binary (original `FUN_00402fe0`).  `last`: this piece ends the file, so the final empty
/// "line" the original also matches is processed too.
fn scan_raw(pat: &Pattern, data: &[u8], last: bool, hits: &mut Vec<Hit>) -> usize {
    let mut pos = 0usize;
    let mut lineno = 0usize;
    loop {
        if pos >= data.len() {
            if last {
                lineno += 1;
                if pat.is_match(&[]) {
                    hits.push(Hit { line: lineno, text: Vec::new() });
                }
            }
            return lineno;
        }
        let rest = &data[pos..];
        let (n, term) = raw_line(rest);
        lineno += 1;
        if n <= LINE_CAP {
            let line = &rest[..n];
            if pat.is_match(line) {
                hits.push(Hit { line: lineno, text: cstr(&line[..n - term]).to_vec() });
            }
            pos += n;
        } else {
            let (line, term, used) = raw_line_capped(rest);
            if pat.is_match(&line) {
                let end = line.len().saturating_sub(term);
                hits.push(Hit { line: lineno, text: cstr(&line[..end]).to_vec() });
            }
            pos += used;
        }
    }
}

/// The readers' loop (original `FUN_00403330`) for UTF-8 and EUC-JP.  Lines that are plain ASCII are searched in place;
/// anything else goes through the faithful byte-level reader.
fn scan_reader(pat: &Pattern, data: &[u8], kind: Kind, last: bool, hits: &mut Vec<Hit>) -> usize {
    let mut pos = 0usize;
    let mut lineno = 0usize;
    let mut buf: Vec<u8> = Vec::new();
    // what the reader keeps of one line: raw bytes for EUC-JP, 65536 units for UTF-8
    let cap = if kind == Kind::Euc { EUC_CAP } else { 0x10000 };
    loop {
        if pos >= data.len() {
            if last {
                lineno += 1;
                if pat.is_match(&[]) {
                    hits.push(Hit { line: lineno, text: Vec::new() });
                }
            }
            return lineno;
        }
        let rest = &data[pos..];
        let (n, term) = raw_line(rest);
        lineno += 1;
        let content = &rest[..n - term];
        if content.len() <= cap && content.is_ascii() {
            // the buffer the original builds is the line followed by its terminator: the same bytes as in the file
            let line = &rest[..n];
            if pat.is_match(line) {
                let text = if term == 0 { line.to_vec() } else { cstr(content).to_vec() };
                hits.push(Hit { line: lineno, text });
            }
            pos += n;
        } else {
            let (Line { bytes, term }, used) = match kind {
                Kind::Euc => {
                    let mut rd = readers::Euc { src: Src::new(&data[pos..]) };
                    let l = rd.next_line();
                    (l, rd.src.consumed())
                }
                _ => {
                    let mut rd = readers::Utf8 { src: Src::new(&data[pos..]) };
                    let l = rd.next_line();
                    (l, rd.src.consumed())
                }
            };
            pos += used;
            buf.clear();
            buf.extend_from_slice(&bytes);
            match term {
                1 => buf.push(b'\r'),
                2 => buf.push(b'\n'),
                3 => buf.extend_from_slice(b"\r\n"),
                _ => {}
            }
            if pat.is_match(&buf) {
                let text = if term == 0 {
                    buf.clone()
                } else {
                    let cut = [0usize, 1, 1, 2][term as usize];
                    cstr(&buf[..buf.len() - cut]).to_vec()
                };
                hits.push(Hit { line: lineno, text });
            }
        }
    }
}

/// Any reader, line by line (UTF-16, UTF-7, JIS).
fn scan_generic(pat: &Pattern, reader: &mut dyn Reader, hits: &mut Vec<Hit>) {
    let mut lineno = 0usize;
    loop {
        let Line { bytes, term } = reader.next_line();
        let mut buf = bytes;
        match term {
            1 => buf.push(b'\r'),
            2 => buf.push(b'\n'),
            3 => buf.extend_from_slice(b"\r\n"),
            _ => {}
        }
        lineno += 1;
        let size = buf.len();
        if pat.is_match(&buf) {
            let text = if term == 0 {
                buf
            } else {
                let cut = [0usize, 1, 1, 2][term as usize];
                cstr(&buf[..size - cut]).to_vec()
            };
            hits.push(Hit { line: lineno, text });
        }
        if size == 0 {
            return;
        }
    }
}

// ---- splitting a big file -------------------------------------------------------------------------------------------

/// Piece boundaries: each piece (but the last) ends right after an LF, so a line never spans two pieces.  For UTF-8 an LF
/// preceded by a non-ASCII byte is skipped as a boundary because an unfinished multi-byte sequence would swallow it.
fn split_points(data: &[u8], kind: Kind, pieces: usize) -> Vec<usize> {
    let mut cuts = vec![0usize];
    let step = data.len() / pieces;
    let mut at = step;
    while at < data.len() && cuts.len() < pieces {
        let mut from = at.max(*cuts.last().unwrap() + 1);
        loop {
            match memchr(b'\n', &data[from..]) {
                None => return finish_cuts(cuts, data.len()),
                Some(k) => {
                    let lf = from + k;
                    let before = if lf >= 1 && data[lf - 1] == b'\r' { lf.checked_sub(2) } else { lf.checked_sub(1) };
                    let ok = kind != Kind::Utf8 || before.map_or(true, |b| data[b] < 0x80);
                    if ok {
                        cuts.push(lf + 1);
                        break;
                    }
                    from = lf + 1;
                }
            }
        }
        at = *cuts.last().unwrap() + step;
    }
    finish_cuts(cuts, data.len())
}

fn finish_cuts(mut cuts: Vec<usize>, len: usize) -> Vec<usize> {
    cuts.retain(|&c| c < len);
    cuts.push(len);
    cuts
}

fn scan_split(pat: &Pattern, data: &[u8], kind: Kind) -> Vec<(usize, Vec<Hit>)> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let cuts = split_points(data, kind, threads * 2);
    let n = cuts.len() - 1;
    let next = AtomicUsize::new(0);
    let mut results: Vec<Option<(usize, Vec<Hit>)>> = (0..n).map(|_| None).collect();
    let results_ptr = std::sync::Mutex::new(&mut results);
    std::thread::scope(|s| {
        for _ in 0..threads.min(n) {
            let work = || loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= n {
                    break;
                }
                let piece = &data[cuts[i]..cuts[i + 1]];
                let last = i + 1 == n;
                let mut hits = Vec::new();
                let lines = if kind == Kind::Raw { scan_raw(pat, piece, last, &mut hits) } else { scan_reader(pat, piece, kind, last, &mut hits) };
                results_ptr.lock().unwrap()[i] = Some((lines, hits));
            };
            let _ = std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, work);
        }
    });
    results.into_iter().map(|r| r.unwrap()).collect()
}

/// What the encoding detector looks at.  With slots a UTF-8 file that has characters beyond the BMP is shown to it in the
/// CESU-8 form (each such character as two 3-byte surrogates), which the detector accepts as UTF-8; the 4-byte form
/// would count as invalid bytes and the file would be taken for something else.
fn detection_view(data: &[u8]) -> std::borrow::Cow<'_, [u8]> {
    use std::borrow::Cow;
    if !crate::slots::enabled() {
        return Cow::Borrowed(data);
    }
    let head = &data[..data.len().min(160 * 1024)];
    if !head.iter().any(|&b| (0xF0..=0xF4).contains(&b)) {
        return Cow::Borrowed(data);
    }
    let mut out: Vec<u8> = Vec::with_capacity(head.len() + head.len() / 2);
    let mut i = 0;
    while i < head.len() {
        let b = head[i];
        if (0xF0..=0xF4).contains(&b) && i + 3 < head.len() && head[i + 1..i + 4].iter().all(|c| c & 0xC0 == 0x80) {
            let cp = ((b as u32 & 7) << 18) | ((head[i + 1] as u32 & 0x3F) << 12) | ((head[i + 2] as u32 & 0x3F) << 6) | (head[i + 3] as u32 & 0x3F);
            if (0x10000..=0x10FFFF).contains(&cp) {
                let v = cp - 0x10000;
                for u in [0xD800 + (v >> 10), 0xDC00 + (v & 0x3FF)] {
                    out.extend_from_slice(&[0xE0 | (u >> 12) as u8, 0x80 | ((u >> 6) & 0x3F) as u8, 0x80 | (u & 0x3F) as u8]);
                }
                i += 4;
                continue;
            }
        }
        out.push(b);
        i += 1;
    }
    out.extend_from_slice(&data[head.len()..data.len().min(head.len() + 32)]);
    Cow::Owned(out)
}

// ---- one job ------------------------------------------------------------------------------------------------------

pub fn run_job(job: &Job) -> Vec<u8> {
    let mut out = Vec::new();
    let Some(data) = open_data(&job.path) else {
        return missing_message(&job.path);
    };
    let kind = match job.kind {
        Kind::Auto => match readers::detect(&detection_view(&data), job.u7_disabled) {
            k if k < 4 => Kind::Raw,
            4 => Kind::Euc,
            5 => Kind::Jis,
            6 | 9 => Kind::Utf8,
            7 => Kind::Utf16Le,
            10 => Kind::Utf16Be,
            8 => Kind::Utf7,
            _ => Kind::Raw,
        },
        k => k,
    };
    let Some(pat) = job.pat.as_deref() else { return out };
    match kind {
        Kind::Raw | Kind::Euc | Kind::Utf8 if data.len() >= SPLIT_MIN => {
            let pieces = scan_split(pat, &data, kind);
            let mut base = 0usize;
            for (lines, hits) in &pieces {
                format_hits(&mut out, &job.path, base, hits);
                base += lines;
            }
        }
        Kind::Raw => {
            let mut hits = Vec::new();
            scan_raw(pat, &data, true, &mut hits);
            format_hits(&mut out, &job.path, 0, &hits);
        }
        Kind::Euc | Kind::Utf8 => {
            let mut hits = Vec::new();
            scan_reader(pat, &data, kind, true, &mut hits);
            format_hits(&mut out, &job.path, 0, &hits);
        }
        Kind::Jis => scan_generic_out(pat, &mut readers::Jis::new(Src::new(&data)), &job.path, &mut out),
        Kind::Utf16Le => scan_generic_out(pat, &mut readers::Utf16::new(Src::new(&data), true), &job.path, &mut out),
        Kind::Utf16Be => scan_generic_out(pat, &mut readers::Utf16::new(Src::new(&data), false), &job.path, &mut out),
        Kind::Utf7 => scan_generic_out(pat, &mut readers::Utf7::new(Src::new(&data)), &job.path, &mut out),
        Kind::Auto => {}
    }
    out
}

fn scan_generic_out(pat: &Pattern, reader: &mut dyn Reader, path: &[u8], out: &mut Vec<u8>) {
    let mut hits = Vec::new();
    scan_generic(pat, reader, &mut hits);
    format_hits(out, path, 0, &hits);
}

/// Runs the jobs on all cores.  `emit` gets each job's output in job order as soon as it and everything before it is
/// done, so Peggy can show hits while the search goes on (and a long search is not silent until the end).
pub fn run_jobs(jobs: Vec<Job>, emit: &mut dyn FnMut(&[u8])) {
    let n = jobs.len();
    if n == 0 {
        return;
    }
    let threads = std::thread::available_parallelism().map(|t| t.get()).unwrap_or(4).min(n);
    if threads <= 1 {
        for j in &jobs {
            emit(&run_job(j));
        }
        return;
    }
    let next = AtomicUsize::new(0);
    let (tx, rx) = std::sync::mpsc::channel::<(usize, Vec<u8>)>();
    std::thread::scope(|s| {
        for _ in 0..threads {
            let tx = tx.clone();
            let (next, jobs) = (&next, &jobs);
            let work = move || loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= n {
                    break;
                }
                if tx.send((i, run_job(&jobs[i]))).is_err() {
                    break;
                }
            };
            let _ = std::thread::Builder::new().stack_size(STACK).spawn_scoped(s, work);
        }
        drop(tx);
        let mut ready: Vec<Option<Vec<u8>>> = (0..n).map(|_| None).collect();
        let mut want = 0usize;
        while want < n {
            match rx.recv() {
                Ok((i, out)) => {
                    ready[i] = Some(out);
                    while want < n {
                        match ready[want].take() {
                            Some(o) => {
                                emit(&o);
                                want += 1;
                            }
                            None => break,
                        }
                    }
                }
                Err(_) => break,
            }
        }
    });
}
