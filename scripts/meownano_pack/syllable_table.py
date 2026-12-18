#!/usr/bin/env python3
"""Compact single-character syllable-to-Hanzi lookup table for lexicon-free neural IME.

Extracts strictly single-character readings (ZERO multi-character words, ZERO bigrams)
from Meowpuut-Core's native-pinyin.tsv, builds separate Traditional/Simplified candidate
lists per bare pinyin syllable, and reports exact compact binary footprint.
"""
from __future__ import annotations

import json
import re
import struct
import subprocess
from collections import Counter, defaultdict
from pathlib import Path

HAN_CHAR = re.compile(r"^[㐀-䶿一-鿿]$")
KANJI_PINYIN = Path(__file__).resolve().parents[2] / "DataSources/mimo-jp/kanji-pinyin.tsv"


def simplified_forms(converter: Path, chars: list[str]) -> dict[str, str]:
    """Each character through the platform converter (scripts/ConvertScript.swift), Traditional to Simplified."""
    out = subprocess.run(
        [str(converter)], input="\n".join(chars) + "\n", text=True, capture_output=True, check=True
    ).stdout.splitlines()
    if len(out) != len(chars):
        raise ValueError(f"converter returned {len(out)} lines for {len(chars)} characters")
    return dict(zip(chars, out))


