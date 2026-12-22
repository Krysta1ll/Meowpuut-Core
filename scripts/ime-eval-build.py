#!/usr/bin/env python3
"""Build the held-out evaluation set (.resume/ime/EVAL.md): sentences -> typed keys + ground truth.

  python3 scripts/ime-eval-build.py --readings DIR/native-pinyin.tsv [--out .build/ime-eval] [--seed 20261205]

Sets:
  clean     Tests/eval/{heldout,test2,modern-stress}-sentences.tsv: excluded from the pair counts
            (DataSources/mimo-pairs/counts.json exclude_files) and from NLM training (5-gram filter);
            their hand-written Pinyin is the ground truth.
  insample  every other Chinese text source of DataSources/mimo-pairs/SOURCE.json and mimo-names,
            sampled per source with a fixed seed. Today's lexicon, pairs and NLM were estimated on
            these texts, so this set measures fit, not generalisation, until a build excludes it:
            heldout-exclude.tsv is in the format `mimo_pairs.py count --exclude` reads.
Ground truth for insample = scripts/ime_eval_align.py over --readings (pin one file per test-set build).

Writes items.tsv (scripts/ime-eval.py / `ime-audit eval`), heldout-exclude.tsv and build.json.
Item modes: full (toneless full Pinyin), nine (keypad digits), zhuyin (Zhuyin keys with every tone; only runs whose
tones --readings and --agree both give, so neither lexicon's own readings decide) and its characters zchar, abbrev (first letters of each word of
2-4 characters), char (each character's own syllable, weight = occurrences). Each Han run of a sentence
is one composition; the sentence is right when all its runs are.
"""
import argparse
import collections
import hashlib
import importlib.util
import json
import random
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
import mimo_pairs  # noqa: E402
from ime_eval_align import HAN_RUN, Table, nine_key  # noqa: E402

spec = importlib.util.spec_from_file_location("compile_native_lexicon", ROOT / "scripts/compile-native-lexicon.py")
compiler = importlib.util.module_from_spec(spec)
spec.loader.exec_module(compiler)

CLEAN = {
    "heldout": ("Tests/eval/heldout-sentences.tsv", "spoken"),
    "test2": ("Tests/eval/test2-sentences.tsv", "spoken"),
    "modern-stress": ("Tests/eval/modern-stress-sentences.tsv", "domain"),
}
# source group of SOURCE.json -> (register, sentences sampled, script when the text does not show it)
INSAMPLE = {
    "tatoeba": (["tatoeba"], "spoken", 4000, "s"),
    "commonvoice-zh-TW": (["commonvoice-zh-TW"], "written", 3000, "t"),
    "commonvoice-zh-CN": (["commonvoice-zh-CN"], "written", 1000, "s"),
    "crosswoz": (["crosswoz-train", "crosswoz-val", "crosswoz-test"], "spoken", 2500, "s"),
    "kdconv": ([f"kdconv-{d}-{s}" for d in ("film", "music", "travel") for s in ("train", "dev", "test")], "spoken", 2500, "s"),
    "massive-zh-TW": (["massive-zh-TW"], "spoken", 1500, "t"),
    "massive-zh-CN": (["massive-zh-CN"], "spoken", 1000, "s"),
    "everyday-chat": (["everyday", "everyday-chat-2", "modern-chat-3", "hydrogen-chat-5", "hydrogen-chat-6",
                       "hydrogen-chat-7", "hydrogen-chat-8", "hydrogen-chat-9", "luna-chat-10"], "spoken", 3000, "t"),
    "everyday-written": (["everyday-written-2", "everyday-mixed-2", "colloc-chat-4", "hydrogen-written-5",
                          "hydrogen-written-6", "hydrogen-written-7", "hydrogen-written-8", "hydrogen-written-9",
                          "hydrogen-mixed-5", "hydrogen-mixed-6", "hydrogen-mixed-7", "luna-written-10"], "written", 3000, "t"),
    "everyday-domains": (["modern-domains-3", "colloc-domains-4"], "domain", 1500, "t"),
}
NAMES = ("DataSources/mimo-names/names.tsv", "names", 1000)
MAX_KEYS = 256  # meowpuut_core::MAX_INPUT: a longer run cannot be typed as one composition


