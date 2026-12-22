#!/usr/bin/env python3
"""Build the reference sets of the IME audit (crates/meowpuut-ime-audit) from cited sources.

Usage:
  python3 -I scripts/ime-audit-refs.py --unihan <dir with Unihan_*.txt> --out <dir>
      [--moe4808 moe4808.tsv] [--moe-readings moe_char_readings.tsv]
      [--subtlex subtlex_ch_wf.tsv --cedict cedict.tsv --words 20000]

Without the MOE files this writes what may be redistributed (Tests/ime-audit, Unicode-3.0): 通用规范汉字表
(Unihan kTGH; 一级 = positions 1-3500) with 通用规范汉字字典 readings (kTGHZ2013) and kMandarin, the Big5
常用字 (kBigFive A440-C67E) as the Traditional set, kHanyuPinlu reading counts and the variant mappings.
With them (kept outside the repository, see Tests/ime-audit/SOURCE.md) the Traditional set is 教育部《常用
國字標準字體表》 and Zhuyin readings are those of 教育部《國語辭典簡編本》.

Output: characters.tsv  char, sets, readings per scheme and script (pinyin_hans, pinyin_hant, zhuyin_hans,
                        zhuyin_hant; customary first), pinlu
        variants.tsv    char, traditional, simplified, alternates, big5
        words.tsv       simplified, traditional, syllables, count   (only with --subtlex/--cedict)
"""
import argparse
import collections
import pathlib
import re
import unicodedata

TONE = {"̄": "1", "́": "2", "̌": "3", "̀": "4"}
SYLLABLE = re.compile(r"[a-z]+[1-5]")


def numbered(pinyin):
    """bā -> ba1, lǜ -> lv4, de -> de5, ê̄ -> eh1; None when it is not one syllable."""
    tone, letters = "5", []
    for ch in unicodedata.normalize("NFD", pinyin.strip().lower()):
        if ch in TONE:
            tone = TONE[ch]
        elif ch == "̈":
            letters[-1] = "v"
        elif ch == "̂":
            letters[-1] = "eh"
        else:
            letters.append(ch)
    text = "".join(letters) + tone
    return text if SYLLABLE.fullmatch(text) else None


def unihan(directory):
    fields = collections.defaultdict(dict)
    for path in sorted(pathlib.Path(directory).glob("Unihan_*.txt")):
        for line in path.read_text(encoding="utf-8").splitlines():
            if not line.startswith("U+"):
                continue
            code, key, value = line.split("\t", 2)
            fields[chr(int(code[2:], 16))][key] = value
    return fields


def code_points(value):
    return "".join(chr(int(v.split("<")[0][2:], 16)) for v in value.split())


