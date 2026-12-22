#!/usr/bin/env python3
"""Clean-room Cangjie & Sucheng compiler from official Unicode Unihan kCangjie.

Reads ONLY:
  - Official Unicode Consortium Unihan.zip (Unihan_DictionaryLikeData.txt, Unicode License v3)
  - Meowpuut DataSources/mimo-tc/mimo-tc.json and DataSources/mimo-sc/mimo-sc.json
  - scripts/blocked_terms.py (drop_hit / zh_hit)
  - DataSources/mimo-jp/UNICODE-LICENSE.txt

Produces:
  - DataSources/mimo-cangjie/UNICODE-LICENSE.txt
  - DataSources/mimo-cangjie/cangjie_unihan.tsv   (MEOWPUUT-CANGJIE-1)
  - DataSources/mimo-cangjie/mimo_cangjie.bin     (MIMO-CJ-1, < 500 KB)
"""
from __future__ import annotations

import argparse
import collections
import json
import math
import shutil
import struct
import sys
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from blocked_terms import drop_hit, zh_hit  # noqa: E402

UNIHAN_URL = "https://www.unicode.org/Public/UCD/latest/ucd/Unihan.zip"
UNIHAN_CACHE = ROOT / ".tmp/unihan/Unihan.zip"
LICENSE_SRC = ROOT / "DataSources/mimo-jp/UNICODE-LICENSE.txt"
TC_PATH = ROOT / "DataSources/mimo-tc/mimo-tc.json"
SC_PATH = ROOT / "DataSources/mimo-sc/mimo-sc.json"
OUT_DIR = ROOT / "DataSources/mimo-cangjie"

TSV_HEADER = "MEOWPUUT-CANGJIE-1"
BIN_MAGIC = b"MIMO-CJ-1\0\0\0"
BIN_VERSION = 1
HEADER_BYTES = 64
FLAG_HAS_HANS = 1 << 25
MAX_WEIGHT = 10000
MAX_BIN_BYTES = 500_000


def ensure_unihan_zip(cache_path: Path = UNIHAN_CACHE) -> Path:
    """Return cached Unihan.zip path, downloading from unicode.org if absent."""
    if cache_path.exists() and cache_path.stat().st_size > 0 and zipfile.is_zipfile(cache_path):
        return cache_path
    cache_path.parent.mkdir(parents=True, exist_ok=True)
    tmp_path = cache_path.with_suffix(".zip.part")
    req = urllib.request.Request(UNIHAN_URL, headers={"User-Agent": "MeowpuutCleanroomCangjie/1.0"})
    with urllib.request.urlopen(req, timeout=90) as resp, tmp_path.open("wb") as out:
        shutil.copyfileobj(resp, out)
    if not zipfile.is_zipfile(tmp_path):
        tmp_path.unlink(missing_ok=True)
        raise RuntimeError(f"Downloaded file from {UNIHAN_URL} is not a valid zip archive")
    tmp_path.replace(cache_path)
    return cache_path


def _clamp_weight(val: float) -> int:
    return max(1, min(MAX_WEIGHT, round(val)))


def load_mimo_stats() -> tuple[set[str], set[str], dict[str, int], dict[str, int], dict[str, str]]:
    """Load script-specific character weights and Hant->Hans mappings from mimo-tc and mimo-sc."""
    tc = json.loads(TC_PATH.read_text(encoding="utf-8"))
    sc = json.loads(SC_PATH.read_text(encoding="utf-8"))

    mimo_chars: set[str] = set()
    tc_headwords: set[str] = set()
    tc_weights: dict[str, int] = collections.defaultdict(int)
    sc_weights: dict[str, int] = collections.defaultdict(int)
    tc_hans: dict[str, str] = {}

    for hant, hans, _reading, weight in tc["entries"]:
        for ch in hant:
            mimo_chars.add(ch)
            tc_headwords.add(ch)
        for ch in hans:
            mimo_chars.add(ch)
        if len(hant) == 1:
            w = max(1, min(MAX_WEIGHT, int(weight)))
            if w > tc_weights[hant]:
                tc_weights[hant] = w
            if len(hans) == 1:
                if w > sc_weights[hans]:
                    sc_weights[hans] = w
                if hant != hans:
                    tc_hans[hant] = hans

    for hans, _reading, freq in sc["entries"]:
        for ch in hans:
            mimo_chars.add(ch)
        if len(hans) == 1:
            f = float(freq)
            w = _clamp_weight(700.0 * math.log1p(max(0.0, f) * 1e12)) if f > 0.0 else 1
            if w > sc_weights[hans]:
                sc_weights[hans] = w

    return mimo_chars, tc_headwords, tc_weights, sc_weights, tc_hans


