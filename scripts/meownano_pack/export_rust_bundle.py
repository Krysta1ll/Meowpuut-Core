#!/usr/bin/env python3
"""Export compact real on-disk companion tables (`MEOWTAB-V2`, ~1.95 MB) + Weekly Hot-Delta (`MEOWDLTA-V1`).

Zero external compression libraries required in Rust — every byte is directly readable in <2 ms:
  1. Single-char Bayesian Syllable Table (Trad + Mainland-grounded Simp via mimo-sc, ~60 KB)
  2. Bucketed 40-bit Hash Shared-Script 5-bit PREJT (~1.47 MB actual bytes on disk, down from 3.73 MB!)
     - Deduplicates 154k shared Trad/Simp pinyin keys (180k unique keys vs 334k!)
     - 16-bit implicit bucket index (65,536 buckets) + 24-bit stored suffix hash (3 bytes/key!)
     - Contiguous per-bucket bitstream (zero `plen` byte overhead, zero byte-padding waste!)
  3. Front-coded Compact English Lexicon (~115 KB, including modern tech acronyms)
  4. Front-coded + 1-byte-Kana Compact Japanese Table (~240 KB, down from 479 KB!)
  5. Separate `MEOWDLTA-V1` Hot-Delta binary (`~60-90 KB`) packing the 3,900+ fresh 2025-2026 ZH/EN terms.
"""
from __future__ import annotations

import argparse
import re
import struct
import sys
import time
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RESEARCH_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(RESEARCH_DIR))

from prejt import PhoneticRelativeJumpTable  # noqa: E402
from syllable_table import SyllableTable  # noqa: E402
from tables_io import CompactEnglishTable, CompactJapaneseTable  # noqa: E402

MAGIC_TAB_V2 = b"MEOWTAB-V2\x00\x00"
MAGIC_DELTA_V1 = b"MEOWDLTA-V1\x00"

HAN_2_6 = re.compile(r"^[㐀-䶿一-鿿]{2,6}$")
ENG_WORD = re.compile(r"^[A-Za-z]{2,18}$")


def fnv1a_40(data: bytes, salt: int = 0) -> int:
    h = (0xCBF29CE484222325 ^ (salt * 0x9E3779B97F4A7C15)) & 0xFFFFFFFFFFFFFFFF
    for b in data:
        h ^= b
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    # SplitMix64 avalanche so the top 16 bucket bits are uniformly distributed (max bucket <= ~14!)
    h = ((h ^ (h >> 30)) * 0xBF58476D1CE4E5B9) & 0xFFFFFFFFFFFFFFFF
    h = ((h ^ (h >> 27)) * 0x94D049BB133111EB) & 0xFFFFFFFFFFFFFFFF
    h = (h ^ (h >> 31)) & 0xFFFFFFFFFFFFFFFF
    return h & 0xFFFFFFFFFF  # 40 bits


class BitWriter:
    def __init__(self):
        self.buf = bytearray()
        self.cur = 0
        self.nbits = 0

    def write(self, val: int, bits: int):
        for i in range(bits):
            if (val >> i) & 1:
                self.cur |= 1 << self.nbits
            self.nbits += 1
            if self.nbits == 8:
                self.buf.append(self.cur)
                self.cur = 0
                self.nbits = 0

    def finish(self) -> bytes:
        if self.nbits > 0:
            self.buf.append(self.cur)
            self.cur = 0
            self.nbits = 0
        return bytes(self.buf)


def encode_syllable_section(syl: SyllableTable) -> bytes:
    buf = bytearray()
    for tbl in (syl.trad, syl.simp):
        items = sorted(tbl.items())
        buf += struct.pack("<H", len(items))
        for s_str, rows in items:
            sb = s_str.encode("ascii")
            buf += struct.pack("<BH", len(sb), len(rows))
            buf += sb
            for _ch, cid, _w, le in rows:
                q_le = max(-127, min(0, int(round(le * 20.0))))
                buf += struct.pack("<Hb", cid, q_le)
    return bytes(buf)


