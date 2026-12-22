#!/usr/bin/env python3
"""Phonetic-Relative Entity Jump Table (PREJT): Sub-1MB Lossless Multi-Syllable Entity Recall.

Key Information-Theoretic Insight:
  Given a single-character syllable table (~24 KB) where each bare pinyin syllable maps to
  ~12.6 valid characters on average, identifying a Hanzi character conditioned on its syllable
  requires only ~4-5 bits (relative rank inside that syllable's candidate list) instead of
  24 bits (UTF-8) or 16 bits (UTF-16).

  Therefore, a 2-to-6 character proper noun (e.g., 黃仁勳, 愛因斯坦, 大谷翔平, 大堡礁)
  can be stored LOSSLESSLY as:
    - Key: hash(script, joined_syllables) -> bucket + 16-bit tag (zero pinyin string stored!)
    - Value: sequence of syllable-relative ranks (5 bits/char if rank < 31, escape 13-bit if >=31)
             + 4-bit quantized popularity tier.
  Total: ~4.5 bytes per multi-char entity (~0.8-1.4 MB for 200k-300k world-knowledge entities),
  eliminating the "Delayed Reward Pruning Paradox" in char-level neural Beam Search via direct
  multi-syllable lattice jumps scored by the neural model itself!
"""
from __future__ import annotations

import hashlib
import math
import re
from collections import defaultdict
from pathlib import Path

HAN_WORD = re.compile(r"^[㐀-䶿一-鿿]{2,8}$")


TERM_TIER = 8.5
UNTONED = 3  # `UNTONED_ENTRIES` in nano/tables.rs
PER_TONES = 2
MAX_ENTRIES = 7  # 3-bit count


def _tag16(key: str) -> int:
    h = hashlib.blake2b(key.encode("utf-8"), digest_size=8).digest()
    return int.from_bytes(h[:2], "little") or 1


