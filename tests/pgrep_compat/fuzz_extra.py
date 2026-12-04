# -*- coding: utf-8 -*-
"""Randomised differential tests against the original pgrep.exe (needs both executables):
  fuzzy : random fuzzy-search flag combinations x characters taken from the original's own equivalence table
  auto  : the automatic encoding detection on randomly generated files (all encodings, noise, truncation)
  enc   : random regular expressions against files of every encoding

  python fuzz_extra.py --ref <original pgrep.exe> --exe <candidate> --mode fuzzy|auto|enc [--n 500] [--seed 1]
"""
import argparse, os, random, struct, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
FIX = os.path.join(HERE, 'fixtures')
RAND = os.path.join(FIX, 'rand')


def run(exe, scr):
    try:
        r = subprocess.run([exe], input=scr.encode('cp932', errors='replace'), cwd=FIX, capture_output=True, timeout=120)
        return r.returncode, r.stdout
    except subprocess.TimeoutExpired:
        return 'timeout', b''


def table_chars(path):
    """Texts of the equivalence table (CP932), from pgrep/fuzzy_table.bin."""
    d = open(path, 'rb').read()
    n = struct.unpack('<I', d[4:8])[0]
    p, out = 8, []
    for _ in range(n):
        ln = d[p]
        out.append(d[p + 1:p + 1 + ln])
        p += 5 + ln + 0
    return [t for t in out if t]


def compare(args, cases, label):
    with ThreadPoolExecutor(8) as ex:
        ref = list(ex.map(lambda c: run(args.ref, c[1]), cases))
        got = list(ex.map(lambda c: run(args.exe, c[1]), cases))
    bad = [(c, r, o) for c, r, o in zip(cases, ref, got) if r != o]
    print(f'{label}: {len(cases) - len(bad)}/{len(cases)} cases match')
    for (name, scr), r, o in bad[:args.show]:
        print('-' * 70)
        print(name, '| exit ref', r[0], 'cand', o[0])
        print(' script:', scr.replace('\r\n', ' | ')[:200])
        a = r[1].decode('cp932', 'replace').replace('\r\n', '\n').split('\n')
        b = o[1].decode('cp932', 'replace').replace('\r\n', '\n').split('\n')
        sa, sb = set(a), set(b)
        for x in [x for x in a if x not in sb][:3]:
            print('  ref only :', x[:100])
        for x in [x for x in b if x not in sa][:3]:
            print('  cand only:', x[:100])
    return 1 if bad else 0


def fuzzy(args):
    rnd = random.Random(args.seed)
    chars = table_chars(os.path.join(HERE, '..', '..', 'pgrep', 'fuzzy_table.bin'))
    # one table character per line, plus a few mixed lines
    lines = [c for c in chars if b'\r' not in c and b'\n' not in c]
    os.makedirs(RAND, exist_ok=True)
    body = b'\r\n'.join(lines) + b'\r\n' + b'\r\n'.join(b''.join(rnd.sample(lines, 4)) for _ in range(300)) + b'\r\n'
    open(os.path.join(RAND, 'fuzzy_chars.txt'), 'wb').write(body)
    cases = []
    for n in range(args.n):
        mask = ''.join(rnd.choice('01') for _ in range(rnd.choice([1, 2, 4, 8, 9, 16])))
        k = rnd.randint(1, 3)
        pat = b''.join(rnd.choice(lines) for _ in range(k))
        try:
            ptn = pat.decode('cp932')
        except UnicodeDecodeError:
            continue
        if rnd.random() < 0.3:
            ptn = ptn.replace('\\', '\\\\')
        opt = rnd.choice(['', 'R', 'C', 'W', 'RC', 'RW']) + 'F' + mask
        extra = ''
        if opt.startswith('R') and rnd.random() < 0.3:
            ptn = '(' + ptn + ')' + rnd.choice(['', '+', '*', '?'])
        cases.append((f'fuzzy:{opt}:{ptn}', f'OPT {opt}\r\nPTN {ptn}\r\nSJIS rand/fuzzy_chars.txt\r\n'))
    return compare(args, cases, 'fuzzy')


WORDS = ['テスト', 'ひらがな', 'カタカナ', '漢字かな交じり', 'hello', 'World', 'ABC123', 'ＡＢＣ', 'ｶﾀｶﾅ', 'ﾊﾟｿｺﾝ', '日本語', 'abc_def',
         '東京都', 'ガギグゲゴ', 'ぱぴぷぺぽ', 'ｶﾞｷﾞ', '１２３', '全角', '〜～', '①②', '㈱', '‐−－', '「」', '、。', 'x', 'foo(bar)', '{ }']


def rand_text(rnd, lines):
    out = []
    for _ in range(lines):
        parts = [rnd.choice(WORDS) for _ in range(rnd.randint(0, 6))]
        out.append(rnd.choice([' ', '', '\t', '  ']).join(parts))
    return out