def _in_target_unicode_range(cp: int, ch: str, mimo_chars: set[str]) -> bool:
    return (0x4E00 <= cp <= 0x9FFF) or (0x3400 <= cp <= 0x4DBF) or (ch in mimo_chars)


def _is_valid_cangjie_code(code: str) -> bool:
    return 1 <= len(code) <= 5 and all("A" <= c <= "Y" for c in code)


def extract_entries(zip_path: Path) -> list[tuple[str, str, str, int, int]]:
    """Extract sorted (code, hant, hans, hant_weight, hans_weight) tuples from Unihan."""
    mimo_chars, tc_headwords, tc_weights, sc_weights, tc_hans = load_mimo_stats()
    entries: list[tuple[str, str, str, int, int]] = []

    with zipfile.ZipFile(zip_path) as zf:
        raw = zf.read("Unihan_DictionaryLikeData.txt").decode("utf-8")

    for line in raw.splitlines():
        if not line or line.startswith("#") or "\tkCangjie\t" not in line:
            continue
        parts = line.split("\t")
        if len(parts) != 3 or parts[1] != "kCangjie" or not parts[0].startswith("U+"):
            continue
        cp = int(parts[0][2:], 16)
        ch = chr(cp)
        raw_code = parts[2].strip()
        if not _is_valid_cangjie_code(raw_code):
            continue
        if not _in_target_unicode_range(cp, ch, mimo_chars):
            continue

        hant = ch
        hans = tc_hans.get(ch, ch)
        if drop_hit(hant) or zh_hit(hant) or drop_hit(hans) or zh_hit(hans):
            continue

        code = raw_code.lower()
        hant_w = tc_weights.get(ch, 0)
        if hant_w == 0:
            if ch in tc_headwords:
                hant_w = 120
            elif ch in sc_weights:
                hant_w = min(20, max(1, sc_weights[ch] // 500))
        hans_w = max(sc_weights.get(hans, 0), hant_w)
        entries.append((code, hant, hans, hant_w, hans_w))

    entries.sort(key=lambda row: (row[0], -row[3], ord(row[1])))
    return entries


def pack_code(code: str, has_hans: bool) -> int:
    """Pack 1..=5 letters ('a'..'y' -> 1..=25) into bits 0..25 preserving lexicographic order."""
    packed = 0
    for idx, ch in enumerate(code):
        val = ord(ch) - ord("a") + 1
        shift = (4 - idx) * 5
        packed |= val << shift
    if has_hans:
        packed |= FLAG_HAS_HANS
    return packed


def compile_binary(entries: list[tuple[str, str, str, int, int]]) -> bytes:
    """Serialize sorted Cangjie entries into MIMO-CJ-1 binary format."""
    n = len(entries)
    first_key_offsets = [0] * 27
    for code, _hant, _hans, _hant_w, _hans_w in entries:
        k = ord(code[0]) - ord("a")
        first_key_offsets[k + 1] += 1
    for i in range(1, 27):
        first_key_offsets[i] += first_key_offsets[i - 1]

    # 26 * 27 Sucheng buckets:
    # - k2 in 0..26: len(code) >= 2 and first == k1 and last == k2
    # - k2 == 26:    len(code) == 1 and first == k1
    sucheng_buckets: list[list[tuple[int, int, int]]] = [[] for _ in range(26 * 27)]
    for idx, (code, hant, _hans, hant_w, _hans_w) in enumerate(entries):
        k1 = ord(code[0]) - ord("a")
        k2 = 26 if len(code) == 1 else (ord(code[-1]) - ord("a"))
        sucheng_buckets[k1 * 27 + k2].append((-hant_w, ord(hant), idx))

    sucheng_offsets = [0] * (26 * 27 + 1)
    sucheng_indices: list[int] = []
    for b_idx, bucket in enumerate(sucheng_buckets):
        sucheng_offsets[b_idx] = len(sucheng_indices)
        bucket.sort()
        sucheng_indices.extend(row[2] for row in bucket)
    sucheng_offsets[26 * 27] = len(sucheng_indices)

    code_packed_bytes = bytearray()
    hant_cp_bytes = bytearray()
    weight_bytes = bytearray()
    hans_weight_bytes = bytearray()
    hans_idx_bytes = bytearray()
    hans_cp_bytes = bytearray()
    hans_count = 0

    for idx, (code, hant, hans, hant_w, hans_w) in enumerate(entries):
        has_hans = hans != hant
        code_packed_bytes += struct.pack("<I", pack_code(code, has_hans))
        hant_cp_bytes += struct.pack("<I", ord(hant))
        weight_bytes += struct.pack("<H", hant_w)
        hans_weight_bytes += struct.pack("<H", hans_w)
        if has_hans:
            hans_idx_bytes += struct.pack("<I", idx)
            hans_cp_bytes += struct.pack("<I", ord(hans))
            hans_count += 1

    # Pad u16 weight columns to 4-byte boundaries so u32 sections and file_len stay aligned.
    if len(weight_bytes) % 4 != 0:
        weight_bytes += b"\x00" * (4 - (len(weight_bytes) % 4))
    if len(hans_weight_bytes) % 4 != 0:
        hans_weight_bytes += b"\x00" * (4 - (len(hans_weight_bytes) % 4))

    first_key_bytes = struct.pack(f"<{len(first_key_offsets)}I", *first_key_offsets)
    sucheng_off_bytes = struct.pack(f"<{len(sucheng_offsets)}I", *sucheng_offsets)
    sucheng_idx_bytes = struct.pack(f"<{len(sucheng_indices)}I", *sucheng_indices)

    off_first_key = HEADER_BYTES
    off_sucheng_off = off_first_key + len(first_key_bytes)
    off_code = off_sucheng_off + len(sucheng_off_bytes)
    off_hant = off_code + len(code_packed_bytes)
    off_weight = off_hant + len(hant_cp_bytes)
    off_hans_idx = off_weight + len(weight_bytes)
    off_hans_cp = off_hans_idx + len(hans_idx_bytes)
    off_sucheng_idx = off_hans_cp + len(hans_cp_bytes)
    off_hans_weight = off_sucheng_idx + len(sucheng_idx_bytes)
    file_len = off_hans_weight + len(hans_weight_bytes)

    header = BIN_MAGIC + struct.pack(
        "<13I",
        BIN_VERSION,
        n,
        hans_count,
        off_first_key,
        off_sucheng_off,
        off_code,
        off_hant,
        off_weight,
        off_hans_idx,
        off_hans_cp,
        off_sucheng_idx,
        file_len,
        off_hans_weight,
    )
    assert len(header) == HEADER_BYTES

    image = b"".join(
        [
            header,
            first_key_bytes,
            sucheng_off_bytes,
            code_packed_bytes,
            hant_cp_bytes,
            weight_bytes,
            hans_idx_bytes,
            hans_cp_bytes,
            sucheng_idx_bytes,
            hans_weight_bytes,
        ]
    )
    assert len(image) == file_len
    return image


def write_tsv(entries: list[tuple[str, str, str, int, int]], path: Path) -> None:
    lines = [TSV_HEADER]
    for code, hant, hans, hant_w, hans_w in entries:
        if hans_w == hant_w:
            lines.append(f"{code}\t{hant}\t{hans}\t{hant_w}")
        else:
            lines.append(f"{code}\t{hant}\t{hans}\t{hant_w}\t{hans_w}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description="Compile clean-room Unihan Cangjie TSV & binary image.")
    parser.add_argument("--out-dir", type=Path, default=OUT_DIR)
    args = parser.parse_args()

    zip_path = ensure_unihan_zip()
    entries = extract_entries(zip_path)
    if len(entries) <= 20_000:
        raise RuntimeError(f"Expected > 20,000 Cangjie entries, got {len(entries)}")

    args.out_dir.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(LICENSE_SRC, args.out_dir / "UNICODE-LICENSE.txt")

    tsv_path = args.out_dir / "cangjie_unihan.tsv"
    write_tsv(entries, tsv_path)

    bin_bytes = compile_binary(entries)
    if len(bin_bytes) >= MAX_BIN_BYTES:
        raise RuntimeError(f"Binary size {len(bin_bytes)} bytes exceeds {MAX_BIN_BYTES} bytes limit")
    bin_path = args.out_dir / "mimo_cangjie.bin"
    bin_path.write_bytes(bin_bytes)

    print(
        f"Compiled {len(entries):,} Cangjie entries -> "
        f"{tsv_path} ({tsv_path.stat().st_size:,} B), "
        f"{bin_path} ({len(bin_bytes):,} B)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
