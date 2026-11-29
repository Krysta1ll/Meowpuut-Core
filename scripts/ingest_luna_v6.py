#!/usr/bin/env python3
"""Audit and ingest Codex/Luna corpus & term shards from .build/luna-corpus-v6/.

Expected layout under --stage-dir (default .build/luna-corpus-v6):
  terms/*.tsv           Traditional\tSimplified\tField (2-8 pure Han, equal length)
  sentences/chat-*.txt  Spoken sentences (tw/cn separated)
  sentences/written-*.txt  Written/domain sentences
  sentences/mixed-*.txt    Code-switched Chinese+English/Japanese sentences

>>> classify_sentence_file("chat-tw-genz.txt")
'chat'
>>> classify_sentence_file("written-cn-tech.txt"), classify_sentence_file("mixed-tw-dev.txt")
('written', 'mixed')
"""
import argparse
import hashlib
import json
import lzma
import re
import sys
from collections import Counter
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
import blocked_terms  # noqa: E402
import openai_ingest  # noqa: E402

EV_DIR = ROOT / "DataSources/mimo-everyday"
DOM_DIR = ROOT / "DataSources/mimo-domains"
PAIRS_SRC = ROOT / "DataSources/mimo-pairs/SOURCE.json"

HAN = re.compile(r"[㐀-䶿一-鿿]")
HAN_WORD = re.compile(r"^[㐀-䶿一-鿿]{2,8}$")
BROKEN = re.compile(r"[\x00-\x1f\x7f]")
LIST_PREFIX = re.compile(r"^\s*(?:\d+[.)、:：]|[-*•])\s*")
CLEAN_CELL = re.compile(r"[\s0-9.\-•*]+")
BAD_TAIL = re.compile(r"(?:就可以了|就好了|就行了|真不錯|真不错|太好了|挺好的|很不錯|很不错|沒問題|没问题)$")
BAD_FILLER = set("呀啊呢吧啦嗎吗嘛哦喲哟")


