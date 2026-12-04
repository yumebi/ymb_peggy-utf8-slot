# -*- coding: utf-8 -*-
"""Slot-mode comparison: the Rust pgrep against the slot-aware C build (the original pgrep.exe patched to load
utf8slot.dll) on characters CP932 cannot hold (wave dash, emoji, Chinese, Hangul) and Unicode file names.

Both programs get the same pre-populated slot file, so the slot bytes they print can be compared directly.

  python slot_compat.py --ref <patched pgrep.exe next to utf8slot.dll> --exe <rust pgrep.exe>
"""
import argparse, os, shutil, struct, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
FIX = os.path.join(HERE, 'fixtures', 'slots')

CHARS = ['〜', '😀', '汉', '字', '한', '글', '€', 'é', 'ü', 'ß', '№', '㈱', '♪', '★', 'ｱ', '𠮷', '™', '‰']
PAIR0 = 0xF040


def slot_file(path):
    with open(path, 'wb') as f:
        for i, ch in enumerate(CHARS):
            cp = ord(ch)
            if cp < 0x80:
                continue
            f.write(struct.pack('<IHH', cp, PAIR0 + i, 0x5A5A))


def slot_bytes(s):
    out = b''
    for ch in s:
        if ch in CHARS:
            out += struct.pack('>H', PAIR0 + CHARS.index(ch))
        else:
            out += ch.encode('cp932')
    return out


def make_fixtures():
    os.makedirs(FIX, exist_ok=True)
    text = ['plain ascii line', 'wave 〜 dash and emoji 😀 here', '汉字 and 한글 mixed', '€ é ü ß № ㈱ ♪ ★ ｱ 𠮷 ™ ‰', 'カタカナ ひらがな 漢字', 'last line']
    for eol_name, eol in (('crlf', '\r\n'), ('lf', '\n')):
        body = eol.join(text)
        open(os.path.join(FIX, f'u8_{eol_name}.txt'), 'wb').write(body.encode('utf-8'))
        open(os.path.join(FIX, f'u8bom_{eol_name}.txt'), 'wb').write(b'\xef\xbb\xbf' + body.encode('utf-8'))
        open(os.path.join(FIX, f'u16le_{eol_name}.txt'), 'wb').write(b'\xff\xfe' + body.encode('utf-16-le'))
        open(os.path.join(FIX, f'u16be_{eol_name}.txt'), 'wb').write(b'\xfe\xff' + body.encode('utf-16-be'))
        open(os.path.join(FIX, f'u7_{eol_name}.txt'), 'wb').write(body.encode('utf-7'))
    # file names with characters CP932 lacks
    for name in ('名前〜😀.txt', '汉字한글.txt', 'plain.txt'):
        open(os.path.join(FIX, name), 'wb').write('wave 〜 dash and emoji 😀 here\r\n汉字\r\n'.encode('utf-8'))


def run(exe, cwd, script, slotfile):
    env = dict(os.environ)
    env['SLOT_PERSIST_FILE'] = slotfile
    r = subprocess.run([exe], input=script, cwd=cwd, capture_output=True, timeout=60, env=env)
    return r.returncode, r.stdout


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--ref', required=True)
    ap.add_argument('--exe', required=True)
    args = ap.parse_args()
    make_fixtures()
    tmp = tempfile.mkdtemp()
    f1, f2 = os.path.join(tmp, 'a.dat'), os.path.join(tmp, 'b.dat')
    slot_file(f1)
    slot_file(f2)

    files = [('U8', 'u8_crlf.txt'), ('U8', 'u8bom_lf.txt'), ('U16', 'u16le_crlf.txt'), ('U16BE', 'u16be_lf.txt'),
             ('U7', 'u7_crlf.txt'), ('AUTO', 'u8_lf.txt'), ('AUTO', 'u16le_lf.txt'), ('AUTO', 'u16be_crlf.txt'), ('AUTO', 'u7_lf.txt')]
    pats = ['〜', '😀', '汉字', '한글', '€', 'é', '№', '𠮷', 'plain', 'カタカナ', '〜 dash', '[〜😀]', '汉.*字', '^wave', '字$', '.', 'ß ', '(〜|😀)']
    cases = []
    for ptn in pats:
        for opt in ('', 'R', 'RC', 'RW', 'W'):
            if opt == '' and any(c in ptn for c in '[]()^$.*|'):
                continue
            body = ''.join(f'{c} {f}\r\n' for c, f in files)
            cases.append((f'{opt}:{ptn}', b'OPT ' + opt.encode() + b'\r\nPTN ' + slot_bytes(ptn) + b'\r\n' + body.encode('cp932')))
    # file names that need slots: the path is sent as slot bytes
    for name in ('名前〜😀.txt', '汉字한글.txt', 'plain.txt'):
        cases.append((f'path_slot:{name}', b'OPT R\r\nPTN \\x95\r\nU8 ' + slot_bytes(name) + b'\r\nAUTO ' + slot_bytes(name) + b'\r\n'))
        cases.append((f'path_pat:{name}', b'OPT \r\nPTN ' + slot_bytes('汉字') + b'\r\nAUTO ' + slot_bytes(name) + b'\r\n'))
    cases.append(('wild', b'OPT \r\nPTN ' + slot_bytes('😀') + b'\r\nWILD *.txt\r\n'))
    bad = 0
    for name, scr in cases:
        a = run(args.ref, FIX, scr, f1)
        b = run(args.exe, FIX, scr, f2)
        if a != b:
            bad += 1
            if bad <= 8:
                print('-' * 70)
                print(name.encode('ascii', 'backslashreplace').decode(), '| exit', a[0], b[0])
                la, lb = a[1].split(b'\r\n'), b[1].split(b'\r\n')
                for x in [x for x in la if x not in lb][:3]:
                    print('  ref only :', x[:120])
                for x in [x for x in lb if x not in la][:3]:
                    print('  cand only:', x[:120])
    print(f'{len(cases) - bad}/{len(cases)} slot cases match')
    shutil.rmtree(tmp, ignore_errors=True)
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