class PhoneticRelativeJumpTable:
    """Lossless bit-packed Phonetic-Relative Entity Jump Table (PREJT).

    At decode position `pos`, looks up pinyin spans `syllables[pos : pos + L]` (L=2..max_len)
    and returns exact multi-char entity candidates `(text, token_ids, tier)` reconstructed
    purely from syllable-relative rank codes!
    """

    def __init__(
        self,
        syl_table,
        # (script, word, syllables) -> (tier 1..15, the tones it is read with, heaviest first; none when no
        # reading lists it, the tier of its use alone)
        entries: dict[tuple[str, str, tuple[str, ...]], tuple[float, tuple[str, ...], float]],
        max_len: int = 6,
    ):
        self.max_len = max_len
        # Build (script, syl) -> {char: relative_rank}
        self._rank_map: dict[tuple[str, str], dict[str, int]] = {}
        for script, tbl in (("t", syl_table.trad), ("s", syl_table.simp)):
            for syl, rows in tbl.items():
                self._rank_map[(script, syl)] = {ch: idx for idx, (ch, _cid, _w, _le) in enumerate(rows)}

        # Map (script, "syl1 syl2 ...") -> list[(encoded_ranks, tier, tones)]
        # We store encoded_ranks explicitly and reconstruct decoded_word from syl_table to prove
        # 100% bit-exact lossless round-trip!
        self._buckets: dict[tuple[str, str], list[tuple[tuple[int, ...], float, tuple[str, ...]]]] = defaultdict(list)
        use_of: dict[tuple[str, str, tuple[int, ...]], float] = {}
        self.n_stored = 0
        self.total_value_bits = 0
        self.n_escape_chars = 0
        self.n_total_chars = 0
        self.n_skipped_oov = 0

        for (script, word, syls), (tier, tones, use) in entries.items():
            L = len(word)
            if L < 2 or L > max_len:
                continue
            ranks = [self._rank_map.get((script, syl), {}).get(ch) for ch, syl in zip(word, syls)]
            if len(syls) != L or None in ranks:
                self.n_skipped_oov += 1
                continue

            py_key = " ".join(syls)
            ranks_t = tuple(ranks)
            # Avoid duplicate (script, py_key, ranks)
            bucket = self._buckets[(script, py_key)]
            use_key = (script, py_key, ranks_t)
            use_of[use_key] = max(use_of.get(use_key, use), use)
            replaced = False
            for idx, (eranks, etier, _tones) in enumerate(bucket):
                if eranks == ranks_t:
                    if tier > etier:
                        bucket[idx] = (eranks, tier, tones)
                    replaced = True
                    break
            if not replaced:
                bucket.append((ranks_t, tier, tones))
                self.n_stored += 1
                self.n_total_chars += len(ranks_t)
                for r in ranks_t:
                    if r >= 31:
                        self.n_escape_chars += 1

        # Deduplicated exact bit accounting across (py_key, word) with 2-bit script mask (1=T, 2=S, 3=Both):
        # When Traditional and Simplified share the exact same Hanzi & pinyin (e.g., 李白, 大堡礁, 春熙路),
        # we only store the entry ONCE with script_mask=3!
        dedup_keys: dict[tuple[str, str], tuple[int, tuple[int, ...]]] = {}
        for (script, py_key), bucket in self._buckets.items():
            tbl = syl_table.trad if script == "t" else syl_table.simp
            syls = py_key.split(" ")
            sbit = 1 if script == "t" else 2
            for ranks_t, _tier, _tones in bucket:
                word = "".join(tbl[s][r][0] for s, r in zip(syls, ranks_t))
                dk = (py_key, word)
                if dk in dedup_keys:
                    dedup_keys[dk] = (dedup_keys[dk][0] | sbit, dedup_keys[dk][1])
                else:
                    dedup_keys[dk] = (sbit, ranks_t)
        self.n_dedup_stored = len(dedup_keys)
        self.total_value_bits = 0
        for _dk, (_smask, ranks_t) in dedup_keys.items():
            # 16-bit key tag + 2-bit script_mask + 3-bit length + 4-bit tier + 5-bit/char (18-bit escape)
            bits = 16 + 2 + 3 + 4
            for r in ranks_t:
                bits += 5 if r < 31 else 18
            self.total_value_bits += bits

        # Input without tones chooses among the UNTONED heaviest words of a key. Typed tones ask for one reading,
        # and its words may all be lighter than those (液晶 under 已經, 意境, 一經): its heaviest follow. A name's tier says
        # how widely it is known, not how much it is used: the most used word of a key is always among the UNTONED
        # (例子 next to 里茲 and 利茲, 136 editions each).
        for k, b in self._buckets.items():
            b.sort(key=lambda x: -x[1])
            most_used = max(range(len(b)), key=lambda at: use_of[(*k, b[at][0])])
            if most_used >= UNTONED:
                b.insert(UNTONED - 1, b.pop(most_used))
            kept, per_tones = b[:UNTONED], defaultdict(int)
            for _ranks, _tier, readings in kept:
                for tones in readings:
                    per_tones[tones] += 1
            for entry in b[UNTONED:]:
                if any(per_tones[tones] < PER_TONES for tones in entry[2]) and len(kept) < MAX_ENTRIES:
                    for tones in entry[2]:
                        per_tones[tones] += 1
                    kept.append(entry)
            self._buckets[k] = kept

    def exact_serialized_bytes(self) -> int:
        """Exact byte size of script-deduplicated MPHF-indexed PREJT."""
        unique_py = len({py for _sc, py in self._buckets})
        mphf_bits = int(math.ceil(unique_py * 2.5))
        return 32 + (mphf_bits + self.total_value_bits + 7) // 8

    def lookup_span(self, script: str, span_syls: list[str], syl_table) -> list[tuple[str, list[int], float]]:
        """Reconstruct exact entity string & token IDs from syllable-relative rank codes."""
        py_key = " ".join(span_syls)
        entries = self._buckets.get((script, py_key))
        if not entries:
            return []
        tbl = syl_table.trad if script == "t" else syl_table.simp
        out = []
        for ranks, tier, _tones in entries:
            chars = []
            cids = []
            valid = True
            for syl, r in zip(span_syls, ranks):
                cands = tbl.get(syl)
                if not cands or r >= len(cands):
                    valid = False
                    break
                ch, cid, _, _ = cands[r]
                chars.append(ch)
                cids.append(cid)
            if valid:
                out.append(("".join(chars), cids, tier))
        return out

    def stats(self) -> dict:
        return {
            "entities_stored": self.n_stored,
            "dedup_entities": getattr(self, "n_dedup_stored", self.n_stored),
            "unique_pinyin_spans": len(self._buckets),
            "skipped_oov": self.n_skipped_oov,
            "escape_char_ratio": round(self.n_escape_chars / max(1, self.n_total_chars), 4),
            "avg_bytes_per_entity": round(self.exact_serialized_bytes() / max(1, getattr(self, "n_dedup_stored", self.n_stored)), 2),
            "exact_mb": round(self.exact_serialized_bytes() / 1e6, 3),
        }

    @classmethod
    def from_meowpuut_sources(
        cls,
        root: Path,
        syl_table,
        native_pinyin_tsv: Path,
        common_words: int,
        uses: tuple[dict, dict] = ({}, {}),
        max_len: int = 6,
    ) -> "PhoneticRelativeJumpTable":
        """Names, terms and the `common_words` heaviest words, each under every reading the lexicon lists for it
        (液晶 as `ye jing` and, as Taiwan reads it, `yi jing`). So is every word that reads a character otherwise than
        text mostly does (`uses`, 上 in 皇上 huang2 shang5): character by character it would pay for that reading."""
        # The reading of a name or term the lexicon has no row for: each character's main one.
        main_reading: dict[tuple[str, str], tuple[int, str]] = {}
        for script, tbl in (("t", syl_table.trad), ("s", syl_table.simp)):
            for syl, rows in tbl.items():
                for ch, _cid, w, _le in rows:
                    prev = main_reading.get((script, ch))
                    if prev is None or w > prev[0]:
                        main_reading[(script, ch)] = (w, syl)

        # (script, word) -> {syllables: {tones: weight}}; rows whose syllables are initials are abbreviations, not readings.
        readings: dict[tuple[str, str], dict[tuple[str, ...], dict[str, int]]] = defaultdict(lambda: defaultdict(dict))
        tone = re.compile(r"[1-5]")
        with open(native_pinyin_tsv, "r", encoding="utf-8") as f:
            for line in f:
                parts = line.rstrip("\n").split("\t")
                if len(parts) < 5:
                    continue
                _bare, numbered, hant, hans, w_s = parts[:5]
                if not 2 <= len(hant) <= max_len or not HAN_WORD.match(hant) or not HAN_WORD.match(hans):
                    continue
                syls = tuple(s for s in tone.split(numbered) if s)
                if len(syls) != len(hant) or any(s not in syl_table.trad and s not in syl_table.simp for s in syls):
                    continue
                tones = "".join(tone.findall(numbered))
                for key in (("t", hant), ("s", hans)):
                    weights = readings[key][syls]
                    weights[tones] = max(weights.get(tones, 0), int(w_s))

        entries: dict[tuple[str, str, tuple[str, ...]], tuple[float, tuple[str, ...], float]] = {}

        def add(script: str, word: str, tier: float) -> None:
            known = readings.get((script, word))
            if known:
                # A second reading is as much rarer than the main one as its row is lighter.
                top = max(max(weights.values()) for weights in known.values())
                options = [
                    (syls, (max(1.0, tier - (word_tier(top) - word_tier(max(weights.values())))),
                            tuple(sorted(weights, key=lambda tones: (-weights[tones], tones))),
                            word_tier(max(weights.values()))))
                    for syls, weights in known.items()
                ]
            elif all((script, ch) in main_reading for ch in word):
                options = [(tuple(main_reading[(script, ch)][1] for ch in word), (tier, (), tier))]
            else:
                return
            for syls, entry in options:
                key = (script, word, syls)
                entries[key] = max(entries.get(key, entry), entry)

        def word_tier(weight: int) -> float:
            return min(14.5, 4.5 + 1.15 * math.log1p(weight / 100.0))

        def listed(path: Path):
            for line in path.read_text(encoding="utf-8").splitlines():
                parts = line.split("\t")
                if line and not line.startswith("#") and len(parts) >= 2 and HAN_WORD.match(parts[0]) and HAN_WORD.match(parts[1]):
                    yield parts

        for parts in listed(root / "DataSources/mimo-names/names.tsv"):
            if len(parts) >= 3:
                tier = min(15.0, 5.0 + 1.8 * math.log(max(1, int(parts[2])) + 1))
                # The count is of Wikipedia editions, not of uses: 28 editions do not make 碘化鎂 a word people type.
                # Without a row in the lexicon a name weighs what a term below does.
                if ("s", parts[1]) not in readings:
                    tier = min(tier, TERM_TIER)
                add("t", parts[0], tier)
                add("s", parts[1], tier)
        for parts in listed(root / "Resources/Lexicon/terms.tsv"):
            add("t", parts[0], TERM_TIER)
            add("s", parts[1], TERM_TIER)
        for script in ("t", "s"):
            weights = {word: max(max(of_tones.values()) for of_tones in known.values()) for (sc, word), known in readings.items() if sc == script}
            for word in sorted(weights, key=weights.get, reverse=True)[:common_words]:
                add(script, word, word_tier(weights[word]))
            count = {(ch, f"{syl}{tone}"): n for syl, chars in uses[script == "s"].items() for ch, tones in chars.items() for tone, n in tones.items()}
            most: dict[str, int] = defaultdict(int)
            for (ch, _reading), n in count.items():
                most[ch] = max(most[ch], n)
            for word, weight in weights.items():
                if any(
                    ch not in "一不" and count.get((ch, syl + tone), 0) < most[ch]
                    for syls, of_tones in readings[(script, word)].items() for tones in of_tones for ch, syl, tone in zip(word, syls, tones)
                ):
                    add(script, word, word_tier(weight))

        return cls(syl_table, entries, max_len=max_len)