def classify_sentence_file(name: str) -> str:
    low = name.lower()
    if low.startswith("mixed"):
        return "mixed"
    if low.startswith("written"):
        return "written"
    return "chat"


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def run_ingest(stage_dir: Path, batch_id: str, dry_run: bool) -> None:
    if not stage_dir.exists():
        raise SystemExit(f"Stage dir not found: {stage_dir}")
    tag = str(batch_id)
    out_terms = DOM_DIR / f"luna-v{tag}-terms.tsv"
    out_paths = {
        "chat": EV_DIR / f"luna-chat-{tag}.txt.xz",
        "written": EV_DIR / f"luna-written-{tag}.txt.xz",
        "mixed": EV_DIR / f"luna-mixed-{tag}.txt.xz",
    }

    seen_terms: set[tuple[str, str]] = set()
    for fp in sorted(DOM_DIR.glob("*.tsv")):
        if fp == out_terms:
            continue
        for ln in fp.read_text(encoding="utf-8", errors="ignore").splitlines():
            if ln.strip() and not ln.startswith("#") and len(cols := ln.split("\t")) >= 2:
                seen_terms.add((cols[0].strip(), cols[1].strip()))
    terms_tsv = ROOT / "Resources/Lexicon/terms.tsv"
    if terms_tsv.exists():
        for ln in terms_tsv.read_text(encoding="utf-8", errors="ignore").splitlines():
            if ln.strip() and not ln.startswith("#") and len(cols := ln.split("\t")) >= 2:
                seen_terms.add((cols[0].strip(), cols[1].strip()))

    seen_sents: set[str] = set()
    for xp in sorted(EV_DIR.glob("*.txt.xz")):
        if xp in out_paths.values():
            continue
        with lzma.open(xp, "rt", encoding="utf-8") as f:
            seen_sents.update(f.read().splitlines())

    eval_grams = openai_ingest.load_eval_grams()
    terms_kept: list[tuple[str, str, str]] = []
    buckets: dict[str, list[str]] = {"chat": [], "written": [], "mixed": []}
    drop = Counter()

    terms_dir = stage_dir / "terms"
    for fp in sorted(terms_dir.glob("*.tsv")) if terms_dir.exists() else []:
        for ln in fp.read_text(encoding="utf-8", errors="ignore").splitlines():
            s = ln.strip()
            if not s or s.startswith("#"):
                continue
            parts = [p.strip() for p in s.split("\t")]
            if len(parts) < 2:
                drop["term_bad_cols"] += 1
                continue
            t, sc = CLEAN_CELL.sub("", parts[0]), CLEAN_CELL.sub("", parts[1])
            fld = parts[2].strip() if len(parts) >= 3 and parts[2].strip() else fp.stem
            if len(t) != len(sc) or not HAN_WORD.fullmatch(t) or not HAN_WORD.fullmatch(sc):
                drop["term_bad_han"] += 1
                continue
            if len(t) >= 4 and t[-1] in BAD_FILLER:
                drop["term_filler"] += 1
                continue
            if blocked_terms.zh_hit(sc) or blocked_terms.drop_hit(sc) or blocked_terms.zh_hit(t) or blocked_terms.drop_hit(t):
                drop["term_blocked"] += 1
                continue
            if (t, sc) in seen_terms:
                drop["term_dup"] += 1
                continue
            seen_terms.add((t, sc))
            terms_kept.append((t, sc, fld))

    sent_dir = stage_dir / "sentences"
    for fp in sorted(sent_dir.glob("*.txt")) if sent_dir.exists() else []:
        bkey = classify_sentence_file(fp.name)
        for ln in fp.read_text(encoding="utf-8", errors="ignore").splitlines():
            s = LIST_PREFIX.sub("", ln.strip()).strip("「」『』\"'“”").rstrip("。.")
            if not s or BROKEN.search(s):
                continue
            han = "".join(HAN.findall(s))
            min_han = 5 if bkey == "mixed" else 8
            if len(han) < min_han or len(s) > 36 or BAD_TAIL.search(s):
                drop["sent_len_or_tail"] += 1
                continue
            if blocked_terms.zh_hit(s) or blocked_terms.drop_hit(s):
                drop["sent_blocked"] += 1
                continue
            if any(han[i : i + 5] in eval_grams for i in range(max(0, len(han) - 4))):
                drop["sent_eval_leak"] += 1
                continue
            if s in seen_sents:
                drop["sent_dup"] += 1
                continue
            seen_sents.add(s)
            buckets[bkey].append(s)

    summary = {
        "terms": len(terms_kept),
        "chat": len(buckets["chat"]), "chat_g3div": round(openai_ingest.trigram_div(buckets["chat"]), 3),
        "written": len(buckets["written"]), "written_g3div": round(openai_ingest.trigram_div(buckets["written"]), 3),
        "mixed": len(buckets["mixed"]), "mixed_g3div": round(openai_ingest.trigram_div(buckets["mixed"]), 3),
        "dropped": dict(drop),
    }
    print(f"Luna v{tag} Audit: {json.dumps(summary, ensure_ascii=False)}")
    if dry_run:
        return

    today = str(date.today())
    if terms_kept:
        terms_kept.sort()
        lines = [f"# Project-owned GPT-6 Luna batch-{tag} full-domain/GenZ/ACG/gaming terms (Traditional, Simplified, Field)"]
        lines.extend(f"{t}\t{sc}\t{f}" for t, sc, f in terms_kept)
        out_terms.write_text("\n".join(lines) + "\n", encoding="utf-8")
        dm = json.loads((DOM_DIR / "SOURCE.json").read_text(encoding="utf-8"))
        dm.setdefault("files", {})[out_terms.name] = sha256(out_terms)
        dm[f"luna_v{tag}_term_count"] = len(terms_kept)
        (DOM_DIR / "SOURCE.json").write_text(json.dumps(dm, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    ev_meta = json.loads((EV_DIR / "SOURCE.json").read_text(encoding="utf-8"))
    pairs_meta = json.loads(PAIRS_SRC.read_text(encoding="utf-8"))
    for bkey, grp, wscale in [("chat", "spoken", 1.5), ("written", "written", 2.0), ("mixed", "written", 1.5)]:
        rows = buckets[bkey]
        if not rows:
            continue
        path = out_paths[bkey]
        with lzma.open(path, "wt", encoding="utf-8", preset=6) as f:
            f.write("\n".join(rows) + "\n")
        ev_meta.setdefault("files", {})[path.name] = sha256(path)
        pairs_meta.setdefault("sources", {})[f"luna-{bkey}-{tag}"] = {
            "path": f"DataSources/mimo-everyday/{path.name}", "group": grp, "kind": "lines",
            "weight_scale": wscale, "version": f"written {today} for this project (GPT-6 Luna batch {tag})",
            "license": "written for this project",
        }
    (EV_DIR / "SOURCE.json").write_text(json.dumps(ev_meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    PAIRS_SRC.write_text(json.dumps(pairs_meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"INGESTED Luna batch {tag} into DataSources!")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--stage-dir", default=str(ROOT / ".build/luna-corpus-v6"))
    ap.add_argument("--batch-id", default="10")
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args()
    run_ingest(Path(args.stage_dir), args.batch_id, args.dry_run)


if __name__ == "__main__":
    main()
