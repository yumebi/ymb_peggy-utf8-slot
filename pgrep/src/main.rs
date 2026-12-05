//! pgrep: a replacement for Peggy Pro's pgrep.exe ("Search in files").
//!
//! Protocol (standard input, or the file named by the first argument): one command per line, `CMD argument`.
//!   OPT <flags>   W whole word, C case sensitive, R regular expression, 7 allow UTF-7 detection, F<bits> fuzzy flags
//!   PTN <text>    the search text (compiled with the options of the moment)
//!   SJIS|ASC|BIN|EUC|JIS|U7|U8|U16|U16BE|AUTO <path>   search one file as that encoding
//!   WILD <pattern>   search every file matching a wildcard
//! Output: `path:line: text` per matching line, CP932 bytes, CRLF line ends.
//!
//! Files are searched in parallel; the output is the same, in the same order, as the original's.

mod cp;
mod fuzzy;
mod readers;
mod regex;
mod search;
mod slots;

use search::{Job, Kind};
use std::io::{Read, Write};
use std::sync::Arc;

struct State {
    pattern: Option<Arc<regex::Pattern>>,
    opt_regex: bool,
    opt_flags: u32,
    /// the argument of the last IJI command: the fuzzy-search dictionary file
    iji: Vec<u8>,
    /// DAT_0040e4e8: set by every non-empty OPT (cleared again by '7'); false until then, which lets AUTO report UTF-7
    u7_disabled: bool,
    /// standard output (flushed whenever a file's results are complete), and the files still to search (in order)
    out: std::io::BufWriter<std::io::Stdout>,
    jobs: Vec<Job>,
}

impl State {
    /// Searches the queued files on all cores and appends their output in order.
    fn flush(&mut self) {
        let jobs = std::mem::take(&mut self.jobs);
        let out = &mut self.out;
        search::run_jobs(jobs, &mut |bytes| {
            let _ = out.write_all(bytes);
            let _ = out.flush();
        });
    }

    fn put(&mut self, bytes: &[u8]) {
        let _ = self.out.write_all(bytes);
        let _ = self.out.flush();
    }

    fn queue(&mut self, path: &[u8], kind: Kind) {
        // without a pattern nothing matches, but the original still opens the file (and reports one it cannot open)
        self.jobs.push(Job { path: path.to_vec(), kind, pat: self.pattern.clone(), u7_disabled: self.u7_disabled });
    }
}

fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

fn msg_cp932(text: &str) -> Vec<u8> {
    cp::wide_to_cp932(&text.encode_utf16().collect::<Vec<u16>>()).0
}

// ---- WILD ------------------------------------------------------------------------------------------------------------

/// Start of the file name part of a path (original `FUN_00407dc0`): after the last '\' or '/', else after the first ':'.
fn name_start(p: &[u8]) -> usize {
    let (mut last_bs, mut last_sl, mut first_colon) = (None, None, None);
    let mut i = 0;
    while i < p.len() {
        let (c, l) = cp::char_at(p, i);
        match c {
            0x5C => last_bs = Some(i),
            0x2F => last_sl = Some(i),
            0x3A if first_colon.is_none() => first_colon = Some(i),
            _ => {}
        }
        i += l;
    }
    match (last_bs, last_sl) {
        (None, None) => match first_colon {
            Some(c) => c + 1,
            None => 0,
        },
        (Some(b), None) => b + 1,
        (None, Some(s)) => s + 1,
        (Some(b), Some(s)) => b.max(s) + 1,
    }
}

/// The directory part of a wildcard path (original `FUN_00407e10` + `FUN_00407e70`): "." when there is none.
fn dir_of(p: &[u8]) -> Vec<u8> {
    let n = name_start(p);
    if n == 0 {
        return b".".to_vec();
    }
    let mut len = n;
    let last = p[n - 1];
    if (last == b'/' || last == b'\\') && len != 1 {
        if len == 2 {
            if p[0] != b'/' && p[0] != b'\\' {
                len = 1;
            }
        } else if len != 3 {
            return p[..len - 1].to_vec();
        } else if p[1] != b':' {
            return p[..2].to_vec();
        }
    }
    p[..len].to_vec()
}

/// Join path components with '\' (original `FUN_00407ec0`): '/' becomes '\', a trailing separator is dropped.
fn join(parts: &[&[u8]]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for part in parts {
        let mut p = 0usize;
        if p >= part.len() {
            continue;
        }
        if !out.is_empty() {
            if part[p] == b'\\' || part[p] == b'/' {
                p += 1;
            }
            if p >= part.len() {
                continue;
            }
            out.push(b'\\');
        }
        while p < part.len() {
            let (mut c, l) = cp::char_at(part, p);
            let next = p + l;
            if c == 0x2F {
                c = 0x5C;
                if next >= part.len() {
                    break;
                }
            } else if c == 0x5C {
                if next >= part.len() {
                    break;
                }
            } else if c > 0xFF {
                out.push((c >> 8) as u8);
            }
            out.push(c as u8);
            p = next;
        }
    }
    out
}

