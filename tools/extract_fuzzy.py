# -*- coding: utf-8 -*-
"""Extracts the "あいまい検索" (fuzzy search) character equivalence table from YOUR OWN unmodified pgrep.exe
(Peggy Pro 4.63, 65,536 bytes) into pgrep/fuzzy_table.bin, which the Rust pgrep embeds at build time.

The table is data of the original program and is therefore not part of this repository (see .gitignore); without it
the Rust pgrep still works but ignores the fuzzy-search flags.

  python tools/extract_fuzzy.py "C:/Program Files (x86)/Anchor/Peggy/pgrep.exe.pre-utf8slot"

Format of the output: b"FZY1", u32 record count, then per record: u8 length, text bytes (CP932, 1 or 2 characters),
u32 key.  Characters whose keys are equal after the selected attribute bits are cleared are treated as the same.
"""
import os
import struct
import sys

import pefile

IMAGE_BASE = 0x400000
TABLE_VA = 0x40AA60      # 0x540 records of 8 bytes: 4 bytes of text (NUL padded) + u32 key
COUNT = 0x540


def main():
    if len(sys.argv) != 2:
        print(__doc__)
        return 1
    src = sys.argv[1]
    data = open(src, 'rb').read()
    if len(data) != 65536:
        print(f'warning: {src} is {len(data)} bytes; the supported pgrep.exe (Peggy Pro 4.63) is 65536 bytes', file=sys.stderr)
    pe = pefile.PE(data=data)

    def offset(va):
        rva = va - IMAGE_BASE
        for s in pe.sections:
            if s.VirtualAddress <= rva < s.VirtualAddress + s.Misc_VirtualSize:
                return rva - s.VirtualAddress + s.PointerToRawData
        raise ValueError(hex(va))

    out = bytearray(b'FZY1' + struct.pack('<I', COUNT))
    for i in range(COUNT):
        o = offset(TABLE_VA + i * 8)
        text = data[o:o + 4].split(b'\0')[0]
        key = struct.unpack('<I', data[o + 4:o + 8])[0]
        out += bytes([len(text)]) + text + struct.pack('<I', key)
    dest = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'pgrep', 'fuzzy_table.bin')
    open(dest, 'wb').write(out)
    print(f'{COUNT} records -> {os.path.normpath(dest)} ({len(out)} bytes)')
    return 0


if __name__ == '__main__':
    sys.exit(main())
