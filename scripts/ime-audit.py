#!/usr/bin/env python3
"""Audit the input-method engine over a built lexicon (crates/meowpuut-ime-audit; checks A-H in its
main.rs and the module docs). No network, no user data.

Usage:
  python3 scripts/ime-audit.py [<lexicon-dir>] [--refs DIR] [--out DIR] [--checks ABCDEFGH]
                               [--words words.tsv] [--fuzz-episodes N] [--seed N] [--gate]

<lexicon-dir> defaults to .build/lexicon; --refs to Tests/ime-audit (the redistributable reference
sets, Tests/ime-audit/SOURCE.md); results go to --out (default .build/ime-audit): one <check>.tsv per
check and summary.json. --gate (scripts/check-lexicon.py) runs A and F (4 fuzz episodes) and fails on
any F finding of S1 (panic, empty candidate list for valid input, broken candidate, too many
candidates) and on any A finding of S1 that Tests/ime-audit/known-s1.tsv does not list, or that it
lists and A no longer finds: the list holds exactly the S1 characters still owed, each with its reason.
"""
import argparse
import collections
import lzma
import os
import pathlib
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
COUNTS = ROOT / "DataSources/mimo-pairs/counts.txt.xz"
KNOWN = ROOT / "Tests/ime-audit/known-s1.tsv"
KEY = ("kind", "scheme", "script", "keys", "char", "reading")


def corpus_counts(path):
    """Per character, from the unigram rows the lexicon build blends into its weights (`U form count
    ...`): its count as a word of its own, and in any word."""
    alone, in_text = collections.Counter(), collections.Counter()
    with lzma.open(COUNTS, "rt", encoding="utf-8") as rows:
        for line in rows:
            if line.startswith("P"):
                break
            if line.startswith("U\t"):
                _, form, count = line.split("\t", 3)[:3]
                if form in ("<s>", "</s>"):
                    continue
                if len(form) == 1:
                    alone[form] += int(count)
                for ch in form:
                    in_text[ch] += int(count)
    with open(path, "w", encoding="utf-8") as out:
        for ch in sorted(in_text):
            out.write(f"{ch}\t{alone[ch]}\t{in_text[ch]}\n")


def s1_rows(path):
    with open(path, encoding="utf-8") as rows:
        header = next(rows).rstrip("\n").split("\t")
        for line in rows:
            row = dict(zip(header, line.rstrip("\n").split("\t")))
            if row["severity"] == "S1":
                yield row


def gate(out):
    known = {}
    for line in KNOWN.read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            *key, reason = line.split("\t")
            assert len(key) == len(KEY) and reason, f"{KNOWN}: {line!r} is not {' '.join(KEY)} reason"
            known[tuple(key)] = reason
    found = {tuple(row[k] for k in KEY) for row in s1_rows(out / "A.tsv")}
    fuzz = list(s1_rows(out / "F.tsv"))
    new, gone = sorted(found - known.keys()), sorted(known.keys() - found)
    for key in new:
        print("ime-audit gate: new A S1", " ".join(key), file=sys.stderr)
    for key in gone:
        print("ime-audit gate: fixed, remove from known-s1.tsv:", " ".join(key), file=sys.stderr)
    for row in fuzz:
        print("ime-audit gate: F S1", row["kind"], row["session"], row["reproducer"], file=sys.stderr)
    print(f"ime-audit gate: A S1 {len(found)} ({len(known)} known, {len(new)} new, {len(gone)} fixed), F S1 {len(fuzz)}")
    return 1 if new or gone or fuzz else 0


def main():
    p = argparse.ArgumentParser()
    p.add_argument("lexicon", nargs="?", default=str(ROOT / ".build/lexicon"))
    p.add_argument("--refs", default=str(ROOT / "Tests/ime-audit"))
    p.add_argument("--out", default=str(ROOT / ".build/ime-audit"))
    p.add_argument("--checks", default="ABDEFGH")
    p.add_argument("--words")
    p.add_argument("--fuzz-episodes")
    p.add_argument("--seed")
    p.add_argument("--gate", action="store_true")
    a = p.parse_args()
    checks = "AF" if a.gate else a.checks
    episodes = a.fuzz_episodes or ("4" if a.gate else "24")
    out = pathlib.Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    env = {**os.environ, "PATH": f"{pathlib.Path.home() / '.cargo/bin'}:{os.environ.get('PATH', '')}"}
    started = time.monotonic()
    subprocess.run(["cargo", "build", "--quiet", "--profile", "audit", "-p", "meowpuut-ime-audit"], cwd=ROOT, env=env, check=True)
    command = [str(ROOT / "target/audit/meowpuut-ime-audit"), a.lexicon, a.refs, str(out), "--checks", checks,
               "--fuzz-episodes", episodes]
    corpus_counts(out / "counts.tsv")
    command += ["--counts", str(out / "counts.tsv")]
    if "C" in checks:
        command += ["--words", a.words or sys.exit("check C needs --words (a list made by scripts/ime-audit-refs.py)")]
    if a.seed:
        command += ["--seed", a.seed]
    subprocess.run(command, cwd=ROOT, env=env, check=True)
    print(f"ime-audit: checks {checks} in {time.monotonic() - started:.1f} s (incl. build); results in {out}")
    sys.exit(gate(out) if a.gate else 0)


if __name__ == "__main__":
    main()
