# -*- coding: utf-8 -*-
"""Differential test while developing a pgrep replacement: runs the original pgrep.exe and the candidate on the same
generated scripts and compares their output.  No golden data needed; also usable with random patterns.

  python difftest.py --ref <original pgrep.exe> --exe <candidate> [--files sjis|all] [--fuzz N] [--show N]
"""
import argparse, os, random, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
FIX = os.path.join(HERE, 'fixtures')
sys.path.insert(0, HERE)
import gen_cases as g

SJIS_FILES = [('SJIS', 'sjis_crlf.txt'), ('SJIS', 'sjis_lf.txt'), ('SJIS', 'sjis_cr.txt'), ('ASC', 'mixed_case.txt'),
              ('SJIS', 'trailing_newline.txt'), ('SJIS', 'empty.txt'), ('SJIS', 'only_newlines.txt'),
              ('SJIS', 'long_line.txt'), ('BIN', 'binary.bin'), ('SJIS', 'sub/nested1.txt'), ('SJIS', 'allbytes.txt')]


def run(exe, scr):
    try:
        r = subprocess.run([exe], input=scr.encode('cp932'), cwd=FIX, capture_output=True, timeout=60)
        return r.returncode, r.stdout
    except subprocess.TimeoutExpired:
        return 'timeout', b''


def build_cases(files, fuzz, seed):
    cases = []
    for ptn in g.LITERALS:
        for opt in g.OPTIONS_LITERAL:
            cases.append((f'lit_{opt or "none"}:{ptn}', g.script(opt, ptn, files)))
    for ptn in g.REGEXES:
        for opt in g.OPTIONS_REGEX:
            cases.append((f'rx_{opt}:{ptn}', g.script(opt, ptn, files)))
    for ptn in g.CLASS_PATTERNS:
        for opt in ('R', 'RC'):
            cases.append((f'class_{opt}:{ptn}', f'OPT {opt}\r\nPTN {ptn}\r\nSJIS allbytes.txt\r\nSJIS binary.bin\r\n'))
    rnd = random.Random(seed)
    atoms = ['a', 'b', 'o', 'l', 'h', '.', '[a-c]', '[^a-z]', '\\d', '\\w', '\\s', '\\k', '\\h', '\\j', 'テ', 'ｶ', '全',
             '[[:alpha:]]', '[[:digit:]]', '\\b', '\\<', '\\>', '^', '$', 'll', 'o ', ' W', 'foo', '_', '(?=o)', '(?!o)']
    quants = ['', '', '', '*', '+', '?', '{2}', '{1,3}', '*?', '+?', '??']
    for n in range(fuzz):
        parts = []
        for _ in range(rnd.randint(1, 4)):
            a = rnd.choice(atoms)
            if rnd.random() < 0.15:
                a = '(' + a + rnd.choice(['|b', '|テ', '']) + ')'
            parts.append(a + rnd.choice(quants))
        ptn = ''.join(parts)
        if rnd.random() < 0.2:
            ptn += '|' + rnd.choice(atoms)
        cases.append((f'fuzz_{rnd.choice(g.OPTIONS_REGEX)}:{ptn}', g.script(rnd.choice(g.OPTIONS_REGEX), ptn, files)))
    return cases


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--ref', required=True)
    ap.add_argument('--exe', required=True)
    ap.add_argument('--files', choices=['sjis', 'all'], default='sjis')
    ap.add_argument('--fuzz', type=int, default=0)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--show', type=int, default=6)
    ap.add_argument('--only', help='only cases whose name contains this')
    ap.add_argument('--fuzzy', action='store_true', help='also run the fuzzy-flag cases')
    args = ap.parse_args()
    files = SJIS_FILES if args.files == 'sjis' else g.FILES
    cases = build_cases(files, args.fuzz, args.seed)
    if args.fuzzy:
        for ptn in g.FUZZY_PATTERNS:
            for fl in g.FUZZY_FLAGS:
                cases.append((f'fuzzy_{fl}:{ptn}', g.script(fl, ptn, files)))
                cases.append((f'fuzzy_R{fl}:{ptn}', g.script('R' + fl, ptn, files)))
    if args.only:
        cases = [c for c in cases if args.only in c[0]]
    with ThreadPoolExecutor(8) as ex:
        ref = list(ex.map(lambda c: run(args.ref, c[1]), cases))
        got = list(ex.map(lambda c: run(args.exe, c[1]), cases))
    bad = [(c, r, o) for c, r, o in zip(cases, ref, got) if r != o]
    print(f'{len(cases) - len(bad)}/{len(cases)} cases match')
    groups = {}
    for (name, _), _r, _o in bad:
        k = name.split(':')[0]
        groups[k] = groups.get(k, 0) + 1
    if groups:
        print('mismatches by group:', ', '.join(f'{k}={v}' for k, v in sorted(groups.items(), key=lambda kv: -kv[1])))
    for (name, scr), r, o in bad[:args.show]:
        print('-' * 70)
        print(name, '| exit ref', r[0], 'cand', o[0])
        a = r[1].decode('cp932', 'replace').replace('\r\n', '\n').split('\n')
        b = o[1].decode('cp932', 'replace').replace('\r\n', '\n').split('\n')
        sa, sb = set(a), set(b)
        only_ref = [x for x in a if x not in sb][:4]
        only_got = [x for x in b if x not in sa][:4]
        for x in only_ref:
            print('  ref only :', x[:100])
        for x in only_got:
            print('  cand only:', x[:100])
        if not only_ref and not only_got:
            print('  (same lines, different order/count)', len(a), len(b))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