fn queue_wild(st: &mut State, pattern: &[u8]) {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, FindNextFileW, WIN32_FIND_DATAW};
    let mut w = cp::cp932_to_wide(pattern);
    w.push(0);
    let dir = dir_of(pattern);
    unsafe {
        let mut fd: WIN32_FIND_DATAW = std::mem::zeroed();
        let h = FindFirstFileW(w.as_ptr(), &mut fd);
        if h == INVALID_HANDLE_VALUE {
            return;
        }
        loop {
            if fd.dwFileAttributes & 0x10 == 0 {
                let len = fd.cFileName.iter().position(|&c| c == 0).unwrap_or(fd.cFileName.len());
                let name = cp::wide_to_cp932(&fd.cFileName[..len]).0;
                let path = join(&[&dir, &name]);
                st.queue(&path, Kind::Auto);
            }
            if FindNextFileW(h, &mut fd) == 0 {
                break;
            }
        }
        FindClose(h);
    }
}

// ---- protocol ------------------------------------------------------------------------------------------------------

fn run_script(script: &[u8], st: &mut State) -> i32 {
    // standard input is a text-mode stream: CRLF reads as LF
    let mut norm: Vec<u8> = Vec::with_capacity(script.len());
    let mut i = 0;
    while i < script.len() {
        if script[i] == b'\r' && i + 1 < script.len() && script[i + 1] == b'\n' {
            i += 1;
            continue;
        }
        norm.push(script[i]);
        i += 1;
    }
    for raw in norm.split(|&b| b == b'\n') {
        // lines longer than 4094 bytes are cut by the original
        let line = if raw.len() > 4094 { &raw[..4094] } else { raw };
        let mut p = 0;
        while p < line.len() && is_ws(line[p]) {
            p += 1;
        }
        let start = p;
        while p < line.len() && (line[p].is_ascii_alphanumeric() || line[p] == b'_') {
            p += 1;
        }
        let cmd = &line[start..p];
        // a command needs a separator character and a non-empty argument after it
        if cmd.is_empty() || p >= line.len() {
            continue;
        }
        p += 1;
        if p >= line.len() {
            continue;
        }
        let arg = &line[p..];
        let kind = match cmd {
            b"SJIS" | b"ASC" | b"BIN" => Some(Kind::Raw),
            b"EUC" => Some(Kind::Euc),
            b"JIS" => Some(Kind::Jis),
            b"U8" => Some(Kind::Utf8),
            b"U16" => Some(Kind::Utf16Le),
            b"U16BE" => Some(Kind::Utf16Be),
            b"U7" => Some(Kind::Utf7),
            b"AUTO" => Some(Kind::Auto),
            _ => None,
        };
        if let Some(kind) = kind {
            st.queue(arg, kind);
            continue;
        }
        match cmd {
            b"WILD" => queue_wild(st, arg),
            b"OPT" => {
                let mut flags = 0u32;
                if arg.contains(&b'W') {
                    flags |= regex::F_WORD;
                }
                if arg.contains(&b'C') {
                    flags |= regex::F_CASE;
                }
                // 'F' followed by 0/1 digits: attribute bits of the fuzzy search, the first digit being bit 16
                if let Some(f) = arg.iter().position(|&b| b == b'F') {
                    let mut bit = 0x10000u32;
                    for &d in &arg[f + 1..] {
                        if d != b'0' && d != b'1' {
                            break;
                        }
                        if d == b'1' {
                            flags |= bit;
                        }
                        bit <<= 1;
                        if bit == 0 {
                            break;
                        }
                    }
                }
                st.u7_disabled = !arg.contains(&b'7');
                st.opt_regex = arg.contains(&b'R');
                st.opt_flags = flags;
            }
            b"PTN" => {
                if st.opt_regex {
                    match regex::compile_regex(arg, st.opt_flags, &st.iji) {
                        Ok(p) => st.pattern = Some(Arc::new(p)),
                        Err(()) => {
                            st.flush();
                            st.put(&msg_cp932("正規表現に誤りがあります: "));
                            st.put(arg);
                            st.put(b"\r\n");
                            return 1;
                        }
                    }
                } else {
                    st.pattern = Some(Arc::new(regex::compile_literal(arg, st.opt_flags, &st.iji)));
                }
            }
            b"IJI" => st.iji = arg.to_vec(),
            _ => {
                st.flush();
                st.put(&msg_cp932("エラー: 不明コマンド: "));
                st.put(cmd);
                st.put(b"\r\n");
                return 1;
            }
        }
    }
    st.flush();
    0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut script = Vec::new();
    if args.len() == 2 {
        if args[1] == "-v" {
            eprintln!("pgrep (Rust) {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        match std::fs::read(&args[1]) {
            Ok(b) => script = b,
            Err(_) => {
                let _ = std::io::stdin().read_to_end(&mut script);
            }
        }
    } else {
        let _ = std::io::stdin().read_to_end(&mut script);
    }
    let mut st = State { pattern: None, opt_regex: false, opt_flags: 0, iji: Vec::new(), u7_disabled: false, out: std::io::BufWriter::new(std::io::stdout()), jobs: Vec::new() };
    // deep patterns recurse: run on a thread with a large stack
    let child = std::thread::Builder::new().stack_size(search::STACK).spawn(move || {
        let code = run_script(&script, &mut st);
        let _ = st.out.flush();
        code
    });
    let code = child.map(|h| h.join().unwrap_or(1)).unwrap_or(1);
    std::process::exit(code);
}
