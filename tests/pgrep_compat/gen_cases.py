# -*- coding: utf-8 -*-
"""Builds cases.json: scripts for pgrep.exe's stdin protocol, derived from Peggy's own regular expression manual
(Peggy_RegExp) and from black-box probing.  A case is {"id", "script"}; the script is written as text and encoded
as CP932 when it is run.  Run:  python gen_cases.py
"""
import json, os

HERE = os.path.dirname(os.path.abspath(__file__))

# the standard list of files each pattern is run against: (command, file)
FILES = [
    ('SJIS', 'sjis_crlf.txt'), ('SJIS', 'sjis_lf.txt'), ('SJIS', 'sjis_cr.txt'),
    ('EUC', 'euc_crlf.txt'), ('JIS', 'jis_crlf.txt'),
    ('U8', 'utf8_crlf.txt'), ('U8', 'utf8bom_lf.txt'),
    ('U16', 'utf16le_crlf.txt'), ('U16BE', 'utf16be_lf.txt'), ('U7', 'utf7_crlf.txt'),
    ('AUTO', 'sjis_crlf.txt'), ('AUTO', 'utf8_lf.txt'), ('AUTO', 'utf16le_cr.txt'), ('AUTO', 'euc_lf.txt'),
    ('ASC', 'mixed_case.txt'), ('SJIS', 'trailing_newline.txt'), ('SJIS', 'empty.txt'), ('SJIS', 'only_newlines.txt'),
    ('SJIS', 'long_line.txt'),
]

LITERALS = [
    'hello', 'HELLO', 'World', 'テスト', 'ひらがな', 'カタカナ', 'ｶﾀｶﾅ', 'ＡＢＣ', 'ABC', 'abc123', 'foo_bar',
    '(', ')', '*', '+', '?', '[', ']', '{', '.', '^', '$', '|', '\\t', 'two  spaces', 'if (x', 'path\\to',
    ' ', 'alpha', 'BETA', 'NEEDLE', '日本語', 'ｶﾞ', '漢字',
]

REGEXES = [
    # basic
    '.', 'h.llo', 'h..lo', '[abc]+', '[^a-z ]+', '[a-cA-C]{2,}', '[[:alpha:]]+', '[[:digit:]]+', '[[:upper:]]+',
    '[[:lower:]]+', '[[:alnum:]]+', '[[:punct:]]', '[[:space:]]+', '[[:xdigit:]]+', '[[:^digit:]]+', '[[:blank:]]+',
    '[[:graph:]]+', '[[:print:]]+', '[[:cntrl:]]', '[[:ascii:]]+', '[[:^ascii:]]+',
    '[[:zenkaku:]]+', '[[:kanji:]]+', '[[:hirakana:]]+', '[[:katakana:]]+', '[[:hankakukana:]]+',
    '[[:^zenkaku:]]+', '[[:^kanji:]]+', '[[:^hirakana:]]+', '[[:^katakana:]]+', '[[:^hankakukana:]]+',
    # anchors / repeats
    '^$', '^Hello', 'world$', '^|$', '^.', '.$', 'a*', 'a+', 'o+', 'l{2}', 'l{1,2}', 'o{1,}', 'o{,2}', '.*', '.+',
    'o.*?o', 'o.+?o', 'l+?', 'l??', 'l*?', 'l{1,3}?', 'ab?c', 'colou?r',
    # groups / alternation
    'foo|bar', '(foo|bar)_', '(?:foo|bar)_', 'TRUE|FALSE', '(a)(b)', 'Hello|テスト|ABC',
    # boundaries / lookahead
    '\\bhello\\b', '\\Bello', '\\<hello\\>', '\\<h', 'o\\>', 'foo(?=_)', 'foo(?!_)', '(?=テ)テ', '(?!a)b',
    # escapes
    '\\.', '\\(', '\\)', '\\[', '\\]', '\\{', '\\}', '\\|', '\\?', '\\+', '\\*', '\\^', '\\$', '\\\\', '\\t', '\\x61',
    '\\x41', '\\141', '[\\t ]+', '[\\x61-\\x63]+', '\\a', '\\e', '\\f', '\\v', '\\0', '\\q', 'C:\\\\',
    # shorthand
    '\\s+', '\\S+', '\\w+', '\\W+', '\\d+', '\\D+', '\\z+', '\\Z+', '\\k+', '\\K+', '\\h+', '\\H+', '\\j+', '\\J+',
    '\\y+', '\\Y+', '\\i', '\\l', '\\q', '\\n', '\\r', '[+-]?\\d+', '\\d+(\\.\\d*)?', '#[\\dA-Fa-f]{1,6}',
    '[\\k\\j]+\\h*', '^\\s*$', '\\s+$', '//.*$', '[A-Za-z_]*_[A-Za-z0-9_]*', '[^\\t ]+',
    # Japanese / width
    'テ.ト', 'ｶ.', 'Ａ', '全角', 'ひら.*な', '[あ-ん]+', '[ア-ン]+', '[ぁ-ゞ]', '[一-龠]+', '日本語', '漢字.*文',
    # invalid patterns (error handling)
    '(', ')', '(abc', '[abc', 'abc]', '*a', '+a', '?a', 'a{2', 'a{2,1}', '{1}', '\\', '[z-a]', '(?', '(?x)', 'a**', '[[:foo:]]',
]

