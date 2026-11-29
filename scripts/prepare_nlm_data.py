#!/usr/bin/env python3
"""Prepare leak-free training corpus, 6400-char vocab, and Stage-1 N-Best hard negatives
for Meowpuut's Self-Normalizing Neural Reranker (MIMO-NLM-1).

Strict zero-leakage guarantee:
  Every sentence sharing ANY 5-gram (Traditional or Simplified) with Tests/eval/*.tsv
  is excluded from both LM pretraining and Stage-1 N-Best discriminative fine-tuning.

>>> build_vocab(["你好世界", "世界你好"], max_vocab=10)[:5]
[0, 1, 2, 19990, 20320]
"""
import argparse
import concurrent.futures
import gzip
import importlib.util
import json
import lzma
import random
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EV_DIR = ROOT / "DataSources/mimo-everyday"
HAN = re.compile(r"[㐀-䶿一-鿿]")


def load_eval_grams() -> set[str]:
    grams: set[str] = set()
    eval_dir = ROOT / "Tests/eval"
    for p in sorted(eval_dir.glob("*.tsv")):
        for ln in p.read_text(encoding="utf-8").splitlines():
            if ln.strip() and not ln.startswith("#") and len(cols := ln.split("\t")) >= 2:
                clean = "".join(HAN.findall(cols[1]))
                for i in range(max(0, len(clean) - 4)):
                    grams.add(clean[i : i + 5])
    return grams


def build_vocab(lines: list[str], max_vocab: int = 6400) -> list[int]:
    cnt = Counter()
    for ln in lines:
        cnt.update(ln)
    # Keep top (max_vocab - 3) chars, sorted ascending by Unicode codepoint for binary search
    top_chars = sorted(ord(ch) for ch, _ in cnt.most_common(max_vocab - 3) if ord(ch) > 2)
    return [0, 1, 2] + top_chars


def build_char_to_pinyin(lex_dir: Path) -> dict[str, str]:
    """Map single Han characters (both TC and SC) to their highest-weight toneless Pinyin."""
    best: dict[str, tuple[str, int]] = {}
    tsv = lex_dir / "native-pinyin.tsv"
    with open(tsv, "r", encoding="utf-8") as f:
        next(f, None)
        for ln in f:
            if ln == "# context\n":
                break
            p = ln.rstrip("\n").split("\t")
            if len(p) >= 5 and len(p[2]) == 1 and len(p[3]) == 1:
                py = p[0]
                if not py.isascii() or not py.isalpha():
                    continue
                w = int(p[4])
                for ch in (p[2], p[3]):
                    if best.get(ch, ("", -99999))[1] < w:
                        best[ch] = (py, w)
    return {k: v[0] for k, v in best.items()}


