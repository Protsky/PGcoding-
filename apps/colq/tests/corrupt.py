#!/usr/bin/env python3
"""Damages a colq file in many ways and checks that colq reports an error (exit 1) and
never crashes (a panic exits 101, a signal 128+N).

    corrupt.py COLQ_BINARY FILE.colq WORKDIR

Every byte of the file (or every 7th for large files) is flipped in turn; the file is
also truncated at several lengths and extended with junk. For each variant `colq
verify` must exit 0 or 1, and must exit 1 whenever the damaged byte lies in a region
covered by a checksum (every region is) unless the flip happened to keep the same
CRC (impossible for a single-bit flip, so that is an error too)."""
import os
import subprocess
import sys

def run(colq, path):
    p = subprocess.run([colq, "verify", path], capture_output=True, text=True)
    return p.returncode, p.stderr.strip()

def main():
    colq, src, work = sys.argv[1], sys.argv[2], sys.argv[3]
    data = open(src, "rb").read()
    path = os.path.join(work, "damaged.colq")
    step = 1 if len(data) < 4000 else 7
    checked = 0
    for i in range(0, len(data), step):
        for bit in (0x01, 0x80):
            d = bytearray(data)
            d[i] ^= bit
            open(path, "wb").write(d)
            code, err = run(colq, path)
            checked += 1
            if code != 1:
                print("byte %d bit %#x: expected exit 1, got %d (%s)" % (i, bit, code, err))
                sys.exit(1)
            if "colq:" not in err:
                print("byte %d: no error message" % i)
                sys.exit(1)
    for cut in sorted(set([0, 1, 7, 8, 12, 20, len(data) // 3, len(data) // 2, len(data) - 17, len(data) - 16, len(data) - 1])):
        open(path, "wb").write(data[:cut])
        code, err = run(colq, path)
        checked += 1
        if code != 1:
            print("truncated to %d bytes: expected exit 1, got %d (%s)" % (cut, code, err))
            sys.exit(1)
    open(path, "wb").write(data + b"junk")
    code, err = run(colq, path)
    if code != 1:
        print("appended junk: expected exit 1, got %d" % code)
        sys.exit(1)
    os.remove(path)
    print("corruption test: %d damaged variants of %s, every one reported as an error" % (checked + 1, os.path.basename(src)))

main()
