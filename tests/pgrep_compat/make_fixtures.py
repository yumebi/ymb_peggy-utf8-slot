# -*- coding: utf-8 -*-
"""Deterministic fixture files for the pgrep compatibility tests (our own text, no Peggy content)."""
import os, sys

BASE = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'fixtures')

TEXT = [
    'Hello World hello world',
    'テスト文字列とひらがなとカタカナ',
    'abc123 ABC_def foo_bar Foo_Bar',
    '全角ＡＢＣ１２３と半角ABC123',
    '半角ｶﾀｶﾅとｶﾞﾎﾟ',
    '漢字かな交じり文 日本語のテキスト',
    '',
    'tab\there and  two  spaces',
    'if (x == 1) { return foo(bar); }',
    'path\\to\\file.txt and C:\\dir',
    'last line without newline',
]

def put(name, data):
    p = os.path.join(BASE, name)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    open(p, 'wb').write(data)

def main():
    os.makedirs(BASE, exist_ok=True)
    for eol_name, eol in (('crlf', '\r\n'), ('lf', '\n'), ('cr', '\r')):
        body = eol.join(TEXT)
        put(f'sjis_{eol_name}.txt', body.encode('cp932'))
        put(f'euc_{eol_name}.txt', body.encode('euc_jp', errors='replace'))
        put(f'utf8_{eol_name}.txt', body.encode('utf-8'))
        put(f'utf8bom_{eol_name}.txt', b'\xef\xbb\xbf' + body.encode('utf-8'))
        put(f'utf16le_{eol_name}.txt', b'\xff\xfe' + body.encode('utf-16-le'))
        put(f'utf16be_{eol_name}.txt', b'\xfe\xff' + body.encode('utf-16-be'))
    body = '\r\n'.join(TEXT)
    put('jis_crlf.txt', body.encode('iso2022_jp', errors='replace'))
    put('utf7_crlf.txt', body.encode('utf-7'))
    put('trailing_newline.txt', (body + '\r\n').encode('cp932'))
    put('empty.txt', b'')
    put('only_newlines.txt', b'\r\n\r\n\r\n')
    put('long_line.txt', ('abc ' * 100 + 'NEEDLE ' + 'xyz ' * 100).encode('cp932'))
    put('very_long_line.txt', ('abc ' * 16000 + 'NEEDLE ' + 'xyz ' * 16000).encode('cp932'))      # > 65000 characters
    put('binary.bin', bytes(range(256)) * 4)
    # one line per byte value (lead bytes pair with the CR of their line end, as they do in the original)
    put('allbytes.txt', b''.join(bytes([b]) + b'\r\n' for b in range(256) if b not in (0x0A, 0x0D)))
    put('non_cp932_utf8.txt', 'wave dash 〜 and emoji 😀 and 汉字 한글\r\nplain line\r\n'.encode('utf-8'))
    # the user dictionary of the fuzzy search (IJI): one group of equivalent characters per line
    put('dict.txt', '髙高\r\n  渡邉邊渡\r\n亜蛙娃\r\n壱壹 \r\n短 \r\n'.encode('cp932'))
    put('dict_text.txt', '高橋 髙橋 渡辺 渡邉 渡邊 亜 蛙 娃 壱 壹 テスト\r\n'.encode('cp932'))
    put('mixed_case.txt', 'Alpha alpha ALPHA aLpHa\r\nBeta BETA beta\r\n'.encode('cp932'))
    put('sub/nested1.txt', 'nested file one hello\r\n'.encode('cp932'))
    put('sub/nested2.txt', 'nested file two HELLO\r\n'.encode('cp932'))
    put('sub/deeper/nested3.txt', 'deep hello file\r\n'.encode('cp932'))
    put('skipme/ignored.txt', 'hello in an ignored dir\r\n'.encode('cp932'))
    print('fixtures written to', BASE)

if __name__ == '__main__':
    main()