def decode_chunk(args_tuple):
    chunk, lex_dir_str, lib_str, k_top = args_tuple
    spec = importlib.util.spec_from_file_location("ev", ROOT / "scripts/eval-ranking.py")
    ev = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(ev)
    core = ev.load_core(Path(lib_str))
    eng = ev.Engine(core, Path(lex_dir_str), pairs=True, trigrams=True)
    import ctypes
    class CInfo(ctypes.Structure):
        _fields_ = [("kind", ctypes.c_uint32), ("score_kind", ctypes.c_uint32),
                    ("consumed", ctypes.c_uint64), ("rem", ctypes.c_uint64), ("score", ctypes.c_double)]
    core.mpn_candidate_info.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(CInfo), ctypes.c_size_t]
    core.mpn_candidate_info.restype = ctypes.c_int

    out = []
    sess = core.mpn_session_create(eng.lexicon)
    for sc, tgt, py in chunk:
        core.mpn_clear(sess)
        core.mpn_set_simplified(sess, 1 if sc == "s" else 0)
        for ch in py:
            core.mpn_key(sess, ord(ch))
        cnt = min(core.mpn_candidate_count(sess), k_top)
        cands, scores = [], []
        info = CInfo()
        for i in range(cnt):
            txt = core.mpn_candidate(sess, i).decode("utf-8", "ignore")
            if len(txt) == len(tgt):
                core.mpn_candidate_info(sess, i, ctypes.byref(info), ctypes.sizeof(info))
                cands.append(txt)
                scores.append(round(float(info.score), 4))
        if tgt in cands and len(cands) >= 2:
            gold_idx = cands.index(tgt)
            # Keep ALL errors (gold_idx > 0) and 25% of easy wins (gold_idx == 0) for calibration
            if gold_idx > 0 or (hash(tgt) & 3) == 0:
                out.append({"sc": sc, "gold": gold_idx, "cands": cands, "s1": scores})
    core.mpn_session_destroy(sess)
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--out-dir", default=str(ROOT / ".build/nlm-data"))
    ap.add_argument("--lex-dir", default=str(ROOT / ".build/lexicon"))
    ap.add_argument("--vocab-size", type=int, default=6400)
    ap.add_argument("--nbest-sample", type=int, default=120000)
    ap.add_argument("--workers", type=int, default=8)
    ap.add_argument("--seed", type=int, default=20261129)
    args = ap.parse_args()

    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    eval_grams = load_eval_grams()
    print(f"Loaded {len(eval_grams):,} eval 5-grams for strict exclusion")

    # 1) Load all project-owned MIT sentences from DataSources/mimo-everyday/
    seen: set[str] = set()
    all_lines: list[str] = []
    leaked = 0
    for xp in sorted(EV_DIR.glob("*.txt.xz")):
        with lzma.open(xp, "rt", encoding="utf-8") as f:
            for ln in f:
                s = ln.strip()
                if not s or len(s) < 4 or len(s) > 48:
                    continue
                han = "".join(HAN.findall(s))
                if len(han) < 4:
                    continue
                if any(han[i : i + 5] in eval_grams for i in range(max(0, len(han) - 4))):
                    leaked += 1
                    continue
                if s not in seen:
                    seen.add(s)
                    all_lines.append(s)

    rng = random.Random(args.seed)
    rng.shuffle(all_lines)
    dev_lines = all_lines[:5000]
    train_lines = all_lines[5000:]
    print(f"Corpus: train={len(train_lines):,} dev={len(dev_lines):,} excluded_eval_overlap={leaked:,}")

    vocab = build_vocab(train_lines, args.vocab_size)
    (out_dir / "vocab.json").write_text(json.dumps(vocab), encoding="utf-8")
    with gzip.open(out_dir / "train.txt.gz", "wt", encoding="utf-8") as f:
        f.write("\n".join(train_lines) + "\n")
    with gzip.open(out_dir / "dev.txt.gz", "wt", encoding="utf-8") as f:
        f.write("\n".join(dev_lines) + "\n")
    print(f"Wrote vocab ({len(vocab)}) and compressed train/dev corpora to {out_dir}")

    # 2) Build Stage-1 N-Best discriminative fine-tuning dataset using real Rust Stage-1 decoder!
    ch2py = build_char_to_pinyin(Path(args.lex_dir))
    spec = importlib.util.spec_from_file_location("ev", ROOT / "scripts/eval-ranking.py")
    ev = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(ev)
    lib_path = ev.default_lib()

    # Detect pure-Han sentences (len 6..20) whose every char has a pinyin mapping
    # Infer script heuristically from common TC vs SC markers
    tc_chars = set("這說會來時過們個為發開還與對進體學電實業關點線長門問東車書畫機無應經頭讓從後裡")
    sc_chars = set("这说会来时过们个为发开还与对进体学电实业关点线长门问东车书画机无应经头让从后里")
    cands_in = []
    for s in train_lines:
        if 6 <= len(s) <= 20 and all(ch in ch2py for ch in s):
            py = "".join(ch2py[ch] for ch in s)
            if len(py) <= 72:
                tc_n = sum(1 for c in s if c in tc_chars)
                sc_n = sum(1 for c in s if c in sc_chars)
                sc = "t" if tc_n > sc_n else "s"
                cands_in.append((sc, s, py))
                if len(cands_in) >= args.nbest_sample:
                    break

    print(f"Mining Stage-1 N-Best hard negatives across {len(cands_in):,} pure-Han sentences ({args.workers} workers)...")
    chunks = [cands_in[i::args.workers] for i in range(args.workers)]
    nbest_rows = []
    with concurrent.futures.ProcessPoolExecutor(max_workers=args.workers) as pool:
        for res in pool.map(decode_chunk, [(c, args.lex_dir, str(lib_path), 10) for c in chunks]):
            nbest_rows.extend(res)
    rng.shuffle(nbest_rows)
    hard = sum(1 for r in nbest_rows if r["gold"] > 0)
    with gzip.open(out_dir / "nbest_train.jsonl.gz", "wt", encoding="utf-8") as f:
        for r in nbest_rows:
            f.write(json.dumps(r, ensure_ascii=False) + "\n")
    print(f"Wrote {len(nbest_rows):,} Stage-1 N-Best training groups (hard_neg_errors={hard:,}) to {out_dir / 'nbest_train.jsonl.gz'}")


if __name__ == "__main__":
    main()
