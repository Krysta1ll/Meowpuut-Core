#!/usr/bin/env python3
"""Audit, deduplicate, leak-filter, and ingest OpenAI GPT corpus & lexicon outputs.

>>> trigram_div(["今天去漫展買了好多立牌", "明天要打深淵滿星好緊張"]) > 0.9
True
"""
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


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def load_eval_grams() -> set[str]:
    grams: set[str] = set()
    eval_dir = ROOT / "Tests/eval"
    for p in sorted(eval_dir.glob("*.tsv")) if eval_dir.exists() else []:
        for ln in p.read_text(encoding="utf-8").splitlines():
            if ln.strip() and not ln.startswith("#") and len(cols := ln.split("\t")) >= 2:
                clean = "".join(HAN.findall(cols[1]))
                for i in range(max(0, len(clean) - 4)):
                    grams.add(clean[i : i + 5])
    return grams


def trigram_div(lines: list[str]) -> float:
    g3, total = set(), 0
    for ln in lines:
        h = "".join(HAN.findall(ln))
        for i in range(max(0, len(h) - 2)):
            g3.add(h[i : i + 3])
            total += 1
    return len(g3) / max(1, total)


def ingest_run(run_dir: Path, batch_id: str, dry_run: bool = False) -> dict:
    ckpt = run_dir / "responses.jsonl"
    if not ckpt.exists():
        raise SystemExit(f"Not found: {ckpt}")
    tag = str(batch_id)
    out_terms = DOM_DIR / f"openai-terms-{tag}.tsv"
    out_chat = EV_DIR / f"openai-chat-{tag}.txt.xz"
    out_written = EV_DIR / f"openai-written-{tag}.txt.xz"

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
        if xp in (out_chat, out_written):
            continue
        with lzma.open(xp, "rt", encoding="utf-8") as f:
            seen_sents.update(f.read().splitlines())

    eval_grams = load_eval_grams()
    terms_kept, chat_kept, written_kept = [], [], []
    drop = Counter()

    for raw_ln in ckpt.read_text(encoding="utf-8").splitlines():
        if not raw_ln.strip():
            continue
        rec = json.loads(raw_ln)
        if rec["mode"] == "terms":
            for ln in rec["text"].splitlines():
                s = ln.strip()
                if not s or s.startswith("#"):
                    continue
                parts = [p.strip() for p in s.split("\t")]
                if len(parts) < 2:
                    drop["term_bad_cols"] += 1
                    continue
                t, sc = CLEAN_CELL.sub("", parts[0]), CLEAN_CELL.sub("", parts[1])
                fld = parts[2].strip() if len(parts) >= 3 and parts[2].strip() else rec["field"]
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
        else:
            for ln in rec["text"].splitlines():
                s = LIST_PREFIX.sub("", ln.strip()).strip("「」『』\"'“”").rstrip("。.")
                if not s or BROKEN.search(s):
                    continue
                han = "".join(HAN.findall(s))
                if len(han) < 8 or len(s) > 32 or BAD_TAIL.search(s):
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
                (chat_kept if rec["register"] == "spoken" else written_kept).append(s)

    summary = {
        "terms": len(terms_kept), "chat": len(chat_kept), "chat_g3div": round(trigram_div(chat_kept), 3),
        "written": len(written_kept), "written_g3div": round(trigram_div(written_kept), 3), "dropped": dict(drop),
    }
    print(f"Audit: {json.dumps(summary, ensure_ascii=False)}")
    if dry_run:
        return summary

    today = str(date.today())
    if terms_kept:
        terms_kept.sort()
        lines = [f"# Project-owned OpenAI GPT batch-{tag} full-domain/GenZ/ACG/gaming terms (Traditional, Simplified, Field)"]
        lines.extend(f"{t}\t{sc}\t{f}" for t, sc, f in terms_kept)
        out_terms.write_text("\n".join(lines) + "\n", encoding="utf-8")
        dm = json.loads((DOM_DIR / "SOURCE.json").read_text(encoding="utf-8"))
        dm.setdefault("files", {})[out_terms.name] = sha256(out_terms)
        dm[f"openai_batch_{tag}_term_count"] = len(terms_kept)
        (DOM_DIR / "SOURCE.json").write_text(json.dumps(dm, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    ev_meta = json.loads((EV_DIR / "SOURCE.json").read_text(encoding="utf-8"))
    pairs_meta = json.loads(PAIRS_SRC.read_text(encoding="utf-8"))
    for name, path, rows, grp, wscale in [
        (f"openai-chat-{tag}", out_chat, chat_kept, "spoken", 1.5),
        (f"openai-written-{tag}", out_written, written_kept, "written", 2.0),
    ]:
        if not rows:
            continue
        with lzma.open(path, "wt", encoding="utf-8", preset=6) as f:
            f.write("\n".join(rows) + "\n")
        ev_meta.setdefault("files", {})[path.name] = sha256(path)
        pairs_meta.setdefault("sources", {})[name] = {
            "path": f"DataSources/mimo-everyday/{path.name}", "group": grp, "kind": "lines",
            "weight_scale": wscale, "version": f"written {today} for this project (OpenAI GPT batch {tag})",
            "license": "written for this project",
        }
    (EV_DIR / "SOURCE.json").write_text(json.dumps(ev_meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    PAIRS_SRC.write_text(json.dumps(pairs_meta, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"INGESTED batch {tag} successfully!")
    return summary
