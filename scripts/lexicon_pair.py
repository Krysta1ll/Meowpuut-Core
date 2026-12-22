#!/usr/bin/env python3
"""Whether an engine and a lexicon read the same table format.

    lexicon_pair.py COMMIT MIMO_BASE.BIN      COMMIT is what the engine was built from

The magic alone does not say it: 080fade8 to 860ab345 wrote the counts of the word table in 3 bits under the V3 that
4930289 reads in 2, and the engine misreads such a table without an error. So the width is read from the engine's source
and from the table itself, where only the right one ends every bucket in its last byte.
"""
import hashlib
import re
import struct
import subprocess
import sys
from pathlib import Path

CORE = Path(__file__).resolve().parents[1]
TABLES = "crates/meowpuut-core/src/nano/tables.rs"


def engine_format(commit):
    """(full commit, table version, bits of a count) of the engine at `commit`."""
    git = lambda *words: subprocess.run(["git", "-C", str(CORE), *words], check=True, capture_output=True, text=True).stdout
    full = git("rev-parse", "--verify", f"{commit}^{{commit}}").strip()
    source = git("show", f"{full}:{TABLES}")
    versions = set(re.findall(r'b"MEOWTAB-V(\d+)', source))
    widths = set(re.findall(r"let cnt = self\.read\((\d)\);", source))
    if len(versions) != 1 or len(widths) != 1:
        sys.exit(f"error: {TABLES} at {full[:8]} does not say one table version and one width of its counts: {versions}, {widths}")
    return full, int(versions.pop()), int(widths.pop())


def lexicon_format(base):
    """(sha256, table version, the widths of a count that read the whole word table)."""
    data = Path(base).read_bytes()
    at = data.find(b"MEOWTAB-V")
    if at < 0:
        sys.exit(f"error: {base} holds no MEOWTAB tables")
    version = int(data[at + 9:at + 12].rstrip(b"\0"))
    table = at + 44 + struct.unpack_from("<I", data, at + 12)[0]
    wide = data[table + 2]
    keys, size = struct.unpack_from("<II", data, table + 3)
    at = table + 11
    counts = data[at:at + 65536]
    lengths = struct.unpack_from("<65536" + {1: "B", 2: "H"}[wide], data, at + 65536)
    at += 65536 * (1 + wide) + keys * 3
    payload = data[at:at + size]
    return hashlib.sha256(data).hexdigest(), version, [w for w in (2, 3) if reads(payload, counts, lengths, w, version)]


def reads(payload, counts, lengths, width, version):
    at = 0
    for entries, length in zip(counts, lengths):
        if not length:
            continue
        bits, used = int.from_bytes(payload[at:at + length], "little"), 0
        at += length

        def read(n):
            nonlocal used
            value = bits >> used & (1 << n) - 1
            used += n
            return value

        for _ in range(entries):
            for _ in range(2 if read(2) == 3 else 1):
                for _ in range(read(width)):
                    read(4)
                    chars = read(3)
                    for _ in range(chars):
                        if read(5) == 31:
                            read(10)
                    if version >= 4 and chars == 2 and read(1):
                        read((read(2) + 1) * 6)
        if (used + 7) // 8 != length or bits >> used:
            return False
    return at == len(payload)


def require_pair(commit, base):
    """Prints both formats and exits unless they are the same."""
    full, version, width = engine_format(commit)
    digest, table, widths = lexicon_format(base)
    print(f"engine  {full[:8]}: V{version}, {width}-bit counts\nlexicon {digest[:8]}: V{table}, "
          f"{' or '.join(map(str, widths)) or 'no known'}-bit counts ({base})", flush=True)
    if version != table or widths != [width]:
        sys.exit("error: this engine does not read this lexicon; pair it with the one built from its own checkout")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    require_pair(*sys.argv[1:])