class SyllableTable:
    """Maps (script, bare_syllable) -> list[(char, char_id, prior_weight, log_p_syl_given_char)]."""

    def __init__(
        self,
        trad_map: dict[str, list[tuple[str, int, int, float]]],
        simp_map: dict[str, list[tuple[str, int, int, float]]],
        char2id: dict[str, int],
        simp_trad_forms: frozenset[str] = frozenset(),
    ):
        self.trad = trad_map
        self.simp = simp_map
        self.char2id = char2id
        # Characters of the Simplified lists that are Traditional forms; the runtime ranks candidates holding
        # them after the rest in Simplified mode.
        self.simp_trad_forms = simp_trad_forms

    def candidates(self, script: str, syllable: str, top_k: int | None = None) -> list[tuple[str, int, int, float]]:
        tbl = self.trad if script == "t" else self.simp
        cands = tbl.get(syllable, [])
        return cands[:top_k] if top_k is not None else cands

    def exact_compact_bytes(self) -> int:
        """Exact byte size of a packed binary syllable table:
        Header (16B) + syllable index (415 * 8B) + posting entries:
        each unique (syllable, char_id) entry = uint16 char_id (13 bits) + script_mask (2 bits) + flag (1 bit) = 2 bytes,
        plus 1 byte quantized log P(syllable | char) emission likelihood = 3 bytes/entry.
        """
        unique_pairs: dict[tuple[str, int], int] = {}
        for syl, rows in self.trad.items():
            for _, cid, _, _ in rows:
                unique_pairs[(syl, cid)] = unique_pairs.get((syl, cid), 0) | 1
        for syl, rows in self.simp.items():
            for _, cid, _, _ in rows:
                unique_pairs[(syl, cid)] = unique_pairs.get((syl, cid), 0) | 2
        syllables = set(self.trad) | set(self.simp)
        return 16 + sum(len(s) + 1 + 4 for s in syllables) + len(unique_pairs) * 3

    def stats(self) -> dict:
        t_counts = [len(v) for v in self.trad.values()]
        s_counts = [len(v) for v in self.simp.values()]
        return {
            "syllables_trad": len(self.trad),
            "syllables_simp": len(self.simp),
            "avg_cands_trad": round(sum(t_counts) / max(1, len(t_counts)), 2),
            "max_cands_trad": max(t_counts, default=0),
            "avg_cands_simp": round(sum(s_counts) / max(1, len(s_counts)), 2),
            "max_cands_simp": max(s_counts, default=0),
            "compact_bytes": self.exact_compact_bytes(),
        }

    @classmethod
    def from_native_pinyin(
        cls,
        native_pinyin_tsv: Path,
        char2id: dict[str, int],
        converter: Path,
        min_weight: int = 0,
    ) -> "SyllableTable":
        trad_best: dict[str, dict[str, int]] = defaultdict(dict)
        simp_best: dict[str, dict[str, int]] = defaultdict(dict)
        # Accumulate empirical word-context frequency mass per (char, syllable) from exact
        # non-abbreviated multi-char readings in native-pinyin.tsv. This simultaneously:
        #   1) Recovers one-to-many Traditional chars absent from single-char rows (週/麵/複/製/誌/游/杰/讚/髮/...)
        #   2) Replaces archaic single-char polyphone weights (e.g. 癌/yan > 癌/ai, 吃/ji) with true modern P(syl | char)!
        trad_word_mass: dict[str, dict[str, float]] = defaultdict(lambda: defaultdict(float))
        simp_word_mass: dict[str, dict[str, float]] = defaultdict(lambda: defaultdict(float))
        tone_split = re.compile(r"[1-5]")

        import math

        # First pass: collect single-char rows (which define the exact set of ~415 valid full Pinyin syllables).
        # Second pass: scan full-pinyin multi-char words ONLY where every syllable is a valid full Pinyin
        # syllable (excluding initialisms like `a4g4z4` where `g`/`z` are initials, not full syllables!).
        multi_rows: list[tuple[str, str, str, str, int]] = []
        simp_mapped_chars: set[str] = set()
        simp_forms_of: dict[str, set[str]] = defaultdict(set)
        trad_word_chars: set[str] = set()
        with open(native_pinyin_tsv, "r", encoding="utf-8") as f:
            first = True
            for line in f:
                if first:
                    first = False
                    if line.startswith("MEOWPUUT-"):
                        continue
                parts = line.rstrip("\n").split("\t")
                if len(parts) < 5:
                    continue
                bare, numbered, hant, hans, w_str = parts[:5]
                if " " in bare:
                    continue
                w = int(w_str)
                if w < min_weight:
                    continue

                if len(hant) == 1 and len(hans) == 1:
                    if not HAN_CHAR.match(hant) or not HAN_CHAR.match(hans):
                        continue
                    if hant != hans:
                        simp_mapped_chars.add(hans)
                        simp_forms_of[hant].add(hans)
                    if hant in char2id and w > trad_best[bare].get(hant, -1):
                        trad_best[bare][hant] = w
                    if hans in char2id and w > simp_best[bare].get(hans, -1):
                        simp_best[bare][hans] = w
                elif 2 <= len(hant) <= 10 and len(hant) == len(hans):
                    multi_rows.append((bare, numbered, hant, hans, w))

        valid_syls = set(trad_best) | set(simp_best)
        # Some rows pair a Simplified word with a different Traditional word of the same meaning
        # (骑行环岛 / 單車環島, 矯形鞋墊 / 矯正鞋墊): the reading is the Simplified word's. A Traditional
        # character takes a syllable only when the platform converter (scripts/ConvertScript.swift)
        # turns it into the Simplified character beside it, or the data's own single-character rows
        # pair the two or give it that reading; otherwise 車 lands under `xing` and 正 too.
        to_simplified = simplified_forms(
            converter, sorted({t for _, _, hant, hans, _ in multi_rows for t, s in zip(hant, hans) if t != s})
        )
        single_forms = {ch_t: frozenset(forms) for ch_t, forms in simp_forms_of.items()}
        single_trad = {sy: frozenset(chs) for sy, chs in trad_best.items()}
        for bare, numbered, hant, hans, w in multi_rows:
            syls = [s for s in tone_split.split(numbered) if s]
            if len(syls) != len(hant) or "".join(syls) != bare:
                continue
            if not all(sy in valid_syls for sy in syls):
                continue
            mass = math.exp(min(10.0, (w - 3000.0) / 900.0))
            for ch_t, ch_s, sy in zip(hant, hans, syls):
                reads = (
                    ch_t == ch_s
                    or to_simplified[ch_t] == ch_s
                    or ch_s in single_forms.get(ch_t, ())
                    or ch_t in single_trad.get(sy, ())
                )
                if reads and ch_t != ch_s:
                    simp_mapped_chars.add(ch_s)
                    simp_forms_of[ch_t].add(ch_s)
                if reads and ch_t in char2id and HAN_CHAR.match(ch_t):
                    trad_word_chars.add(ch_t)
                    trad_word_mass[sy][ch_t] += mass
                    if ch_t not in trad_best[sy]:
                        trad_best[sy][ch_t] = max(2000, w)
                if ch_s in char2id and HAN_CHAR.match(ch_s):
                    simp_word_mass[sy][ch_s] += mass
                    if ch_s not in simp_best[sy]:
                        simp_best[sy][ch_s] = max(2000, w)

        # Japanese new forms (図 for 圖, 黒 for 黑) are listed as rare characters, and once in the lists the model
        # composes Japanese spellings from them (図書館 for tushuguan). A new form leaves the Chinese lists
        # when it is not the Simplified form of its old form and no Chinese word uses it with that reading.
        new_forms = []
        for line in KANJI_PINYIN.read_text(encoding="utf-8").splitlines():
            if not line.startswith("#"):
                kanji, sy, _route, old = line.split("\t")
                if old and old != kanji:
                    new_forms.append((kanji, sy, old))
        old_simplified = simplified_forms(converter, sorted({o for _, _, old in new_forms for o in old}))
        for kanji, sy, old in new_forms:
            if any(old_simplified[o] == kanji for o in old):
                continue
            for best, word_mass in ((trad_best, trad_word_mass), (simp_best, simp_word_mass)):
                if kanji in best.get(sy, {}) and word_mass[sy][kanji] == 0.0:
                    del best[sy][kanji]
                    word_mass[sy].pop(kanji, None)

        # Exclude strictly Simplified-only variants (e.g. `学` from `學/学`, `国` from `國/国`)
        # whose Traditional word-mass is negligible (< 0.5% of Simplified mass), while keeping
        # dual-script characters genuinely used in Traditional (`台`, `后`, `面`, `里`, `表`, `干`).
        char_trad_tot: dict[str, float] = defaultdict(float)
        char_simp_tot: dict[str, float] = defaultdict(float)
        for sy, smap in trad_word_mass.items():
            for ch, m in smap.items():
                char_trad_tot[ch] += m
        for sy, smap in simp_word_mass.items():
            for ch, m in smap.items():
                char_simp_tot[ch] += m
        pure_simp_only = {
            ch
            for ch in simp_mapped_chars
            if ch not in trad_word_chars
            or (char_simp_tot[ch] > 0.0 and char_trad_tot[ch] < 0.005 * char_simp_tot[ch])
        }
        for sy, chs in trad_best.items():
            for ch in list(chs):
                if ch in pure_simp_only and len(chs) > 1:
                    del chs[ch]
                    if sy in trad_word_mass:
                        trad_word_mass[sy].pop(ch, None)

        # Ground Mainland Simplified (`simp`) polyphone priors directly in DataSources/mimo-sc/mimo-sc.json
        # (348,780 pure Mainland Putonghua entries from pinyin-pro) when present, preventing Taiwan MOE
        # multi-char entries in native-pinyin.tsv from inverting Mainland readings (癌/ai, 垃/la, 圾/ji,
        # 蜗/wo, 酵/jiao, 血/xue, 液/ye, 暂/zan). All alternative readings remain reachable via Laplace floor.
        mimo_sc_path = native_pinyin_tsv.resolve().parents[2] / "DataSources/mimo-sc/mimo-sc.json"
        if mimo_sc_path.exists():
            sc_char_mass: dict[str, dict[str, float]] = defaultdict(lambda: defaultdict(float))
            sc_data = json.loads(mimo_sc_path.read_text(encoding="utf-8"))
            for word, py_str, prob in sc_data.get("entries", ()):
                syls = [tone_split.sub("", s) for s in py_str.split()]
                if len(word) != len(syls):
                    continue
                for ch_s, sy in zip(word, syls):
                    if ch_s in char2id and sy in valid_syls:
                        sc_char_mass[ch_s][sy] += float(prob)
            # Replace simp_word_mass for any character covered by mimo-sc and keep primary reading weight dominant
            for ch_s, smap in sc_char_mass.items():
                tot = sum(smap.values())
                if tot <= 0.0:
                    continue
                # Clear mixed-origin mass for this char across all syllables, then write clean Mainland mass
                max_w = 0
                for sy in list(simp_best):
                    if ch_s in simp_best[sy]:
                        max_w = max(max_w, simp_best[sy][ch_s])
                        if sy in simp_word_mass and ch_s in simp_word_mass[sy]:
                            simp_word_mass[sy][ch_s] = 0.0
                for sy, m_val in smap.items():
                    simp_word_mass[sy][ch_s] = m_val
                    if ch_s not in simp_best[sy]:
                        simp_best[sy][ch_s] = max(2000, int(max_w * 0.8))
                # Ensure dominant Mainland reading (>50% probability) ranks above Taiwan-only readings
                best_sy, best_m = max(smap.items(), key=lambda kv: kv[1])
                if best_m / tot >= 0.5 and simp_best[best_sy].get(ch_s, 0) <= max_w:
                    simp_best[best_sy][ch_s] = max_w + 50

            # Simplified-side counterpart of `pure_simp_only`, after the grounding above: a Traditional form of a
            # different Simplified character that Mainland words almost never use (< 0.5% of its Simplified
            # counterparts' uses, the same bar as `pure_simp_only`): `們`/们, `車`/车 (only in two chess idioms),
            # but not `著`/着 or `乾`/干. Traditional-only rows of native-pinyin.tsv repeat their Traditional
            # spelling in the `hans` column (`men 們 們`), so such forms sit in the Simplified lists. They stay
            # reachable there and are only flagged: Simplified mode ranks a candidate holding one after the rest.
            # Only multi-character words count: mimo-sc's single-character rows list every CJK character.
            sc_uses = Counter(ch for word, _py, _p in sc_data.get("entries", ()) if len(word) > 1 for ch in word)
            simp_trad_forms = frozenset(
                ch
                for chs in simp_best.values()
                for ch in chs
                if ch in simp_forms_of and sc_uses[ch] < 0.005 * sum(sc_uses[f] for f in simp_forms_of[ch])
            )
        else:
            simp_trad_forms = frozenset()

        # Compute Bayesian emission log P(syllable | char) using true word-aligned frequency mass
        # whenever a character appears in multi-char words (fixes archaic 癌/yan, 吃/ji, 姊/jie!),
        # falling back to single-char softmax (tau=1000) only for chars with zero word evidence.
        def build_map(
            best_by_syl: dict[str, dict[str, int]],
            word_mass: dict[str, dict[str, float]],
        ) -> dict[str, list[tuple[str, int, int, float]]]:
            char_readings: dict[str, list[tuple[str, int, float]]] = defaultdict(list)
            for syl, chs in best_by_syl.items():
                wm_syl = word_mass.get(syl)
                for ch, w in chs.items():
                    m_val = wm_syl.get(ch, 0.0) if wm_syl else 0.0
                    char_readings[ch].append((syl, w, m_val))

            log_emit: dict[tuple[str, str], float] = {}
            tau = 1000.0
            for ch, rlist in char_readings.items():
                if len(rlist) == 1:
                    log_emit[(rlist[0][0], ch)] = 0.0
                    continue
                tot_wm = sum(m for _, _, m in rlist)
                if tot_wm > 0.0:
                    # Add tiny Laplace floor (1e-4 * tot_wm) so rare valid readings remain reachable
                    eps = 1e-4 * tot_wm
                    z = tot_wm + eps * len(rlist)
                    for syl, _w, m_val in rlist:
                        lp = max(-12.0, math.log(max((m_val + eps) / z, 1e-9)))
                        log_emit[(syl, ch)] = round(lp * 20.0) / 20.0
                else:
                    mx = max(w for _, w, _ in rlist)
                    exps = [(syl, math.exp((w - mx) / tau)) for syl, w, _ in rlist]
                    z = sum(e for _, e in exps)
                    for syl, e in exps:
                        lp = max(-12.0, math.log(max(e / z, 1e-9)))
                        log_emit[(syl, ch)] = round(lp * 20.0) / 20.0

            return {
                syl: sorted(
                    ((ch, char2id[ch], w, log_emit[(syl, ch)]) for ch, w in chs.items()),
                    key=lambda x: (-x[2], x[1]),
                )
                for syl, chs in best_by_syl.items()
            }

        return cls(
            build_map(trad_best, trad_word_mass), build_map(simp_best, simp_word_mass), char2id, simp_trad_forms
        )


if __name__ == "__main__":
    import sys

    root = Path(__file__).resolve().parents[2]
    nlm_bin = root / ".build/lexicon-v11/mimo_nlm.bin"
    b = nlm_bin.read_bytes()
    _, _, V, *_ = struct.unpack("<12sIIIIfIIII16s", b[:64])
    vocab = struct.unpack(f"<{V}I", b[64 : 64 + 4 * V])
    char2id = {chr(cp): idx for idx, cp in enumerate(vocab) if idx >= 3 and cp > 0}
    tbl = SyllableTable.from_native_pinyin(root / ".build/lexicon-v11/native-pinyin.tsv", char2id, Path(sys.argv[1]))
    print(json.dumps(tbl.stats(), indent=2, ensure_ascii=False))