OPTIONS_LITERAL = ['', 'C', 'W', 'CW']
OPTIONS_REGEX = ['R', 'RC', 'RW', 'RCW']
FUZZY_PATTERNS = ['hello', 'ABC', 'ｶﾀｶﾅ', 'あ', 'ア', 'ﾃｽﾄ', 'ぁ', 'ガ', 'ｶﾞ', 'foo_bar']
FUZZY_FLAGS = ['F' + ('0' * i) + '1' for i in range(16)] + ['F' + '1' * 16, 'F' + '10' * 8, 'F0', 'F']


CLASS_PATTERNS = ['[[:%s:]]' % n for n in ('alnum', 'alpha', 'ascii', 'blank', 'cntrl', 'digit', 'graph', 'lower', 'print',
                  'punct', 'space', 'upper', 'xdigit', '^alnum', '^alpha', '^ascii', '^blank', '^cntrl', '^digit', '^lower',
                  '^space', '^upper', '^xdigit', '^graph', '^print', '^punct')]
CLASS_PATTERNS += [r'\w', r'\W', r'\s', r'\S', r'\d', r'\D', r'\z', r'\Z', r'\k', r'\K', r'\h', r'\H', r'\j', r'\J',
                   r'\y', r'\Y', r'[\w]', r'[\W]', r'[\s]', r'[\S]', '[a-f]', '[^a-f]', '[A-F]', '[^A-F]', '[a-zA-Z]',
                   r'[\x80-\xff]', r'[\x00-\x1f]', '[ -/]', '[:-@]', '[[-`]', '[{-~]']


def script(opt, ptn, files=FILES):
    lines = [f'OPT {opt}', f'PTN {ptn}'] + [f'{c} {f}' for c, f in files]
    return '\r\n'.join(lines) + '\r\n'