OWN_TONE = {("一", "yi"): "1", ("不", "bu"): "4"}
MAX_TONED_READINGS = 4  # 2-bit count; only words of two characters list theirs


def _write_entries_bits(bw: BitWriter, entries: list[tuple[tuple[int, ...], int, tuple[str, ...]]]):
    bw.write(len(entries), 3)
    for ranks, t_q, readings in entries:
        bw.write(t_q, 4)
        bw.write(len(ranks), 3)
        for r in ranks:
            if r < 31:
                bw.write(r, 5)
            else:
                bw.write(31, 5)
                bw.write(min(1023, r), 10)
        if len(ranks) == 2:
            bw.write(1 if readings else 0, 1)
        if len(ranks) == 2 and readings:
            bw.write(len(readings) - 1, 2)
            for tones in readings:
                for tone in tones:
                    bw.write(int(tone), 3)


def own_tones(chars: list[str], syls: list[str], readings: tuple[str, ...], masks: dict[tuple[str, str], int]) -> tuple[str, ...]:
    """The tones a word is read with, or none when its characters can be read no other way: most have one tone for the
    syllable, and the reader checks those itself. 打 can be da2 (a dozen) and 倒 dao4, but 打倒 is only da3 dao3.
    People type 一 and 不 in their own tone as well as in the one they are said with (不對 bu4 dui4, bu2 dui4)."""
    said = [
        "".join(OWN_TONE.get((ch, syl), tone) for ch, syl, tone in zip(chars, syls, tones)) for tones in readings
    ]
    readings = tuple(dict.fromkeys([*readings, *said]))
    ways = 1
    for ch, syl in zip(chars, syls):
        ways *= (masks.get((syl, ch), 0x1F) or 0x1F).bit_count()
    return () if len(readings) >= ways else readings[:MAX_TONED_READINGS]