def script_of(text, hant_only, hans_only, default):
    t = sum(c in hant_only for c in text)
    s = sum(c in hans_only for c in text)
    return "t" if t > s else "s" if s > t else default


def read_clean(name, rel):
    for line in (ROOT / rel).read_text(encoding="utf-8").splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        script, sentence, pinyin = line.split("\t")[:3]
        yield script, sentence.strip(), pinyin.split()


def corrected_readings():
    """stretch -> {place: toned syllable}, for what the aligner reads wrong."""
    fixed = collections.defaultdict(dict)
    for line in (ROOT / "Tests/ime-audit/zhuyin-readings.tsv").read_text(encoding="utf-8").splitlines():
        if line.startswith("#"):
            continue
        run, place, character, reading = line.split("\t")
        at = int(place) - 1
        if run[at] != character:
            raise ValueError(f"zhuyin-readings.tsv: {character} is not character {place} of {run}")
        fixed[run][at] = reading
    return fixed


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--readings", required=True)
    p.add_argument("--agree", help="a second native-pinyin.tsv: Zhuyin items only where both give the same tones")
    p.add_argument("--out", default=str(ROOT / ".build/ime-eval"))
    p.add_argument("--seed", type=int, default=20261205)
    a = p.parse_args()
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    table = Table.load(a.readings)
    second = Table.load(a.agree) if a.agree else table
    hant_only, hans_only = table.trad - table.simp, table.simp - table.trad
    rng = random.Random(a.seed)
    stats = collections.Counter()
    sentences = []  # (set, source, register, script, text, [(run, syllables, alignment)])

    def runs_of(text, given=None):
        runs, k = [], 0
        for run in HAN_RUN.findall(text):
            al = table.align(run)
            if given is not None:
                syl = given[k:k + len(run)]
                k += len(run)
            elif al is None:
                return None
            else:
                syl = al.syllables
            if len("".join(syl)) > MAX_KEYS:
                return None
            runs.append((run, syl, al))
        if given is not None and k != len(given):
            return None
        return runs or None

    agree = collections.Counter()
    for name, (rel, register) in CLEAN.items():
        for script, sentence, pinyin in read_clean(name, rel):
            runs = runs_of(sentence, pinyin)
            if runs is None:
                stats[f"dropped.{name}"] += 1
                continue
            for run, syl, al in runs:
                agree["runs"] += 1
                agree["runs_equal"] += al is not None and al.syllables == list(syl)
                agree["syllables"] += len(syl)
                agree["syllables_equal"] += al is not None and sum(x == y for x, y in zip(al.syllables, syl))
            sentences.append(("clean", name, register, script, sentence, runs))
    srcs = mimo_pairs.sources()
    insample = []
    for group, (names, register, quota, default) in INSAMPLE.items():
        seen = set()
        for n in names:
            for text in mimo_pairs.source_texts(srcs[n]):
                text = text.strip()
                if text and HAN_RUN.search(text) and text not in seen:
                    seen.add(text)
        pool = sorted(seen)
        rng.shuffle(pool)
        taken = 0
        for text in pool:
            if taken == quota:
                break
            runs = runs_of(text)
            if runs is None:
                stats[f"unaligned.{group}"] += 1
                continue
            insample.append(("insample", group, register, script_of(text, hant_only, hans_only, default), text, runs))
            taken += 1
        stats[f"pool.{group}"] = len(pool)
        stats[f"taken.{group}"] = taken
    rel, register, quota = NAMES
    names = []
    for line in (ROOT / rel).read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            hant, hans = line.split("\t")[:2]
            names.append((hant, hans))
    rng.shuffle(names)
    taken = 0
    for hant, hans in names:
        if taken == quota:
            break
        script = "t" if rng.random() < 0.5 else "s"
        text = hant if script == "t" else hans
        runs = runs_of(text) if HAN_RUN.fullmatch(text) else None
        if runs is None:
            stats["unaligned.names"] += 1
            continue
        insample.append(("insample", "names", register, script, text, runs))
        taken += 1
    stats["taken.names"] = taken
    rng.shuffle(insample)
    sentences += insample

    chars, zchars = collections.Counter(), collections.Counter()
    rows = []
    zhuyin = {}
    corrected = corrected_readings()

    def zhuyin_keys(run, syl, al):
        """The keys of the run's syllables, or None where the tones are not certain."""
        if al is None or al.syllables != list(syl) or (other := second.align(run)) is None or other.toned != al.toned:
            return None
        toned = [corrected.get(run, {}).get(i, s) for i, s in enumerate(al.toned)]
        for s in toned:
            if s not in zhuyin:
                zhuyin[s] = compiler.encode(s)
        return None if any(zhuyin[s] is None for s in toned) else [zhuyin[s] for s in toned]

    for sid, (set_, source, register, script, text, runs) in enumerate(sentences):
        for r, (run, syl, al) in enumerate(runs):
            base = f"{sid}.{r}"
            letters = "".join(syl)
            rows.append((f"{base}.f", sid, set_, source, register, script, "full", run, letters, 1))
            rows.append((f"{base}.n", sid, set_, source, register, script, "nine", run, nine_key(letters), 1))
            for c, s in zip(run, syl):
                chars[(c, s, script, set_)] += 1
            keys = zhuyin_keys(run, syl, al)
            stats["zhuyin." + ("kept" if keys else "dropped")] += 1
            if keys and len("".join(keys)) <= MAX_KEYS:
                rows.append((f"{base}.z", sid, set_, source, register, script, "zhuyin", run, "".join(keys), 1))
                for c, k in zip(run, keys):
                    zchars[(c, k, script, set_)] += 1
            if al is not None:
                k = 0
                for w, (form, reading) in enumerate(al.words):
                    if 2 <= len(form) <= 4 and form == run[k:k + len(form)]:
                        keys = "".join(x[0] for x in syl[k:k + len(form)])
                        rows.append((f"{base}.a{w}", sid, set_, source, register, script, "abbrev", form, keys, 1))
                    k += len(form)
    char_rows = [(f"c{i}", -1, set_, "chars", "char", script, "char", c, s, n)
                 for i, ((c, s, script, set_), n) in enumerate(sorted(chars.items()))]
    char_rows += [(f"z{i}", -1, set_, "chars", "char", script, "zchar", c, s, n)
                  for i, ((c, s, script, set_), n) in enumerate(sorted(zchars.items()))]
    with open(out / "items.tsv", "w", encoding="utf-8") as f:
        f.write("id\tsentence\tset\tsource\tregister\tscript\tmode\ttext\tkeys\tweight\n")
        for row in char_rows + rows:
            f.write("\t".join(map(str, row)) + "\n")
    with open(out / "heldout-exclude.tsv", "w", encoding="utf-8") as f:
        f.write("# ime-eval test sentences (scripts/ime-eval-build.py): pass to mimo_pairs.py count --exclude\n")
        for set_, source, register, script, text, runs in sentences:
            f.write(f"{script}\t{text}\n")
    with open(out / "sentences.tsv", "w", encoding="utf-8") as f:
        f.write("sentence\tset\tsource\tregister\tscript\ttext\tvariant\tpoly\n")
        for sid, (set_, source, register, script, text, runs) in enumerate(sentences):
            variant = "".join(al.variant() if al else "" for _, _, al in runs)
            poly = sum(al.poly if al else 0 for _, _, al in runs)
            f.write(f"{sid}\t{set_}\t{source}\t{register}\t{script}\t{text}\t{variant}\t{poly}\n")
    info = {"seed": a.seed, "readings": a.readings,
            "readings_sha256": hashlib.sha256(Path(a.readings).read_bytes()).hexdigest(),
            "sentences": len(sentences), "items": len(rows) + len(char_rows),
            "modes": dict(collections.Counter(r[6] for r in rows + char_rows)),
            "g2p_vs_handwritten": dict(agree), "stats": dict(sorted(stats.items()))}
    (out / "build.json").write_text(json.dumps(info, ensure_ascii=False, indent=1), encoding="utf-8")
    print(json.dumps(info, ensure_ascii=False, indent=1))


if __name__ == "__main__":
    main()
