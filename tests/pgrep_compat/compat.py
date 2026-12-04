# -*- coding: utf-8 -*-
"""Golden-file compatibility test for pgrep.exe (the search tool behind Peggy's "Search in files").

  python compat.py record --exe <original pgrep.exe>   # run every case, store the output as the golden data
  python compat.py check  --exe <candidate pgrep.exe>  # run every case, compare with the golden data

Each case feeds a script to the program's standard input (the protocol Peggy uses) and compares standard output
byte for byte, plus the exit code.  Programs run in ./fixtures so paths stay relative.  Windows only.
"""
import argparse, json, os, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
FIX = os.path.join(HERE, 'fixtures')
GOLD = os.path.join(HERE, 'golden')


def run_case(exe, case, env):
    data = case['script'].encode('cp932')
    t0 = time.perf_counter()
    try:
        r = subprocess.run([exe], input=data, cwd=FIX, capture_output=True, timeout=60, env=env)
        return {'exit': r.returncode, 'stdout': r.stdout, 'stderr': r.stderr.decode('cp932', errors='replace'),
                'sec': time.perf_counter() - t0}
    except subprocess.TimeoutExpired:
        return {'exit': 'timeout', 'stdout': b'', 'stderr': '', 'sec': 60.0}


def load_cases():
    return json.load(open(os.path.join(HERE, 'cases.json'), encoding='utf-8'))


def show(b, limit=400):
    s = b.decode('cp932', errors='replace').replace('\r', '<CR>')
    return s if len(s) <= limit else s[:limit] + '...'


def first_diff(a, b):
    n = min(len(a), len(b))
    for i in range(n):
        if a[i] != b[i]:
            return i
    return n if len(a) != len(b) else -1


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('mode', choices=['record', 'check'])
    ap.add_argument('--exe', required=True)
    ap.add_argument('--env', action='append', default=[], help='KEY=VALUE for the child process')
    ap.add_argument('--jobs', type=int, default=8)
    ap.add_argument('--show', type=int, default=8, help='how many differing cases to print')
    ap.add_argument('--only', help='run only cases whose id contains this text')
    ap.add_argument('--skip', action='append', default=[], help='skip cases whose id contains this text (e.g. fuzzy)')
    ap.add_argument('--all', action='store_true', help='check: include the "slot" cases (characters outside CP932; a slot-aware build differs from the original by design)')
    args = ap.parse_args()

    env = dict(os.environ)
    for kv in args.env:
        k, v = kv.split('=', 1)
        env[k] = v
    cases = load_cases()
    if args.only:
        cases = [c for c in cases if args.only in c['id']]
    for sk in args.skip:
        cases = [c for c in cases if sk not in c['id']]
    if args.mode == 'check' and not args.all:
        cases = [c for c in cases if c.get('kind') != 'slot']
    os.makedirs(GOLD, exist_ok=True)
    index_path = os.path.join(GOLD, 'index.json')

    with ThreadPoolExecutor(args.jobs) as ex:
        results = list(ex.map(lambda c: run_case(args.exe, c, env), cases))

    if args.mode == 'record':
        index = json.load(open(index_path, encoding='utf-8')) if (args.only and os.path.exists(index_path)) else {}
        for c, r in zip(cases, results):
            open(os.path.join(GOLD, c['id'] + '.out'), 'wb').write(r['stdout'])
            index[c['id']] = {'exit': r['exit'], 'stderr': r['stderr']}
        json.dump(index, open(index_path, 'w', encoding='utf-8', newline='\n'), indent=0, sort_keys=True)
        hits = sum(1 for r in results if r['stdout'])
        print(f'recorded {len(cases)} cases ({hits} with output, {sum(r["sec"] for r in results):.1f} s total)')
        return 0

    index = json.load(open(index_path, encoding='utf-8'))
    bad = []
    for c, r in zip(cases, results):
        g = index.get(c['id'])
        if g is None:
            bad.append((c, r, None, 'no golden data'))
            continue
        want = open(os.path.join(GOLD, c['id'] + '.out'), 'rb').read()
        if r['stdout'] != want or r['exit'] != g['exit']:
            bad.append((c, r, want, 'output' if r['stdout'] != want else 'exit code'))
    total_sec = sum(r['sec'] for r in results)
    print(f'{len(cases) - len(bad)}/{len(cases)} cases match ({total_sec:.1f} s)')
    if bad:
        kinds = {}
        for c, *_rest, why in bad:
            key = c['id'].split('_', 1)[1].rsplit('_', 1)[0] if '_' in c['id'] else c['id']
            kinds[key] = kinds.get(key, 0) + 1
        print('mismatches by group:', ', '.join(f'{k}={v}' for k, v in sorted(kinds.items(), key=lambda kv: -kv[1])[:12]))
        for c, r, want, why in bad[:args.show]:
            print('-' * 70)
            print(c['id'], '->', why)
            print('script :', c['script'].replace('\r\n', ' | ')[:300])
            if want is not None:
                i = first_diff(r['stdout'], want)
                print('golden :', show(want[max(0, i - 80):i + 200]))
                print('actual :', show(r['stdout'][max(0, i - 80):i + 200]), '| exit', r['exit'])
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