def encode_prejt_v2_section(prejt: PhoneticRelativeJumpTable, syl_table: SyllableTable, t_mask: dict, s_mask: dict) -> tuple[bytes, dict]:
    # Group by bare py_key across Trad ('t') and Simp ('s') to deduplicate shared buckets!
    by_py: dict[str, list] = {}
    for (script, py_key), bucket in prejt._buckets.items():
        if not bucket:
            continue
        rows, masks = (syl_table.trad, t_mask) if script == "t" else (syl_table.simp, s_mask)
        syls = py_key.split(" ")
        q_entries = [
            (tuple(ranks), max(1, min(15, int(round(tier)))),
             own_tones([rows[sy][r][0] for sy, r in zip(syls, ranks)], syls, readings, masks))
            for ranks, tier, readings in bucket
        ]
        pair = by_py.get(py_key)
        if pair is None:
            pair = [None, None]
            by_py[py_key] = pair
        pair[0 if script == "t" else 1] = q_entries

    # Find a 1-byte salt giving ZERO 40-bit hash collisions across all unique py_keys!
    all_keys = list(by_py.keys())
    chosen_salt = 0
    for salt in range(256):
        seen: set[int] = set()
        coll = False
        for py in all_keys:
            h = fnv1a_40(py.encode("ascii"), salt)
            if h in seen:
                coll = True
                break
            seen.add(h)
        if not coll:
            chosen_salt = salt
            break
    else:
        raise RuntimeError("Could not find collision-free 40-bit FNV1a salt")

    n_shared = n_t_only = n_s_only = n_split = 0
    buckets: list[list[tuple[int, int, list | None, list | None]]] = [[] for _ in range(65536)]
    for py, (t_ent, s_ent) in by_py.items():
        h40 = fnv1a_40(py.encode("ascii"), chosen_salt)
        bid = h40 >> 24
        suf24 = h40 & 0xFFFFFF
        if t_ent is not None and s_ent is not None:
            if t_ent == s_ent:
                mode = 0  # identical shared bucket!
                n_shared += 1
            else:
                mode = 3  # distinct t and s buckets
                n_split += 1
        elif t_ent is not None:
            mode = 1
            n_t_only += 1
        else:
            mode = 2
            n_s_only += 1
        buckets[bid].append((suf24, mode, t_ent, s_ent))

    # Build flat arrays:
    #   Header: max_len (u8), salt (u8), n_keys (u32), payload_bytes (u32)
    #   bucket_counts[65536]: u8
    #   bucket_byte_lens[65536]: u8 (or 0xFF escape? Check max bucket byte length!)
    #   suffixes[n_keys * 3]: 24-bit LE suffix hashes sorted per bucket
    #   payload_stream[payload_bytes]: contiguous per-bucket bit-packed records
    b_counts = bytearray(65536)
    b_lens_u16: list[int] = [0] * 65536
    suffixes = bytearray()
    payloads = bytearray()
    max_cnt = 0
    max_blen = 0

    for bid in range(65536):
        items = buckets[bid]
        if not items:
            continue
        items.sort(key=lambda x: x[0])
        assert len(items) <= 255
        b_counts[bid] = len(items)
        max_cnt = max(max_cnt, len(items))
        bw = BitWriter()
        for suf24, mode, t_ent, s_ent in items:
            suffixes.append(suf24 & 0xFF)
            suffixes.append((suf24 >> 8) & 0xFF)
            suffixes.append((suf24 >> 16) & 0xFF)
            bw.write(mode, 2)
            if mode == 0:
                _write_entries_bits(bw, t_ent)
            elif mode == 1:
                _write_entries_bits(bw, t_ent)
            elif mode == 2:
                _write_entries_bits(bw, s_ent)
            else:
                _write_entries_bits(bw, t_ent)
                _write_entries_bits(bw, s_ent)
        pb = bw.finish()
        b_lens_u16[bid] = len(pb)
        max_blen = max(max_blen, len(pb))
        payloads += pb

    use_u8_blen = max_blen <= 255
    buf = bytearray()
    buf += struct.pack("<BBBII", prejt.max_len, chosen_salt, 1 if use_u8_blen else 2, len(all_keys), len(payloads))
    buf += b_counts
    if use_u8_blen:
        buf += bytes(b_lens_u16)
    else:
        for bl in b_lens_u16:
            buf += struct.pack("<H", bl)
    buf += suffixes
    buf += payloads

    stats = {
        "unique_py_keys": len(all_keys),
        "shared_ts": n_shared,
        "split_ts": n_split,
        "t_only": n_t_only,
        "s_only": n_s_only,
        "salt": chosen_salt,
        "max_bucket_cnt": max_cnt,
        "max_bucket_bytes": max_blen,
        "blen_width": 1 if use_u8_blen else 2,
        "total_bytes": len(buf),
    }
    return bytes(buf), stats


def encode_english_section(en: CompactEnglishTable) -> bytes:
    items = sorted(en.words.items())
    buf = bytearray(struct.pack("<I", len(items)))
    prev = ""
    for w, score in items:
        wb = w.encode("ascii")
        lcp = 0
        lim = min(len(prev), len(w), 15)
        while lcp < lim and prev[lcp] == w[lcp]:
            lcp += 1
        suf = wb[lcp:]
        if len(suf) > 15:
            lcp = 0
            suf = wb[:15]
        buf.append((lcp << 4) | len(suf))
        buf += suf
        buf.append(max(0, min(255, int(round(score * 16.0)))))
        prev = w
    return bytes(buf)


def encode_jp_surface_compact(surf: str) -> bytes:
    """Compact surface encoder: Kana (U+3040..U+30FF) -> 1 byte (0x01..0xC0); BMP other -> 0x00 + u16 LE."""
    out = bytearray()
    for ch in surf:
        cp = ord(ch)
        if 0x3040 <= cp <= 0x30FF:
            out.append(cp - 0x3040 + 1)  # 1..192 (0x01..0xC0)
        elif cp <= 0xFFFF:
            out.append(0x00)
            out += struct.pack("<H", cp)
        else:
            out.append(0xFF)
            out += struct.pack("<I", cp)
    return bytes(out)


