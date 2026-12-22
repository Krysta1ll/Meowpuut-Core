#!/usr/bin/env python3
"""Pack the unified production `MEOWNANO-BASE-1` (`mimo_base.bin`, ~7.8 MB real uncompressed disk)
replacing 124.4 MB of legacy static tables (mimo_base 91M + pairs 18M + trigrams 4.2M + nlm 5.2M + assoc 6M).

Layout of `MEOWNANO-BASE-1\0` (40-byte header):
  [0..16]  b"MEOWNANO-BASE-1\0"
  [16..24] off_model: u32, len_model: u32    (MEOWNANO-V2 INT4 neural core, 5.124 MB)
  [24..32] off_tables: u32, len_tables: u32  (MEOWTAB-V7 unified companion tables, ~2.45 MB)
  [32..40] off_delta: u32, len_delta: u32    (MEOWDLTA-V1 fresh 2026 terms overlay, ~0.25 MB)
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import math
import re
import struct
import sys
import time
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(ROOT / "scripts/meownano_pack"))

from export_rust_bundle import (  # noqa: E402
    BitWriter,
    encode_english_section,
    encode_japanese_v2_section,
    encode_prejt_v2_section,
    fnv1a_40,
)
from prejt import PhoneticRelativeJumpTable  # noqa: E402
from syllable_table import SyllableTable  # noqa: E402
from tables_io import (  # noqa: E402
    CompactEnglishTable,
    CompactJapaneseTable,
    read_model_bytes,
    read_model_char2id,
)

MAGIC_BASE = b"MEOWNANO-BASE-1\0"
MAGIC_TAB = b"MEOWTAB-V7\0\0"
TONE_RE = re.compile(r"([a-z]+)([1-5])")
HAN_RE = re.compile(r"^[㐀-䶿一-鿿]+$")


def load_script(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def fnv1a_64(data: bytes) -> int:
    h = 0xCBF29CE484222325
    for b in data:
        h ^= b
        h = (h * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return h


def char_bloom_slot(ch: str) -> tuple[int, int]:
    h = ((ord(ch) * 0x9E3779B1) & 0xFFFFFFFF) >> 21
    return h >> 6, 1 << (h & 63)


def extract_tone_masks(native_pinyin_tsv: Path, valid_syls: set[str]) -> tuple[dict[tuple[str, str], int], dict[tuple[str, str], int]]:
    """Build (syl, char) -> 5-bit tone_mask (bits 0..4 = tones 1..5) for Trad and Simp."""
    t_mask: dict[tuple[str, str], int] = defaultdict(int)
    s_mask: dict[tuple[str, str], int] = defaultdict(int)
    with open(native_pinyin_tsv, "r", encoding="utf-8") as f:
        for ln in f:
            if ln.startswith("MEOWPUUT-") or ln.startswith("#"):
                continue
            parts = ln.rstrip("\n").split("\t")
            if len(parts) < 5:
                continue
            bare, numbered, hant, hans = parts[0], parts[1], parts[2], parts[3]
            if " " in bare:
                continue
            ms = TONE_RE.findall(numbered)
            if len(ms) != len(hant) or len(hant) != len(hans):
                continue
            if "".join(s for s, _ in ms) != bare:
                continue
            if not all(s in valid_syls for s, _ in ms):
                continue
            for ch_t, ch_s, (sy, tn) in zip(hant, hans, ms):
                bit = 1 << (int(tn) - 1)
                t_mask[(sy, ch_t)] |= bit
                s_mask[(sy, ch_s)] |= bit
    return t_mask, s_mask


def read_tone_uses(path: Path) -> tuple[dict[str, dict[str, dict[int, int]]], ...]:
    """(Traditional, Simplified) syllable -> character -> tone -> count (`tone_uses` of compile-native-lexicon.py)."""
    uses: tuple[dict, dict] = ({}, {})
    for line in path.read_text(encoding="utf-8").splitlines():
        numbered, hant, hans, count = line.split("\t")
        for script, ch in zip(uses, (hant, hans)):
            tones = script.setdefault(numbered[:-1], {}).setdefault(ch, {})
            tones[int(numbered[-1])] = tones.get(int(numbered[-1]), 0) + int(count)
    return uses


def tone_order(chars: list[str], tone: int, uses: dict[str, dict[int, int]]) -> list[str]:
    """The characters of a toned syllable (`chars`, in the order of the syllable without a tone) by their use in the
    tone. The place of a character in `chars` is that of its main tone (研 and 沿 are yan2, 中 is zhong1). With another
    tone its count in that tone places it among the characters the tone is the main one of: where the fewest stand on
    the wrong side of it, as those are not ordered by count alone."""
    count = {ch: uses.get(ch, {}).get(tone, 0) for ch in chars}
    moved = [ch for ch in chars if count[ch] < max(uses.get(ch, {}).values(), default=0)]
    kept = [ch for ch in chars if ch not in set(moved)]
    placed: list[list[str]] = [[] for _ in range(len(kept) + 1)]
    for ch in sorted(moved, key=lambda ch: -count[ch]):
        wrong = best = sum(count[other] > count[ch] for other in kept)
        place = 0
        for at, other in enumerate(kept, 1):
            wrong += (count[other] < count[ch]) - (count[other] > count[ch])
            if wrong < best:
                best, place = wrong, at
        placed[place].append(ch)
    order = placed[0]
    for ch, after in zip(kept, placed[1:]):
        order += [ch, *after]
    return order


def tone_shares(ch: str, mask: int, uses: dict[int, int]) -> dict[int, float]:
    """log P(tone | character, syllable) for the tones of `mask`, with the floor the syllables of a character have. Even
    for a character that the text does not count, and for 一 and 不: in a sentence the next syllable gives their tone."""
    tones = [tone for tone in range(1, 6) if mask & (1 << (tone - 1))]
    total = sum(uses.get(tone, 0) for tone in tones)
    if total == 0 or ch in "一不":
        return dict.fromkeys(tones, 0.0)
    return {tone: math.log((uses.get(tone, 0) / total + 1e-4) / (1 + 1e-4 * len(tones))) for tone in tones}


LONE_INITIAL = 24  # more than a beam offers


def most_used_by_initial(syl: SyllableTable, uses: tuple[dict, dict]) -> bytes:
    """For each Pinyin initial, the characters that begin with it, most used first, as a lone initial offers them."""
    buf = bytearray()
    for tbl, use in ((syl.trad, uses[0]), (syl.simp, uses[1])):
        counts: dict[str, dict[int, int]] = {}
        for s_str, rows in tbl.items():
            for initial in {s_str[0], s_str[:2] if s_str[:2] in ("zh", "ch", "sh") else s_str[0]}:
                of_initial = counts.setdefault(initial, {})
                for ch, cid, _w, _le in rows:
                    of_initial[cid] = of_initial.get(cid, 0) + sum(use.get(s_str, {}).get(ch, {}).values())
        buf += struct.pack("<B", len(counts))
        for initial, of_initial in sorted(counts.items()):
            most = sorted(of_initial, key=lambda cid: (-of_initial[cid], cid))[:LONE_INITIAL]
            buf += struct.pack("<B", len(initial)) + initial.encode("ascii")
            buf += struct.pack(f"<B{len(most)}H", len(most), *most)
    return bytes(buf)


def encode_syllable_v3_section(syl: SyllableTable, t_mask: dict, s_mask: dict, uses: tuple[dict, dict]) -> bytes:
    """Rows in the order of use without a tone. A row of several tones has two more bytes for each: its place among the
    characters of that tone, where the rest keep the order of the rows, and log P(tone | character, syllable) * 20."""
    buf = bytearray()
    for tbl, masks, use in ((syl.trad, t_mask, uses[0]), (syl.simp, s_mask, uses[1])):
        items = sorted(tbl.items())
        buf += struct.pack("<H", len(items))
        for s_str, rows in items:
            sb = s_str.encode("ascii")
            buf += struct.pack("<BH", len(sb), len(rows))
            buf += sb
            full_masks = {(s_str, ch): masks.get((s_str, ch), 0x1F) for ch, _cid, _w, _le in rows}  # all tones if unknown
            places = {
                (ch, tone): place
                for tone in range(1, 6)
                for place, ch in enumerate(
                    tone_order([row[0] for row in rows if full_masks[(s_str, row[0])] & (1 << (tone - 1))], tone, use.get(s_str, {}))
                )
            }
            for ch, cid, _w, le in rows:
                q_le = max(-127, min(0, int(round(le * 20.0))))
                tm = full_masks[(s_str, ch)]
                # Bit 7: a Traditional form inside a Simplified list (`SylCand::trad_form`).
                trad_form = 0x80 if tbl is syl.simp and ch in syl.simp_trad_forms else 0
                buf += struct.pack("<HbB", cid, q_le, tm | trad_form)
                if tm.bit_count() > 1:
                    shares = tone_shares(ch, tm, use.get(s_str, {}).get(ch, {}))
                    for tone, share in shares.items():
                        buf += struct.pack("<Bb", min(255, places[(ch, tone)]), max(-127, round(share * 20.0)))
    return bytes(buf)


ABBREVIATED_WORDS = 6  # `ABBREVIATED_WORDS` in nano/tables.rs


def encode_jianpin_section(native_pinyin_tsv: Path, valid_syls: set[str], blocked, compiler_mod) -> tuple[bytes, dict]:
    """Build compact 8,192-bucket 40-bit-hashed Jianpin (initials + first-syl-mixed) table (~190 KB)."""
    # Collect best (weight, hant, hans, syls) per unique hant word (len 2..4, weight >= 4800, not blocked)
    best_word: dict[str, tuple[int, str, tuple[str, ...]]] = {}
    with open(native_pinyin_tsv, "r", encoding="utf-8") as f:
        for ln in f:
            if ln.startswith("MEOWPUUT-") or ln.startswith("#"):
                continue
            parts = ln.rstrip("\n").split("\t")
            if len(parts) < 5:
                continue
            bare, numbered, hant, hans, w_s = parts[:5]
            if len(parts) >= 6 and parts[5] in ("n", "w"):
                continue
            w = int(w_s)
            if w < 4800 or not (2 <= len(hant) <= 4) or len(hant) != len(hans):
                continue
            if not HAN_RE.match(hant) or not HAN_RE.match(hans):
                continue
            ms = TONE_RE.findall(numbered)
            if len(ms) != len(hant) or "".join(s for s, _ in ms) != bare:
                continue
            syls = tuple(s for s, _ in ms)
            if not all(s in valid_syls for s in syls):
                continue
            if blocked.zh_hit(hans):
                continue
            prev = best_word.get(hant)
            if prev is None or w > prev[0]:
                best_word[hant] = (w, hans, syls)

    first_symbol = {s: (compiler_mod.encode(s.replace("v", "ü") + "1") or s)[0] for s in valid_syls}
    # Map each abbrev key -> list[(weight, hant, hans)]
    by_key: dict[str, list[tuple[int, str, str, str]]] = defaultdict(list)  # with the first symbols
    for hant, (w, hans, syls) in best_word.items():
        symbols = "".join(first_symbol[s] for s in syls)
        # 1) Pure first-letter initials (e.g., `wd`, `zmb`, `jt`, `nh`, `xhn`)
        k_short = "".join(s[0] for s in syls)
        by_key[k_short].append((w, hant, hans, symbols))
        # 2) Long-initial variant with zh/ch/sh preserved (e.g., `zhg`, `shj`)
        k_long = "".join(s[:2] if s[:2] in ("zh", "ch", "sh") else s[0] for s in syls)
        if k_long != k_short:
            by_key[k_long].append((w, hant, hans, symbols))
        # 3) Mixed first-syllable + rest initials for common words (w >= 4800: `wod`, `nid`, `xianz`, `woxh`)
        if w >= 4800:
            k_mix = syls[0] + "".join(s[0] for s in syls[1:])
            if k_mix != k_short and k_mix != k_long:
                by_key[k_mix].append((w, hant, hans, symbols))

    # The heaviest words of each key. The letters of a key stand for several Zhuyin first symbols (`zs` is ㄗㄙ, ㄗㄕ, ㄓㄙ
    # or ㄓㄕ), and typed symbols say which: the heaviest words of each sequence follow.
    trimmed: dict[str, list[tuple[int, str, str]]] = {}
    for k, lst in by_key.items():
        lst = sorted(set(lst), key=lambda x: (-x[0], x[1]))
        kept, per_symbols = lst[:ABBREVIATED_WORDS], defaultdict(int)
        for _w, _ht, _hs, symbols in kept:
            per_symbols[symbols] += 1
        for entry in lst[ABBREVIATED_WORDS:]:
            if per_symbols[entry[3]] < ABBREVIATED_WORDS:
                per_symbols[entry[3]] += 1
                kept.append(entry)
        trimmed[k] = [entry[:3] for entry in kept]

    # 8,192 buckets (top 13 bits of 40-bit hash), store low 24 bits (3B) -> 37 bits effective, check 0 collisions!
    chosen_salt = 0
    for salt in range(256):
        seen_h = set()
        coll = False
        for k in trimmed:
            h = fnv1a_40(k.encode("ascii"), salt)
            h37 = ((h >> 27) << 24) | (h & 0xFFFFFF)
            if h37 in seen_h:
                coll = True
                break
            seen_h.add(h37)
        if not coll:
            chosen_salt = salt
            break
    else:
        raise RuntimeError("No collision-free salt for Jianpin table")

    buckets: list[list[tuple[int, list[tuple[int, str, str]]]]] = [[] for _ in range(8192)]
    for k, entries in trimmed.items():
        h = fnv1a_40(k.encode("ascii"), chosen_salt)
        bid = h >> 27  # 13 bits -> 0..8191
        suf24 = h & 0xFFFFFF
        buckets[bid].append((suf24, entries))

    b_counts = bytearray(8192)
    b_lens_u16 = [0] * 8192
    suffixes = bytearray()
    payloads = bytearray()
    max_c = 0
    max_bl = 0
    for bid in range(8192):
        items = buckets[bid]
        if not items:
            continue
        items.sort(key=lambda x: x[0])
        b_counts[bid] = len(items)
        max_c = max(max_c, len(items))
        pbuf = bytearray()
        for suf24, entries in items:
            suffixes += bytes((suf24 & 0xFF, (suf24 >> 8) & 0xFF, (suf24 >> 16) & 0xFF))
            pbuf.append(len(entries))
            for w, ht, hs in entries:
                q_w = max(0, min(255, int(round((w - 4500) / 16.0))))
                ht_b = ht.encode("utf-8")
                if ht == hs:
                    # flag 0x80 = same Trad & Simp
                    pbuf += struct.pack("<BB", 0x80 | len(ht_b), q_w)
                    pbuf += ht_b
                else:
                    hs_b = hs.encode("utf-8")
                    pbuf += struct.pack("<BBB", len(ht_b), len(hs_b), q_w)
                    pbuf += ht_b + hs_b
        b_lens_u16[bid] = len(pbuf)
        max_bl = max(max_bl, len(pbuf))
        payloads += pbuf

    buf = bytearray()
    buf += struct.pack("<BII", chosen_salt, len(trimmed), len(payloads))
    buf += b_counts
    for bl in b_lens_u16:
        buf += struct.pack("<H", bl)
    buf += suffixes
    buf += payloads
    stats = {"words": len(best_word), "keys": len(trimmed), "salt": chosen_salt, "max_c": max_c, "max_bl": max_bl, "bytes": len(buf)}
    return bytes(buf), stats


def encode_zhuyin_map_section(valid_syls: set[str], compiler_mod) -> tuple[bytes, dict]:
    """Encode exact 415-entry Zhuyin Daqian ASCII <-> Pinyin bare syllable bijective table (~6 KB)."""
    full_pairs: list[tuple[str, str]] = []
    for sy in sorted(valid_syls):
        # compiler_mod.encode expects toned pinyin with ü instead of v
        p = sy.replace("v", "ü") + "1"
        zk = compiler_mod.encode(p)
        if not zk:
            continue
        # Strip trailing tone key (' ', '6', '3', '4', '7')
        zb = zk.rstrip(" 6347")
        if zb:
            full_pairs.append((zb, sy))
    full_pairs.sort()

    # Exact Daqian first-symbol -> Pinyin initial prefix map (for Zhuyin first-symbol abbrev: ㄋㄏ -> nh)
    init_pairs = [
        ("1", "b"), ("q", "p"), ("a", "m"), ("z", "f"),
        ("2", "d"), ("w", "t"), ("s", "n"), ("x", "l"),
        ("e", "g"), ("d", "k"), ("c", "h"),
        ("r", "j"), ("f", "q"), ("v", "x"),
        ("5", "zh"), ("t", "ch"), ("g", "sh"), ("b", "r"),
        ("y", "z"), ("h", "c"), ("n", "s"),
        ("u", "y"), ("j", "w"), ("m", "y"),
        ("8", "a"), ("i", "o"), ("k", "e"), (",", "e"),
        ("9", "ai"), ("o", "ei"), ("l", "ao"), (".", "ou"),
        ("0", "an"), ("p", "en"), (";", "ang"), ("/", "eng"), ("-", "er"),
    ]
    buf = bytearray()
    buf += struct.pack("<HB", len(full_pairs), len(init_pairs))
    for zb, sy in full_pairs:
        zbb, syb = zb.encode("ascii"), sy.encode("ascii")
        buf += struct.pack("<BB", len(zbb), len(syb)) + zbb + syb
    for zk, pi in init_pairs:
        pib = pi.encode("ascii")
        buf += struct.pack("<BB", ord(zk), len(pib)) + pib
    return bytes(buf), {"full": len(full_pairs), "inits": len(init_pairs), "bytes": len(buf)}


def encode_nosuggest_section(native_pinyin_tsv: Path) -> tuple[bytes, dict]:
    """Encode sorted 64-bit hashes + 2048-bit Bloom filter + the words with their own readings for never-volunteer."""
    sub_h: set[int] = set()
    whole_h: set[int] = set()
    keep_h: set[int] = set()
    spelled: dict[tuple[str, str, str], int] = {}  # (reading with tones, hant, hans) -> weight
    bloom = [0] * 32

    with open(native_pinyin_tsv, "r", encoding="utf-8") as f:
        for ln in f:
            if ln.startswith("MEOWPUUT-") or ln.startswith("#"):
                continue
            parts = ln.rstrip("\n").split("\t")
            if len(parts) < 6:
                continue
            bare, reading, hant, hans, w_s, flag = parts[:6]
            if flag in ("n", "w"):
                for txt in (hant, hans):
                    th = fnv1a_64(txt.encode("utf-8"))
                    if flag == "w":
                        whole_h.add(th)
                    else:
                        sub_h.add(th)
                    if txt:
                        w_i, bit = char_bloom_slot(txt[0])
                        bloom[w_i] |= bit
                if " " not in bare and bare.isascii() and bare.isalpha() and bare.islower():
                    key = (reading, hant, hans)
                    spelled[key] = max(spelled.get(key, 0), int(w_s))
            elif flag == "k":
                for txt in (hant, hans):
                    keep_h.add(fnv1a_64(txt.encode("utf-8")))

    sub_list = sorted(sub_h)
    whole_list = sorted(whole_h)
    keep_list = sorted(keep_h)
    # Every word under every reading it is listed with, so typing it in full still offers it; the heaviest first.
    records = sorted(spelled, key=lambda key: (-spelled[key], key))

    buf = bytearray()
    buf += struct.pack("<IIII", len(sub_list), len(whole_list), len(keep_list), len(records))
    for b_word in bloom:
        buf += struct.pack("<Q", b_word)
    for h in sub_list:
        buf += struct.pack("<Q", h)
    for h in whole_list:
        buf += struct.pack("<Q", h)
    for h in keep_list:
        buf += struct.pack("<Q", h)
    for record in records:
        parts = [part.encode("utf-8") for part in record]
        buf += bytes(map(len, parts)) + b"".join(parts)
    return bytes(buf), {
        "sub": len(sub_list), "whole": len(whole_list), "keep": len(keep_list),
        "exact": len(records), "bytes": len(buf),
    }


def encode_latin_and_english_section(latin_tsv: Path, en: CompactEnglishTable) -> tuple[bytes, dict]:
    latin_rows: list[tuple[str, str, int]] = []
    if latin_tsv.exists():
        best: dict[str, tuple[int, str]] = {}
        for ln in latin_tsv.read_text(encoding="utf-8").splitlines():
            if not ln or ln.startswith("#"):
                continue
            parts = ln.split("\t")
            if len(parts) >= 3:
                k, sp, w = parts[0].strip().lower(), parts[1].strip(), int(parts[2])
                if k.isascii() and k.isalpha() and 1 <= len(k) <= 24:
                    prev = best.get(k)
                    if prev is None or w > prev[0]:
                        best[k] = (w, sp)
        for k in sorted(best):
            w, sp = best[k]
            latin_rows.append((k, sp, min(65535, max(1, w))))

    lbuf = bytearray(struct.pack("<H", len(latin_rows)))
    for k, sp, w in latin_rows:
        kb, sb = k.encode("ascii"), sp.encode("utf-8")
        lbuf += struct.pack("<BBH", len(kb), len(sb), w) + kb + sb

    ebuf = encode_english_section(en)
    buf = struct.pack("<I", len(lbuf)) + bytes(lbuf) + ebuf
    return buf, {"latin": len(latin_rows), "latin_kb": round(len(lbuf) / 1e3, 1), "en_kb": round(len(ebuf) / 1e3, 1)}


def encode_emoji_section(assoc_json: Path) -> tuple[bytes, dict]:
    """Pack curated Emoji/kaomoji triggers from associations.json (~55 KB)."""
    if not assoc_json.exists():
        return struct.pack("<I", 0), {"keys": 0, "bytes": 4}
    data = json.loads(assoc_json.read_text(encoding="utf-8"))
    zh = data.get("zh", {})
    recs: list[tuple[int, list[str]]] = []
    for trigger, groups in zh.items():
        vals: list[str] = []
        for g in groups:
            for item in g:
                if item and item not in vals:
                    vals.append(item)
                if len(vals) >= 4:
                    break
            if len(vals) >= 4:
                break
        if vals:
            recs.append((fnv1a_64(trigger.encode("utf-8")), vals))
    recs.sort(key=lambda x: x[0])
    # Deduplicate same hash
    uniq: list[tuple[int, list[str]]] = []
    for h, vals in recs:
        if uniq and uniq[-1][0] == h:
            continue
        uniq.append((h, vals))

    buf = bytearray(struct.pack("<I", len(uniq)))
    for h, vals in uniq:
        buf += struct.pack("<QB", h, len(vals))
        for v in vals:
            vb = v.encode("utf-8")
            buf += struct.pack("<B", len(vb)) + vb
    return bytes(buf), {"keys": len(uniq), "bytes": len(buf)}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--model", type=Path, default=ROOT / "DataSources/meownano/meownano_universal_v4_int4.bin.xz")
    ap.add_argument("--delta", type=Path, default=ROOT / "DataSources/meownano/meownano_hot_delta_2026w51.bin.xz")
    ap.add_argument("--lexicon-src", type=Path, default=ROOT / ".build/lexicon")
    ap.add_argument("--out", type=Path, default=ROOT / ".build/lexicon/mimo_base.bin")
    ap.add_argument("--common-words", type=int, default=40000)
    ap.add_argument("--converter", type=Path, required=True, help="compiled scripts/ConvertScript.swift")
    args = ap.parse_args()

    t0 = time.perf_counter()
    blocked = load_script("blocked_terms", ROOT / "scripts/blocked_terms.py")
    compiler = load_script("compile_native_lexicon", ROOT / "scripts/compile-native-lexicon.py")

    native_py = args.lexicon_src / "native-pinyin.tsv"
    model_bytes = read_model_bytes(args.model)
    char2id = read_model_char2id(model_bytes)
    uses = read_tone_uses(args.lexicon_src / "tone-uses.tsv")
    syl = SyllableTable.from_native_pinyin(native_py, char2id, args.converter, uses[0])
    valid_syls = set(syl.trad) | set(syl.simp)
    t_mask, s_mask = extract_tone_masks(native_py, valid_syls)

    # Build PREJT and purge any blocked (never-volunteer) words so PREJT never volunteers them
    prejt = PhoneticRelativeJumpTable.from_meowpuut_sources(
        ROOT, syl_table=syl, native_pinyin_tsv=native_py, common_words=args.common_words, uses=uses,
    )
    purged_blocked = 0
    for (sc, py_key), bucket in list(prejt._buckets.items()):
        tbl = syl.trad if sc == "t" else syl.simp
        syls = py_key.split(" ")
        kept = []
        for ranks, tier, tones in bucket:
            word = "".join(tbl[s][r][0] for s, r in zip(syls, ranks))
            if blocked.zh_hit(word):
                purged_blocked += 1
                continue
            kept.append((ranks, tier, tones))
        if kept:
            prejt._buckets[(sc, py_key)] = kept
        else:
            del prejt._buckets[(sc, py_key)]

    en = CompactEnglishTable.from_meowpuut(ROOT)
    ja = CompactJapaneseTable.from_meowpuut(ROOT)

    s0_syl = encode_syllable_v3_section(syl, t_mask, s_mask, uses) + most_used_by_initial(syl, uses)
    s1_prejt, p_st = encode_prejt_v2_section(prejt, syl, t_mask, s_mask)
    s2_jpn, jp_st = encode_jianpin_section(native_py, valid_syls, blocked, compiler)
    s3_zhy, zh_st = encode_zhuyin_map_section(valid_syls, compiler)
    s4_ns, ns_st = encode_nosuggest_section(native_py)
    s5_en, en_st = encode_latin_and_english_section(ROOT / "DataSources/mimo-latin/latin.tsv", en)
    s6_ja = encode_japanese_v2_section(ja)
    s7_emo, emo_st = encode_emoji_section(args.lexicon_src / "associations.json")

    tab_v3 = bytearray(MAGIC_TAB)
    secs = (s0_syl, s1_prejt, s2_jpn, s3_zhy, s4_ns, s5_en, s6_ja, s7_emo)
    tab_v3 += struct.pack("<8I", *(len(s) for s in secs))
    for s in secs:
        tab_v3 += s

    delta_bytes = read_model_bytes(args.delta) if args.delta and args.delta.exists() else b""

    # Align sections to 8 bytes inside MEOWNANO-BASE-1 container for zero-copy mmap safety
    def align8(n: int) -> int:
        return (n + 7) & ~7

    off_model = 40
    off_tables = align8(off_model + len(model_bytes))
    off_delta = align8(off_tables + len(tab_v3))

    out = bytearray(MAGIC_BASE)
    out += struct.pack("<IIIIII", off_model, len(model_bytes), off_tables, len(tab_v3), off_delta, len(delta_bytes))
    out += model_bytes
    out += b"\x00" * (off_tables - len(out))
    out += tab_v3
    out += b"\x00" * (off_delta - len(out))
    out += delta_bytes

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(bytes(out))

    print(
        f"Packed {args.out} ({len(out)/1e6:.3f} MB REAL UNCOMPRESSED DISK!) in {time.perf_counter()-t0:.2f}s:\n"
        f"  MEOWNANO-V2 INT4 Core:            {len(model_bytes)/1e6:6.3f} MB\n"
        f"  MEOWTAB-V7 Unified Tables:        {len(tab_v3)/1e6:6.3f} MB\n"
        f"    Sec0 SyllableTable (+tones):    {len(s0_syl)/1e3:6.1f} KB\n"
        f"    Sec1 PREJT v2 (purged {purged_blocked} blk): {len(s1_prejt)/1e6:6.3f} MB (keys={p_st['unique_py_keys']:,}, max_b={p_st['max_bucket_cnt']})\n"
        f"    Sec2 Jianpin ({jp_st['words']:,} words):   {len(s2_jpn)/1e3:6.1f} KB (keys={jp_st['keys']:,}, max_b={jp_st['max_c']})\n"
        f"    Sec3 Zhuyin Map ({zh_st['full']} syls):   {len(s3_zhy)/1e3:6.1f} KB\n"
        f"    Sec4 NoSuggest ({ns_st['sub']}+{ns_st['whole']}):     {len(s4_ns)/1e3:6.1f} KB (exact={ns_st['exact']})\n"
        f"    Sec5 Latin ({en_st['latin']}) + 25k EN:  {len(s5_en)/1e3:6.1f} KB\n"
        f"    Sec6 Mixed Japanese (21.4k):    {len(s6_ja)/1e3:6.1f} KB\n"
        f"    Sec7 Emoji Triggers ({emo_st['keys']:,}):   {len(s7_emo)/1e3:6.1f} KB\n"
        f"  MEOWDLTA-V1 2026w51 Hot-Delta:    {len(delta_bytes)/1e3:6.1f} KB\n"
        f"  --------------------------------------------------------------\n"
        f"  SINGLE-FILE mimo_base.bin TOTAL:  {len(out)/1e6:.3f} MB (replaces 124.4 MB legacy!)"
    )


if __name__ == "__main__":
    main()