def unique(items):
    return list(dict.fromkeys(items))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--unihan", required=True)
    p.add_argument("--out", required=True)
    p.add_argument("--moe4808")
    p.add_argument("--moe-readings")
    p.add_argument("--subtlex")
    p.add_argument("--cedict")
    p.add_argument("--words", type=int, default=20000)
    a = p.parse_args()
    out = pathlib.Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    u = unihan(a.unihan)

    tgh = {}
    for ch, f in u.items():
        if "kTGH" in f:
            tgh[ch] = min(int(v.split(":")[1]) for v in f["kTGH"].split())
    assert len(tgh) == 8105, len(tgh)
    if a.moe4808:
        rows = [l.split("\t") for l in pathlib.Path(a.moe4808).read_text(encoding="utf-8").splitlines() if l]
        hant = {ch for _, ch in rows}
        assert len(hant) == 4808, len(hant)
    else:
        # A primed value (C255') is the duplicate encoding of a character Big5 holds twice.
        hant = {ch for ch, f in u.items() if "kBigFive" in f and "'" not in f["kBigFive"] and 0xA440 <= int(f["kBigFive"], 16) <= 0xC67E}
        assert len(hant) == 5401, len(hant)

    def dictionary(ch, key):
        return [numbered(r) for v in u.get(ch, {}).get(key, "").split() for r in v.split(":", 1)[1].split(",")]

    def mandarin(ch):
        return [numbered(r) for r in u.get(ch, {}).get("kMandarin", "").split()]

    def pinlu_of(ch):
        counts = {}
        for item in u.get(ch, {}).get("kHanyuPinlu", "").split():
            reading, count = re.fullmatch(r"(.+)\((\d+)\)", item).groups()
            if numbered(reading):
                counts[numbered(reading)] = counts.get(numbered(reading), 0) + int(count)
        return counts

    def traditional_of(ch):
        return code_points(u.get(ch, {}).get("kTraditionalVariant", "")) or ch

    def mainland(ch):
        """Readings to the mainland standard and the customary one. A 通用规范汉字表 character: its
        通用规范汉字字典 readings (kTGHZ2013; 著 zhù zhuó, its zhe being 着). A Traditional-only form: those of
        its Simplified form(s) it is written for, where its own sources say which (现代汉语词典 kXHC1983
        lists a Traditional form under its readings: 係 xì only, not 系 jì; 桿 gǎn, not 杆 gān)."""
        own_mandarin = [r for r in mandarin(ch) if r]
        if ch in tgh:
            readings = unique(r for r in dictionary(ch, "kTGHZ2013") if r) or own_mandarin
        else:
            own = unique(r for r in own_mandarin + dictionary(ch, "kXHC1983") + list(pinlu_of(ch)) if r)
            readings = []
            for s in code_points(u.get(ch, {}).get("kSimplifiedVariant", "")):
                if s != ch and s in tgh:
                    readings += [r for r in dictionary(s, "kTGHZ2013") if r and (not own or r in own)]
            readings = unique(readings) or own
        primary = next((r for r in own_mandarin if r in readings), readings[0] if readings else None)
        return readings, primary

    def counts(ch):
        """kHanyuPinlu reading counts; for a Traditional-only form with none of its own, those of its
        Simplified form when it is that form's only Traditional spelling (濕 ← 湿, not 齣 ← 出). None:
        not known (後 shares 后's count with 后 itself)."""
        own = pinlu_of(ch)
        if own or ch in tgh:
            return own
        simplified = [s for s in code_points(u.get(ch, {}).get("kSimplifiedVariant", "")) if s != ch]
        if len(simplified) == 1 and traditional_of(simplified[0]) == ch:
            return pinlu_of(simplified[0])
        return None

    tw, tw_partial = collections.defaultdict(list), set()
    if a.moe_readings:
        for line in pathlib.Path(a.moe_readings).read_text(encoding="utf-8").splitlines():
            ch, index, _zhuyin, pinyin = line.split("\t")
            if numbered(pinyin):
                tw[ch].append((int(index), numbered(pinyin)))
        # 簡編本 files some readings under another character (台 ㄊㄞˊ under 臺): a character whose
        # 多音排序 is not 0 alone or 1..n with n ≥ 2 has readings missing here.
        for ch, rows in tw.items():
            indexes = sorted(i for i, _ in rows)
            if indexes != [0] and (len(indexes) < 2 or indexes != list(range(1, len(indexes) + 1))):
                tw_partial.add(ch)
        tw = {ch: unique(r for _, r in sorted(rows)) for ch, rows in tw.items()}

    def taiwan(ch, cn, cn_primary):
        """Readings to the Taiwan standard (教育部《國語辭典簡編本》), None without that source."""
        if ch not in tw:
            return None
        if ch in tw_partial:
            return unique(tw[ch] + cn), cn_primary
        return tw[ch], tw[ch][0]

    lines, missing = [], []
    for ch in sorted(set(tgh) | hant):
        cn, cn_primary = mainland(ch)
        if not cn:
            missing.append(ch)
            continue
        own_tw = taiwan(ch, cn, cn_primary)
        def shared(ours, theirs):
            """Readings of `ours` the other standard has too, exactly or only in another tone (期 qī / qí)."""
            return [r for r in ours if r in theirs or (r[:-1] in {x[:-1] for x in theirs}
                    and not any(x in ours for x in theirs if x[:-1] == r[:-1]))]
        # Pinyin, Traditional output: the mainland readings this very form is written for, where Taiwan
        # reads the form so too (干 gàn is 幹; 后 hòu stays 后, 皇后).
        pinyin_hant = (shared(cn, own_tw[0]) or own_tw[0]) if own_tw else cn
        # Zhuyin, Simplified output: the Taiwan readings of the Traditional forms this character
        # stands for, where the mainland reads this character so (干 ← 干 乾 幹: gān gàn, not 乾 qián).
        forms = [taiwan(form, *mainland(form)) for form in traditional_of(ch) if form in tw]
        taiwan_readings = unique(r for got in forms for r in got[0])
        zhuyin_hans = shared(taiwan_readings, cn) or taiwan_readings or cn
        zhuyin_hant = own_tw[0] if own_tw else cn

        def ordered(readings, primary):
            primary = primary if primary in readings else next((r for r in readings if primary and r[:-1] == primary[:-1]), readings[0])
            return " ".join([primary] + [r for r in readings if r != primary])

        sets = ",".join(n for n, inside in (("TGH1", tgh.get(ch, 9999) <= 3500), ("TGH", 3500 < tgh.get(ch, 0)), ("HANT", ch in hant)) if inside)
        pinlu = counts(ch)
        lines.append("\t".join([
            ch, sets, ordered(cn, cn_primary), ordered(pinyin_hant, cn_primary),
            ordered(zhuyin_hans, own_tw[1] if own_tw else cn_primary), ordered(zhuyin_hant, own_tw[1] if own_tw else cn_primary),
            "-" if pinlu is None else " ".join(f"{r}:{n}" for r, n in sorted(pinlu.items())) or "0",
        ]))
    header = ("# char\tsets\tpinyin_hans\tpinyin_hant\tzhuyin_hans\tzhuyin_hant (readings, customary first)\t"
              "pinlu (0: none counted, -: not known) (scripts/ime-audit-refs.py)\n")
    (out / "characters.tsv").write_text(header + "\n".join(lines) + "\n", encoding="utf-8")

    variants = []
    for ch in sorted(u):
        f = u[ch]
        trad, simp = code_points(f.get("kTraditionalVariant", "")), code_points(f.get("kSimplifiedVariant", ""))
        alternates = "".join(unique(c for key in ("kSemanticVariant", "kZVariant") for c in code_points(f.get(key, "")) if c != ch))
        if trad or simp or alternates:
            variants.append("\t".join([ch, trad or "-", simp or "-", alternates or "-", "1" if "kBigFive" in f else "-"]))
    (out / "variants.tsv").write_text("# char\ttraditional\tsimplified\talternates\tbig5 (Unihan kTraditionalVariant, kSimplifiedVariant, "
                                      "kSemanticVariant+kZVariant, kBigFive)\n"
                                      + "\n".join(variants) + "\n", encoding="utf-8")
    print(f"characters.tsv: {len(lines)} characters ({sum('TGH1' in l.split(chr(9))[1] for l in lines)} TGH1, "
          f"{sum('HANT' in l.split(chr(9))[1] for l in lines)} HANT); no reading: {''.join(missing) or 'none'}; variants.tsv: {len(variants)}")

    if a.subtlex and a.cedict:
        readings = collections.defaultdict(list)
        for line in pathlib.Path(a.cedict).read_text(encoding="utf-8").splitlines():
            trad, simp, pinyin = line.split("\t")
            syllables = pinyin.replace("u:", "v").split()
            if len(syllables) == len(simp) >= 2 and all(SYLLABLE.fullmatch(s) for s in syllables):
                if (trad, syllables) not in readings[simp]:
                    readings[simp].append((trad, syllables))
        words, skipped, distinct = [], 0, 0
        for line in pathlib.Path(a.subtlex).read_text(encoding="utf-8").splitlines():
            word, count = line.split("\t")
            if len(word) < 2:
                continue
            if word not in readings:
                skipped += 1
                continue
            words.extend("\t".join([word, trad, " ".join(s), count]) for trad, s in readings[word])
            distinct += 1
            if distinct == a.words:
                break
        (out / "words.tsv").write_text("# simplified\ttraditional\tsyllables\tcount (SUBTLEX-CH-WF order, CC-CEDICT readings)\n"
                                       + "\n".join(words) + "\n", encoding="utf-8")
        print(f"words.tsv: {len(unique(w.split(chr(9))[0] for w in words))} words, {len(words)} readings; "
              f"{skipped} SUBTLEX words without a CC-CEDICT entry skipped")


if __name__ == "__main__":
    main()