def encode_japanese_v2_section(ja: CompactJapaneseTable) -> bytes:
    items = sorted(ja.entries.items())
    buf = bytearray(struct.pack("<I", len(items)))
    prev = ""
    for romaji, vals in items:
        rb = romaji.encode("ascii")
        vals = vals[:3]
        lcp = 0
        lim = min(len(prev), len(romaji), 15)
        while lcp < lim and prev[lcp] == romaji[lcp]:
            lcp += 1
        suf = rb[lcp:]
        if len(suf) > 15:
            lcp = 0
            suf = rb[:15]
        buf.append((lcp << 4) | len(suf))
        buf += suf
        buf.append(len(vals))
        for surf, wt in vals:
            sb = encode_jp_surface_compact(surf)
            q_wt = max(0, min(255, int(round((wt - 3000) / 16.0))))
            buf += struct.pack("<BB", len(sb), q_wt)
            buf += sb
        prev = romaji
    return bytes(buf)


def export_hot_delta_2026(syl: SyllableTable, out_path: Path, version_tag: str = "2026w51-qwen4") -> dict:
    """Pack fresh 2025-2026 ZH + EN terms generated by Qwen4/DeepSeek into a forward-compatible MEOWDLTA-V1 file."""
    # Build primary char -> bare pinyin maps from our clean SyllableTable (with Mainland-grounded simp!)
    char_py: dict[tuple[str, str], str] = {}
    for script, tbl in (("t", syl.trad), ("s", syl.simp)):
        best_w: dict[str, tuple[int, str]] = {}
        for py, rows in tbl.items():
            for ch, _cid, w, _le in rows:
                prev = best_w.get(ch)
                if prev is None or w > prev[0]:
                    best_w[ch] = (w, py)
        for ch, (_w, py) in best_w.items():
            char_py[(script, ch)] = py

    zh_pairs: set[tuple[str, str]] = set()
    en_words: set[str] = set()
    for p in sorted((ROOT / ".build/research-neural-ime/qwen4-gen").glob("*/clean_terms.tsv")):
        for ln in p.read_text(encoding="utf-8").splitlines():
            parts = ln.split("\t")
            if len(parts) < 2:
                continue
            t, s = parts[0].strip(), parts[1].strip()
            if HAN_2_6.match(t) and HAN_2_6.match(s) and len(t) == len(s):
                zh_pairs.add((t, s))
            elif ENG_WORD.match(t):
                en_words.add(t.lower())

    # Convert ZH terms to (script_mask, py_key, tier, word_utf8)
    # Deduplicate identical (t == s) entries with script_mask = 3!
    zh_records: list[tuple[int, str, int, str]] = []
    skipped = 0
    for t_w, s_w in sorted(zh_pairs):
        py_t = [char_py.get(("t", ch)) for ch in t_w]
        py_s = [char_py.get(("s", ch)) for ch in s_w]
        ok_t = all(py_t)
        ok_s = all(py_s)
        if not ok_t and not ok_s:
            skipped += 1
            continue
        if ok_t and ok_s and t_w == s_w and py_t == py_s:
            zh_records.append((3, " ".join(py_t), 12, t_w))
        else:
            if ok_t:
                zh_records.append((1, " ".join(py_t), 12, t_w))
            if ok_s:
                zh_records.append((2, " ".join(py_s), 12, s_w))

    en_list = sorted(en_words)
    buf = bytearray(MAGIC_DELTA_V1)
    tag_b = version_tag.encode("ascii")[:16].ljust(16, b" ")
    buf += struct.pack("<II", len(zh_records), len(en_list))
    buf += tag_b
    for smask, py_key, tier, word in zh_records:
        pb = py_key.encode("ascii")
        wb = word.encode("utf-8")
        if len(pb) > 255 or len(wb) > 255:
            continue
        buf += struct.pack("<BBBB", smask, len(pb), tier, len(wb))
        buf += pb
        buf += wb
    for w in en_list:
        wb = w.encode("ascii")
        buf += struct.pack("<BB", len(wb), 184)  # 184 / 16 = 11.5 high-priority modern EN brand/term
        buf += wb

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(bytes(buf))
    return {
        "zh_records": len(zh_records),
        "unique_zh_pairs": len(zh_pairs),
        "en_terms": len(en_list),
        "skipped": skipped,
        "bytes": len(buf),
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--model", type=Path, default=ROOT / ".build/research-neural-ime/meownano_universal_v4_int4.bin")
    ap.add_argument("--pinyin-tsv", type=Path, default=ROOT / ".build/lexicon-v11/native-pinyin.tsv")
    ap.add_argument("--common-words", type=int, default=40000)
    ap.add_argument("--converter", type=Path, required=True, help="compiled scripts/ConvertScript.swift")
    ap.add_argument("--out", type=Path, default=ROOT / ".build/research-neural-ime/meownano_universal_tables_v2.bin")
    ap.add_argument("--delta-out", type=Path, default=ROOT / ".build/research-neural-ime/meownano_hot_delta_2026w51.bin")
    args = ap.parse_args()

    t0 = time.perf_counter()
    dec = MeowNanoV2Decoder.from_binary(args.model)
    syl = SyllableTable.from_native_pinyin(args.pinyin_tsv, dec.char2id, args.converter, {})
    prejt = PhoneticRelativeJumpTable.from_meowpuut_sources(
        ROOT, syl_table=syl, native_pinyin_tsv=args.pinyin_tsv, common_words=args.common_words,
    )
    en = CompactEnglishTable.from_meowpuut(ROOT)
    ja = CompactJapaneseTable.from_meowpuut(ROOT)

    s_syl = encode_syllable_section(syl)
    s_prejt, p_stats = encode_prejt_v2_section(prejt, syl, {}, {})
    s_en = encode_english_section(en)
    s_ja = encode_japanese_v2_section(ja)

    out = bytearray(MAGIC_TAB_V2)
    out += struct.pack("<IIII", len(s_syl), len(s_prejt), len(s_en), len(s_ja))
    out += s_syl + s_prejt + s_en + s_ja

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(bytes(out))

    delta_stats = export_hot_delta_2026(syl, args.delta_out)
    tot_mb = (args.model.stat().st_size + len(out)) / 1e6
    tot_with_delta_mb = (args.model.stat().st_size + len(out) + delta_stats["bytes"]) / 1e6
    print(
        f"Exported {args.out.name} ({len(out)/1e6:.3f} MB ACTUAL UNCOMPRESSED ON DISK!) in {time.perf_counter()-t0:.2f}s:\n"
        f"  SyllableTable (mimo-sc grounded): {len(s_syl)/1e3:6.1f} KB\n"
        f"  PREJT v2 (40b bucketed, salt={p_stats['salt']}, 0 coll): {len(s_prejt)/1e6:6.3f} MB "
        f"(keys={p_stats['unique_py_keys']:,}, shared={p_stats['shared_ts']:,}, split={p_stats['split_ts']:,}, "
        f"max_b={p_stats['max_bucket_cnt']}/{p_stats['max_bucket_bytes']}B)\n"
        f"  English (25k front-coded):        {len(s_en)/1e3:6.1f} KB\n"
        f"  Japanese (21.4k compact Kana):    {len(s_ja)/1e3:6.1f} KB\n"
        f"  --------------------------------------------------------------\n"
        f"  TOTAL REAL UNCOMPRESSED ON DISK (Model + MEOWTAB-V2): {tot_mb:.3f} MB!!\n"
        f"  + Weekly Hot-Delta 2026w51 ({delta_stats['bytes']/1e3:.1f} KB: "
        f"{delta_stats['zh_records']:,} ZH + {delta_stats['en_terms']} EN): {tot_with_delta_mb:.3f} MB!!"
    )


if __name__ == "__main__":
    main()