def main():
    cases = []

    def add(name, scr):
        # kind "slot": characters outside CP932 are involved; the original prints '?', a slot-aware build prints slot bytes
        kind = 'slot' if 'non_cp932' in scr else 'cp932'
        cases.append({'id': f'{len(cases):04d}_{name}', 'kind': kind, 'script': scr})

    for ptn in LITERALS:
        for opt in OPTIONS_LITERAL:
            add(f'lit_{opt or "none"}', script(opt, ptn))
    for ptn in REGEXES:
        for opt in OPTIONS_REGEX:
            add(f'rx_{opt}', script(opt, ptn))
    # the "7" flag (halfwidth/fullwidth handling switch) and fuzzy flag bits
    for ptn in ('hello', 'ｶﾀｶﾅ', 'ＡＢＣ', 'ABC'):
        for opt in ('7', 'C7', 'R7', '7W'):
            add(f'opt7_{opt}', script(opt, ptn))
    for ptn in FUZZY_PATTERNS:
        for fl in FUZZY_FLAGS:
            add(f'fuzzy_{fl}', script(fl, ptn))
            add(f'fuzzy_R{fl}', script('R' + fl, ptn))
    # character classes against every byte value
    for ptn in CLASS_PATTERNS:
        for opt in ('R', 'RC'):
            add(f'class_{opt}', f'OPT {opt}\r\nPTN {ptn}\r\nSJIS allbytes.txt\r\n')
    # protocol edge cases
    edge = [
        ('no_pattern', 'OPT \r\nSJIS sjis_crlf.txt\r\n'),
        ('empty_pattern', 'OPT \r\nPTN \r\nSJIS sjis_crlf.txt\r\n'),
        ('no_opt', 'PTN hello\r\nSJIS sjis_crlf.txt\r\n'),
        ('lf_script', 'OPT \nPTN hello\nSJIS sjis_crlf.txt\n'),
        ('no_trailing_eol', 'OPT \r\nPTN hello\r\nSJIS sjis_crlf.txt'),
        ('blank_lines', 'OPT \r\n\r\nPTN hello\r\n\r\nSJIS sjis_crlf.txt\r\n\r\n'),
        ('unknown_command', 'OPT \r\nPTN hello\r\nBOGUS x\r\nSJIS sjis_crlf.txt\r\n'),
        ('lowercase_command', 'opt \r\nptn hello\r\nsjis sjis_crlf.txt\r\n'),
        ('missing_file', 'OPT \r\nPTN hello\r\nSJIS missing.txt\r\nSJIS sjis_crlf.txt\r\n'),
        ('two_patterns', 'OPT \r\nPTN hello\r\nSJIS sjis_crlf.txt\r\nPTN World\r\nSJIS sjis_crlf.txt\r\n'),
        ('opt_between', 'OPT \r\nPTN hello\r\nSJIS sjis_crlf.txt\r\nOPT C\r\nSJIS mixed_case.txt\r\nOPT \r\nSJIS mixed_case.txt\r\n'),
        ('opt_late', 'PTN alpha\r\nOPT C\r\nSJIS mixed_case.txt\r\n'),
        ('pattern_trailing_space', 'OPT \r\nPTN hello \r\nSJIS sjis_crlf.txt\r\n'),
        ('pattern_leading_space', 'OPT \r\nPTN  hello\r\nSJIS sjis_crlf.txt\r\n'),
        ('path_with_space_less', 'OPT \r\nPTN hello\r\nSJIS sub\\nested1.txt\r\nSJIS sub/nested2.txt\r\n'),
        ('wild_sub', 'OPT \r\nPTN hello\r\nWILD sub\\*.txt\r\n'),
        ('wild_all_txt', 'OPT \r\nPTN hello\r\nWILD *.txt\r\n'),
        ('wild_question', 'OPT \r\nPTN hello\r\nWILD sjis_c?lf.txt\r\n'),
        ('wild_nomatch', 'OPT \r\nPTN hello\r\nWILD nothing*.zzz\r\n'),
        ('wild_dir_only', 'OPT \r\nPTN hello\r\nWILD sub\r\n'),
        ('wild_abs_like', 'OPT \r\nPTN hello\r\nWILD .\\sub\\*.txt\r\n'),
        ('iji_skip', 'OPT \r\nPTN hello\r\nIJI skipme\r\nWILD skipme\\*.txt\r\nWILD sub\\*.txt\r\n'),
        ('iji_ext', 'OPT \r\nPTN hello\r\nIJI .txt\r\nWILD sub\\*.txt\r\nAUTO sub\\nested1.txt\r\n'),
        ('iji_empty', 'OPT \r\nPTN hello\r\nIJI \r\nWILD sub\\*.txt\r\n'),
        ('bin_file', 'OPT \r\nPTN a\r\nBIN binary.bin\r\nASC binary.bin\r\nSJIS binary.bin\r\nAUTO binary.bin\r\n'),
        ('auto_every_file', 'OPT \r\nPTN テスト\r\n' + ''.join(f'AUTO {n}\r\n' for n in (
            'sjis_crlf.txt', 'euc_crlf.txt', 'jis_crlf.txt', 'utf8_crlf.txt', 'utf8bom_crlf.txt', 'utf16le_crlf.txt',
            'utf16be_crlf.txt', 'utf7_crlf.txt', 'sjis_lf.txt', 'euc_lf.txt', 'utf8_lf.txt', 'utf16le_lf.txt'))),
        ('wrong_encoding', 'OPT \r\nPTN テスト\r\nSJIS utf8_crlf.txt\r\nU8 sjis_crlf.txt\r\nEUC sjis_crlf.txt\r\nU16 sjis_crlf.txt\r\n'),
        ('empty_script', ''),
        ('only_opt', 'OPT R\r\n'),
        ('regex_error_then_ok', 'OPT R\r\nPTN (\r\nSJIS sjis_crlf.txt\r\nPTN hello\r\nSJIS sjis_crlf.txt\r\n'),
        ('long_line_hit', 'OPT \r\nPTN NEEDLE\r\nSJIS long_line.txt\r\n'),
        ('long_line_rx', 'OPT R\r\nPTN y.z\r\nSJIS long_line.txt\r\n'),
        # a line longer than 65000 characters (pgrep.exe has a length limit)
        ('very_long_line_hit', 'OPT \r\nPTN NEEDLE\r\nSJIS very_long_line.txt\r\nU8 very_long_line.txt\r\n'),
        ('very_long_line_head', 'OPT \r\nPTN abc\r\nSJIS very_long_line.txt\r\n'),
        ('very_long_line_rx', 'OPT R\r\nPTN NEEDLE.*xyz\r\nSJIS very_long_line.txt\r\n'),
        ('non_cp932', 'OPT \r\nPTN plain\r\nU8 non_cp932_utf8.txt\r\nAUTO non_cp932_utf8.txt\r\n'),
        ('iji_dict_literal', 'IJI dict.txt\r\nOPT F000000001\r\nPTN 高橋\r\nSJIS dict_text.txt\r\n'),
        ('iji_dict_literal2', 'IJI dict.txt\r\nOPT F000000001\r\nPTN 渡邉\r\nSJIS dict_text.txt\r\n'),
        ('iji_dict_regex', 'IJI dict.txt\r\nOPT RF000000001\r\nPTN 亜+\r\nSJIS dict_text.txt\r\n'),
        ('iji_dict_with_table', 'IJI dict.txt\r\nOPT F100000001\r\nPTN 壱\r\nSJIS dict_text.txt\r\n'),
        ('iji_dict_off', 'IJI dict.txt\r\nOPT F000000000\r\nPTN 高橋\r\nSJIS dict_text.txt\r\n'),
        ('iji_dict_missing', 'IJI nothing.txt\r\nOPT F000000001\r\nPTN 高橋\r\nSJIS dict_text.txt\r\n'),
        ('non_cp932_rx', 'OPT R\r\nPTN \\?\r\nU8 non_cp932_utf8.txt\r\n'),
    ]
    for name, scr in edge:
        add(f'edge_{name}', scr)

    out = os.path.join(HERE, 'cases.json')
    json.dump(cases, open(out, 'w', encoding='utf-8', newline='\n'), ensure_ascii=False, indent=0)
    print(len(cases), 'cases ->', out)


if __name__ == '__main__':
    main()
