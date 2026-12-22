#!/usr/bin/env python3
"""Unified 7-engine accuracy, latency, script-purity, and zero-alloc report runner.

Usage:
  python3 scripts/eval-all-engines.py [--release]
"""
import argparse
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def parse_bench_lines(stdout: str) -> list[dict[str, str]]:
    records = []
    for raw in stdout.splitlines():
        if not raw.startswith("SOTA_BENCH\t"):
            continue
        fields: dict[str, str] = {}
        for part in raw.split("\t")[1:]:
            if "=" in part:
                k, v = part.split("=", 1)
                fields[k] = v
        if fields:
            records.append(fields)
    return records


def md_table(headers: list[str], rows: list[list[str]]) -> str:
    if not rows:
        return "_No rows recorded._\n"
    widths = [len(h) for h in headers]
    for row in rows:
        for i, cell in enumerate(row):
            widths[i] = max(widths[i], len(cell))

    def fmt_row(cells: list[str]) -> str:
        return "| " + " | ".join(c.ljust(widths[i]) for i, c in enumerate(cells)) + " |"

    sep = "| " + " | ".join("-" * w for w in widths) + " |"
    out = [fmt_row(headers), sep]
    out.extend(fmt_row(r) for r in rows)
    return "\n".join(out) + "\n"


def render_report(records: list[dict[str, str]], mode_label: str) -> str:
    sections: list[str] = [f"# Meowpuut Core 7-Engine Benchmark Summary ({mode_label})\n"]

    # 1 & 2 & 3: Sentence-level engines (Pinyin 26-Key, NineKey, Shuangpin)
    sent_engines = (
        "pinyin26",
        "nine_key",
        "shuangpin_paw",
        "shuangpin_national",
        "shuangpin_classico",
    )
    sent_rows = []
    for r in records:
        if r.get("engine") in sent_engines:
            sent_rows.append([
                r["engine"],
                r["dataset"],
                r["n"],
                f"{r['sent_acc']}%",
                f"{r['char_acc']}%",
                f"{r['top1']}%",
                r["avg_picks"],
                f"{r['p50_us']}/{r['p95_us']}/{r['p99_us']}",
                r["alloc_delta"],
            ])
    sections.append("## 1–3. Chinese Sentence Decoders (Pinyin 26-Key, NineKey, Shuangpin)\n")
    sections.append(
        md_table(
            ["Engine", "Dataset", "N", "Sent%", "Char%", "Top1%", "Picks", "p50/p95/p99 us/key", "AllocDelta"],
            sent_rows,
        )
    )

    cov_rows = []
    for r in records:
        if r.get("engine", "").endswith("_cov"):
            cov_rows.append([
                r["engine"].removesuffix("_cov"),
                r["mandarin"],
                r["corpus"],
            ])
    if cov_rows:
        sections.append("### Shuangpin Syllable Coverage\n")
        sections.append(md_table(["Preset", "Mandarin Syllables", "Corpus Syllables"], cov_rows))

    # 4: Cangjie & Sucheng
    cj_rows = []
    sc_rows = []
    purity_rows = []
    for r in records:
        eng = r.get("engine")
        if eng == "cangjie":
            cj_rows.append([
                r["dataset"],
                r["n"],
                r["cov"],
                f"{r['top1']}%",
                f"{r['page1']}%",
                f"{r['p50_us']}/{r['p95_us']}/{r['p99_us']}",
                r["alloc_delta"],
            ])
        elif eng in ("sucheng_fixed", "sucheng_smart"):
            lift = (
                f"{r['lift_top1_pp']}pp / {r['lift_page1_pp']}pp (+{r['wins']}/-{r['losses']})"
                if eng == "sucheng_smart"
                else "-"
            )
            sc_rows.append([
                eng,
                r["dataset"],
                r["n"],
                f"{r['top1']}%",
                f"{r['page1']}%",
                lift,
                f"{r['p50_us']}/{r['p95_us']}/{r['p99_us']}",
                r["alloc_delta"],
            ])
        elif eng == "sucheng_purity":
            purity_rows.append([
                r["queries"],
                r["impure_queries"],
                r["impure_slots"],
                r["sentinel_hits"],
                r["examples"],
            ])

    sections.append("## 4. Shape-Code Engines (Cangjie & Sucheng)\n")
    sections.append(
        md_table(
            ["Cangjie Subset", "Tokens", "LexCov", "Top1%", "Page1%(<=6)", "p50/p95/p99 us/key", "AllocDelta"],
            cj_rows,
        )
    )
    sections.append(
        md_table(
            ["Sucheng Mode", "Dataset", "Tokens", "Top1%", "Page1%(<=6)", "Smart Lift (Top1/Page1, W/L)", "p50/p95/p99 us/key", "AllocDelta"],
            sc_rows,
        )
    )
    if purity_rows:
        sections.append("### Traditional Sucheng Page-1 Script Purity\n")
        sections.append(
            md_table(
                ["Buckets", "Impure Buckets", "Impure Slots", "Sentinel Hits (国/这/学)", "Examples"],
                purity_rows,
            )
        )

    # 5: English & Japanese
    en_jp_rows = []
    for r in records:
        if r.get("engine", "").startswith(("en_", "jp_")):
            en_jp_rows.append([
                r["engine"],
                r["dataset"],
                r["n"],
                f"{r['top1']}%",
                f"{r['top6']}%",
                f"{r['p50_us']}/{r['p95_us']}/{r['p99_us']}",
                r["alloc_delta"],
            ])
    sections.append("## 5–7. English & Japanese Engines\n")
    sections.append(
        md_table(
            ["Engine", "Dataset", "N", "Top1%", "Top6%", "p50/p95/p99 us/lookup", "AllocDelta"],
            en_jp_rows,
        )
    )

    return "\n".join(sections)


def main() -> int:
    parser = argparse.ArgumentParser(description="Run and summarize the 7-engine SOTA core benchmark.")
    parser.add_argument("--release", action="store_true", help="Run cargo test with --release (recommended).")
    args = parser.parse_args()

    cmd = ["cargo", "test"]
    if args.release:
        cmd.append("--release")
    cmd.extend(["-p", "meowpuut-core", "--test", "sota_multi_engine_bench", "--", "--nocapture"])

    env = dict(os.environ)
    cargo_bin = str(Path.home() / ".cargo/bin")
    if cargo_bin not in env.get("PATH", ""):
        env["PATH"] = f"{cargo_bin}:{env.get('PATH', '')}"

    proc = subprocess.run(cmd, check=False, cwd=ROOT, env=env, text=True, capture_output=True)
    records = parse_bench_lines(proc.stdout)
    if records:
        print(render_report(records, "release" if args.release else "debug"))
    else:
        sys.stdout.write(proc.stdout)
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr)
    return proc.returncode


if __name__ == "__main__":
    sys.exit(main())
