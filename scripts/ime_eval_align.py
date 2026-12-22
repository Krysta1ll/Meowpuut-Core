"""Sentence -> Pinyin ground truth for the held-out evaluation (scripts/ime-eval-build.py, .resume/ime/EVAL.md).

A Han run is split into the fewest words of a reading table (the shipped lexicon's native-pinyin.tsv,
frozen per test-set build), ties broken by the larger summed word count; each word takes its most
counted reading. This fixes a polyphone by its word (銀行 -> yin hang); a word or single character
with several toneless readings is counted in `poly`, so the reader can restrict metrics to sentences
whose readings are fully fixed by words. The same split gives the other script's form of each word
(Traditional <-> Simplified variant).
"""
import math
import re
from dataclasses import dataclass

HAN_RUN = re.compile(r"[㐀-䶿一-鿿]+")
SYLLABLE = re.compile(r"([a-z]+)[1-5]")
TONED = re.compile(r"[a-z]+[1-5]")


@dataclass(frozen=True)
class Reading:
    syllables: tuple
    weight: int
    other: str  # the same word in the other script
    toned: tuple = ()  # the syllables with their tone digits


@dataclass(frozen=True)
class Alignment:
    words: tuple       # (form, Reading) per word
    poly: int          # words whose form has more than one toneless reading

    @property
    def syllables(self):
        return [s for _, r in self.words for s in r.syllables]

    @property
    def toned(self):
        return [s for _, r in self.words for s in r.toned]

    def variant(self):
        return "".join(r.other for _, r in self.words)


class Table:
    """form -> readings, most counted first; `max_len` bounds the split's word length."""

    def __init__(self, rows):
        by_form = {}
        self.trad, self.simp = set(), set()  # single characters whose two scripts differ
        for key, toned, hans, hant, weight in rows:
            syllables = tuple(SYLLABLE.findall(toned))
            if "".join(syllables) != key or len(syllables) != len(hant) or not HAN_RUN.fullmatch(hant):
                continue
            if len(hant) == 1 and hans != hant:
                self.trad.add(hant)
                self.simp.add(hans)
            for form, other in ((hant, hans), (hans, hant)):
                by_form.setdefault(form, {})
                best = by_form[form].get(syllables)
                if best is None or weight > best.weight:
                    by_form[form][syllables] = Reading(syllables, weight, other, tuple(TONED.findall(toned)))
        self.forms = {f: sorted(r.values(), key=lambda x: (-x.weight, x.syllables)) for f, r in by_form.items()}
        self.max_len = max(map(len, self.forms))

    @classmethod
    def load(cls, path):
        def rows():
            with open(path, encoding="utf-8") as f:
                assert next(f).startswith("MEOWPUUT-PINYIN-1"), path
                for line in f:
                    if line.startswith("#"):
                        break
                    cols = line.rstrip("\n").split("\t")
                    # native-pinyin.tsv: key, toned reading, Traditional, Simplified, count
                    yield cols[0], cols[1], cols[3], cols[2], int(cols[4])
        return cls(rows())

    def align(self, run):
        """Fewest words, then the larger sum of log counts; None if a character has no reading."""
        n = len(run)
        best = [None] * (n + 1)  # (words, -score, back, form)
        best[0] = (0, 0.0, -1, "")
        for i in range(n):
            if best[i] is None:
                continue
            words, neg, _, _ = best[i]
            for j in range(i + 1, min(n, i + self.max_len) + 1):
                readings = self.forms.get(run[i:j])
                if not readings:
                    continue
                cand = (words + 1, neg - math.log1p(readings[0].weight), i, run[i:j])
                if best[j] is None or cand[:2] < best[j][:2]:
                    best[j] = cand
        if best[n] is None:
            return None
        out, poly, j = [], 0, n
        while j > 0:
            _, _, i, form = best[j]
            readings = self.forms[form]
            out.append((form, readings[0]))
            poly += len(readings) > 1
            j = i
        return Alignment(tuple(reversed(out)), poly)


def nine_key(letters):
    return letters.translate(str.maketrans("abcdefghijklmnopqrstuvwxyz", "22233344455566677778889999"))