def encode_file(rnd, text_lines, how):
    eol = rnd.choice(['\r\n', '\n', '\r'])
    s = eol.join(text_lines) + rnd.choice(['', eol])
    if how == 'sjis':
        return s.encode('cp932', errors='replace')
    if how == 'euc':
        return s.encode('euc_jp', errors='replace')
    if how == 'jis':
        return s.encode('iso2022_jp', errors='replace')
    if how == 'utf8':
        return s.encode('utf-8')
    if how == 'utf8bom':
        return b'\xef\xbb\xbf' + s.encode('utf-8')
    if how == 'utf16le':
        return b'\xff\xfe' + s.encode('utf-16-le')
    if how == 'utf16be':
        return b'\xfe\xff' + s.encode('utf-16-be')
    if how == 'utf16le_nobom':
        return s.encode('utf-16-le')
    if how == 'utf16be_nobom':
        return s.encode('utf-16-be')
    if how == 'utf7':
        return s.encode('utf-7')
    if how == 'ascii':
        return s.encode('ascii', errors='replace')
    raise ValueError(how)


HOWS = ['sjis', 'euc', 'jis', 'utf8', 'utf8bom', 'utf16le', 'utf16be', 'utf16le_nobom', 'utf16be_nobom', 'utf7', 'ascii']


def auto(args):
    rnd = random.Random(args.seed)
    os.makedirs(RAND, exist_ok=True)
    cases = []
    for n in range(args.n):
        how = rnd.choice(HOWS)
        data = bytearray(encode_file(rnd, rand_text(rnd, rnd.choice([1, 2, 5, 20, 100, 400])), how))
        if rnd.random() < 0.25 and len(data) > 4:           # truncate in the middle of a character
            del data[rnd.randint(1, len(data) - 1):]
        if rnd.random() < 0.2 and len(data) > 4:            # noise bytes
            for _ in range(rnd.randint(1, 5)):
                data[rnd.randrange(len(data))] = rnd.randrange(256)
        name = f'rand/auto_{n:04d}.txt'
        open(os.path.join(FIX, name), 'wb').write(bytes(data))
        pat = rnd.choice(['テスト', 'hello', 'a', 'ｶﾀｶﾅ', '日本', 'x', 'ABC'])
        opt = rnd.choice(['', '', '7', 'C'])
        cases.append((f'auto:{how}:{name}', f'OPT {opt}\r\nPTN {pat}\r\nAUTO {name}\r\n'))
    return compare(args, cases, 'auto')


def enc(args):
    rnd = random.Random(args.seed)
    os.makedirs(RAND, exist_ok=True)
    names = []
    for how in HOWS:
        for k in range(3):
            lines = rand_text(rnd, 40)
            name = f'rand/enc_{how}_{k}.txt'
            open(os.path.join(FIX, name), 'wb').write(encode_file(rnd, lines, how))
            names.append((how, name))
    kinds = {'sjis': 'SJIS', 'euc': 'EUC', 'jis': 'JIS', 'utf8': 'U8', 'utf8bom': 'U8', 'utf16le': 'U16', 'utf16be': 'U16BE',
             'utf16le_nobom': 'U16', 'utf16be_nobom': 'U16BE', 'utf7': 'U7', 'ascii': 'SJIS'}
    atoms = ['テ', 'ト', 'ひ', 'カ', 'ｶ', 'ﾊﾟ', '漢', '日本', 'h', 'o', 'l', 'A', '.', '\\d', '\\w', '\\k', '\\h', '\\j', '\\y',
             '[あ-ん]', '[ア-ン]', '[^a-z]', '^', '$', '\\<', '\\>', '\\b', '(?=a)', '(?!x)', ' ', '全', 'ａ', 'Ａ']
    quants = ['', '', '', '*', '+', '?', '{2}', '{1,3}', '*?', '+?']
    cases = []
    for n in range(args.n):
        parts = []
        for _ in range(rnd.randint(1, 4)):
            a = rnd.choice(atoms)
            if rnd.random() < 0.15:
                a = '(' + a + '|' + rnd.choice(atoms) + ')'
            parts.append(a + rnd.choice(quants))
        ptn = ''.join(parts)
        opt = rnd.choice(['R', 'RC', 'RW', 'R', 'RF1', 'RF01', 'RF001', 'RF1111'])
        files = ''.join(f'{kinds[h]} {nm}\r\n' for h, nm in names)
        cases.append((f'enc:{opt}:{ptn}', f'OPT {opt}\r\nPTN {ptn}\r\n{files}'))
    return compare(args, cases, 'enc')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--ref', required=True)
    ap.add_argument('--exe', required=True)
    ap.add_argument('--mode', choices=['fuzzy', 'auto', 'enc'], required=True)
    ap.add_argument('--n', type=int, default=300)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--show', type=int, default=6)
    args = ap.parse_args()
    return {'fuzzy': fuzzy, 'auto': auto, 'enc': enc}[args.mode](args)


if __name__ == '__main__':
    sys.exit(main())
