#!/usr/bin/env python3
"""Held-out evaluation of the input-method engine (.resume/ime/EVAL.md). The judge for ranking work.

  python3 scripts/ime-eval.py run    LEXICON_DIR --bin target/audit/meowpuut-ime-audit --commit REV --name NAME
                                     [--items .build/ime-eval/items.tsv] [--shards 2]
  python3 scripts/ime-eval.py report NAME [NAME ...] [--boot 1000]

`run` refuses an engine that does not read the lexicon's tables (lexicon_pair.py; REV is what --bin was built from).
It orders the items (chars, then the clean set, then insample full+nine in the builder's shuffled
sentence order, then insample abbreviations), deals them round-robin to --shards processes of
`ime-audit eval`, each under /usr/bin/time -l, into .build/ime-eval/NAME/. A run stopped early is a
random sample of the insample sentences (the builder shuffled them), so its partial n is reportable.
`report` prints a markdown table (and --json the full numbers) per set x mode x script (t, s; the zhuyin items are only those
both lexicons given to ime-eval-build.py read alike): sentence top-1, greedy CER, top-k / MRR of the whole run, KSPC of the
selection user and how often it could not reach the text, single-character rank percentiles
(occurrence-weighted), rank percentiles of the longest listed partial candidate that starts the run
(`prefix_rank`, runs of two or more characters; unlisted counts as last), per-key latency p50/p95/p99 and peak RSS; 95 % intervals by a bootstrap over
sentences (clusters), seed fixed. Every engine is scored on the items all named runs finished, and each
later engine gets a paired difference against the first (same sentences resampled jointly).
The same for ranks: of whole characters (char, zchar), abbreviations and `prefix_rank`.
"""
import argparse
import collections
import json
import random
import re
import subprocess
import sys
from pathlib import Path

from lexicon_pair import require_pair

ROOT = Path(__file__).resolve().parent.parent
EVAL = ROOT / ".build/ime-eval"


def order(items):
    lines = items.read_text(encoding="utf-8").splitlines()
    header, rows = lines[0], [l.split("\t") for l in lines[1:]]
    block = lambda r: (0 if r[6] == "char" else 1 if r[2] == "clean" else 2 if r[6] != "abbrev" else 3)
    return header, [("\t".join(r)) for r in sorted(rows, key=block)]  # stable: keeps the builder's order


def run(a):
    require_pair(a.commit, Path(a.lexicon) / "mimo_base.bin")
    out = EVAL / a.name
    out.mkdir(parents=True, exist_ok=True)
    header, rows = order(Path(a.items))
    procs = []
    for k in range(a.shards):
        part = out / f"items-{k}.tsv"
        part.write_text(header + "\n" + "\n".join(rows[k::a.shards]) + "\n", encoding="utf-8")
        cmd = ["/usr/bin/time", "-l", a.bin, "eval", a.lexicon, str(part), str(out / f"results-{k}.tsv")]
        procs.append(subprocess.Popen(cmd, stderr=open(out / f"stderr-{k}.log", "w")))
    (out / "run.json").write_text(json.dumps({"lexicon": a.lexicon, "bin": a.bin, "commit": a.commit, "items": a.items, "shards": a.shards}))
    sys.exit(max(p.wait() for p in procs))


def pct(values, q):
    if not values:
        return float("nan")
    s = sorted(values)
    return s[min(len(s) - 1, int(q * len(s)))]


def wpct(pairs, q):
    """Weighted percentile of (value, weight) pairs."""
    pairs = sorted(pairs)
    total = sum(w for _, w in pairs)
    acc = 0
    for v, w in pairs:
        acc += w
        if acc >= q * total:
            return v
    return float("nan")


def edit(a, b):
    prev = list(range(len(b) + 1))
    for i, x in enumerate(a, 1):
        cur = [i]
        for j, y in enumerate(b, 1):
            cur.append(min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (x != y)))
        prev = cur
    return prev[-1]


def load(name):
    out = EVAL / name
    rows, rss, footprint = [], [], []
    for res in sorted(out.glob("results-*.tsv")):
        header = None
        for line in res.read_text(encoding="utf-8").splitlines():
            if line.startswith("#"):
                continue
            cols = line.split("\t")
            if header is None:
                header = cols
                continue
            if len(cols) == len(header):
                rows.append(dict(zip(header, cols)))
    for log in sorted(out.glob("stderr-*.log")):
        text = log.read_text()
        m = re.search(r"(\d+)\s+maximum resident set size", text)
        f = re.search(r"(\d+)\s+peak memory footprint", text)
        if m:
            rss.append(int(m.group(1)))
        if f:
            footprint.append(int(f.group(1)))
    return rows, rss, footprint


KEY_LETTERS = str.maketrans("23456789", "adgjmptw")


def first_but_letters(r):
    """Whether the text leads once a first candidate of the keys' own letters (Agdjtamjdw for nine keys) is passed over."""
    return r["rank"] == "1" or r["rank"] == "2" and r["mode"] == "nine" and r["top1"].lower() == r["keys"].translate(KEY_LETTERS)


def sentence_metrics(rows):
    """Per sentence id: (all runs top-1, all runs greedy right, char errors, chars, kspc parts, ranks)."""
    by = collections.defaultdict(list)
    for r in rows:
        by[r["sentence"]].append(r)
    out = {}
    for sid, rs in by.items():
        chars = sum(len(r["text"]) for r in rs)
        out[sid] = {
            "top1": all(r["rank"] == "1" for r in rs),
            "top1_but_letters": all(map(first_but_letters, rs)),
            "greedy": all(r["greedy"] == r["text"] for r in rs),
            "err": sum(edit(r["greedy"], r["text"]) for r in rs),
            "chars": chars,
            "keys": sum(len(r["keys"]) + int(r["select_keys"]) for r in rs) if all(r["selected"] == "1" for r in rs) else None,
            "rr": [1 / int(r["rank"]) if r["rank"] != "0" else 0.0 for r in rs],
            "ranks": [int(r["rank"]) for r in rs],
        }
    return out


def summarize(per):
    vals = list(per.values())
    n = len(vals)
    if n == 0:
        return None
    rr = [x for v in vals for x in v["rr"]]
    ranks = [x for v in vals for x in v["ranks"]]
    ok = [v for v in vals if v["keys"] is not None]
    return {
        "n": n,
        "sent_top1": sum(v["top1"] for v in vals) / n,
        "sent_top1_but_letters": sum(v["top1_but_letters"] for v in vals) / n,
        "sent_greedy": sum(v["greedy"] for v in vals) / n,
        "cer": sum(v["err"] for v in vals) / sum(v["chars"] for v in vals),
        "mrr": sum(rr) / len(rr),
        "top3": sum(0 < k <= 3 for k in ranks) / len(ranks),
        "top10": sum(0 < k <= 10 for k in ranks) / len(ranks),
        "kspc": sum(v["keys"] for v in ok) / max(1, sum(v["chars"] for v in ok)),
        "unreachable": 1 - len(ok) / n,
    }


UNLISTED = 10**6


def prefix_ranks(sel):
    """Percentiles of `prefix_rank` over runs of two or more characters (None for results without it)."""
    ranks = [int(r["prefix_rank"]) or UNLISTED for r in sel if len(r["text"]) >= 2 and "prefix_rank" in r]
    if not ranks:
        return None
    return {"runs": len(ranks), **{f"p{int(q * 100)}": pct(ranks, q) for q in (.5, .75, .9, .95, .99)},
            "share_page1": sum(k <= 7 for k in ranks) / len(ranks),
            "share_listed": sum(k != UNLISTED for k in ranks) / len(ranks)}


def boot(per, b, seed=7):
    ids = list(per)
    rng = random.Random(seed)
    samples = []
    for _ in range(b):
        pick = [per[rng.choice(ids)] for _ in ids]
        samples.append(summarize(dict(enumerate(pick))))
    return {k: (pct([s[k] for s in samples], 0.025), pct([s[k] for s in samples], 0.975)) for k in samples[0] if k != "n"}


PAIRED = ("sent_top1", "sent_top1_but_letters", "cer", "mrr", "top3", "kspc")


def paired(per_a, per_b, b, seed=7):
    """B minus A on the same sentences, with a bootstrap that resamples sentences jointly."""
    ids = sorted(per_a)
    rng = random.Random(seed)
    sa, sb = summarize(per_a), summarize(per_b)
    samples = []
    for _ in range(b):
        pick = [rng.choice(ids) for _ in ids]
        xa = summarize(dict(enumerate(per_a[i] for i in pick)))
        xb = summarize(dict(enumerate(per_b[i] for i in pick)))
        samples.append({k: xb[k] - xa[k] for k in PAIRED})
    return {k: (sb[k] - sa[k], pct([s[k] for s in samples], 0.025), pct([s[k] for s in samples], 0.975)) for k in PAIRED}


LAST = 50  # an unlisted text, or one listed later, counts as this rank


def rank_groups(rows, common):
    """group -> [(cluster, weight, rank)]: `prefix_rank` of every mode, whole characters and abbreviations, by script."""
    out = collections.defaultdict(list)
    for r in rows:
        if r["id"] not in common:
            continue
        group = f"{r['set']}.{r['mode']}.{r['script']}"
        if r["mode"] in ("char", "zchar", "abbrev"):
            cluster = r["id"] if r["mode"] != "abbrev" else r["sentence"]
            out[group].append((cluster, int(r["weight"]), int(r["rank"]) or LAST))
        elif len(r["text"]) >= 2:
            out[group + ".prefix_rank"].append((r["sentence"], 1, int(r["prefix_rank"]) or LAST))
    return {g: sorted(v) for g, v in out.items()} if out else {}


def paired_ranks(xs, ys, b, seed=7):
    """The difference B minus A of mean rank, first-place share and page-1 share, resampling clusters jointly."""
    import numpy
    ids = {c: k for k, c in enumerate(sorted({c for c, _, _ in xs}))}
    total, parts = numpy.zeros(len(ids)), numpy.zeros((3, len(ids)))
    for side, rows in ((-1, xs), (1, ys)):
        for cluster, w, rank in rows:
            k = ids[cluster]
            total[k] += w * (side > 0)
            parts[:, k] += numpy.array([min(rank, LAST), rank == 1, rank <= 7]) * w * side
    rng = numpy.random.default_rng(seed)
    samples = []
    for _ in range(b):
        n = numpy.bincount(rng.integers(0, len(ids), len(ids)), minlength=len(ids))
        samples.append(parts @ n / (total @ n))
    low, high = numpy.percentile(samples, [2.5, 97.5], axis=0)
    point = parts.sum(axis=1) / total.sum()
    return {k: (float(point[i]), float(low[i]), float(high[i])) for i, k in enumerate(("mean_rank", "rank1", "page1"))}


def report(a):
    loaded = {name: load(name) for name in a.names}
    # A run stopped early holds a prefix of the items; compare every engine on the items all of them finished.
    common = set.intersection(*({r["id"] for r in rows} for rows, _, _ in loaded.values()))
    result = {}
    pers = {}
    for name in a.names:
        rows, rss, footprint = loaded[name]
        rows = [r for r in rows if r["id"] in common]
        res = {"items": len(rows), "peak_rss_mb_per_process": [round(x / 2**20, 1) for x in rss],
               "peak_footprint_mb_per_process": [round(x / 2**20, 1) for x in footprint]}
        for set_ in ("clean", "insample"):
            for mode, script in ((m, x) for m in ("full", "nine", "zhuyin") for x in "st"):
                sel = [r for r in rows if r["set"] == set_ and r["mode"] == mode and r["script"] == script]
                per = sentence_metrics(sel)
                pers[name, f"{set_}.{mode}.{script}"] = per
                s = summarize(per)
                if s:
                    s["ci95"] = boot(per, a.boot)
                    lat = [int(x) for r in sel for x in r["key_us"].split(",") if x]
                    s["key_ms"] = {q: round(pct(lat, p) / 1000, 2) for q, p in (("p50", .5), ("p95", .95), ("p99", .99), ("max", 1.0))}
                    s["keys_timed"] = len(lat)
                    s["prefix_rank"] = prefix_ranks(sel)
                    regs = collections.defaultdict(list)
                    for r in sel:
                        regs[r["source"]].append(r)
                    s["by_source"] = {src: {k: round(v, 4) if isinstance(v, float) else v for k, v in summarize(sentence_metrics(rs)).items()}
                                      for src, rs in sorted(regs.items())}
                res[f"{set_}.{mode}.{script}"] = s
            ab = [r for r in rows if r["set"] == set_ and r["mode"] == "abbrev"]
            if ab:
                ranks = [int(r["rank"]) for r in ab]
                res[f"{set_}.abbrev"] = {"n": len(ab), "top1": sum(k == 1 for k in ranks) / len(ab),
                                         "top3": sum(0 < k <= 3 for k in ranks) / len(ab),
                                         "mrr": sum(1 / k for k in ranks if k) / len(ab),
                                         "unlisted": sum(k == 0 for k in ranks) / len(ab)}
        ch = [r for r in rows if r["mode"] == "char"]
        if ch:
            pairs = [(int(r["rank"]) or UNLISTED, int(r["weight"])) for r in ch]
            res["char_rank"] = {"distinct": len(ch), "occurrences": sum(w for _, w in pairs),
                                **{f"p{int(q * 100)}": wpct(pairs, q) for q in (.5, .75, .9, .95, .99)},
                                "share_rank1": sum(w for k, w in pairs if k == 1) / sum(w for _, w in pairs),
                                "share_page1": sum(w for k, w in pairs if k <= 7) / sum(w for _, w in pairs),
                                "unlisted_occurrences": sum(w for k, w in pairs if k == UNLISTED)}
        result[name] = res
    base = a.names[0]
    for name in a.names[1:]:
        result[name][f"minus_{base}"] = {key: paired(pers[base, key], pers[name, key], a.boot)
                                         for b_, key in pers if b_ == base and pers[base, key]}
        of_base, of_name = (rank_groups(loaded[x][0], common) for x in (base, name))
        result[name][f"ranks_minus_{base}"] = {g: {"n": len(of_base[g]), **paired_ranks(of_base[g], of_name[g], a.boot)} for g in sorted(of_base)}
    if a.json:
        Path(a.json).write_text(json.dumps(result, ensure_ascii=False, indent=1), encoding="utf-8")
    print(markdown(result))


def changes(a):
    """The clean sentence runs whose first candidate differs, by what became of them, with examples drawn at random."""
    before, after = ({r["id"]: r for r in load(name)[0] if r["set"] == "clean"} for name in (a.before, a.after))
    rng = random.Random(7)
    for mode, script in ((m, x) for m in ("full", "nine", "zhuyin") for x in "st"):
        ids = [i for i, r in after.items() if i in before and (r["mode"], r["script"]) == (mode, script)]
        differ = sorted(i for i in ids if before[i]["top1"] != after[i]["top1"])
        kind = lambda i: "right now" if after[i]["rank"] == "1" else "wrong now" if before[i]["rank"] == "1" else "neither"
        counts = collections.Counter(map(kind, differ))
        print(f"\n{mode}.{script}: {len(differ)} of {len(ids)} differ; " + ", ".join(f"{k} {counts[k]}" for k in ("right now", "wrong now", "neither")))
        for i in rng.sample(differ, min(10, len(differ))):
            print(f"- [{kind(i)}] {after[i]['text']}: {before[i]['top1']} -> {after[i]['top1']}")


def markdown(result):
    """One row per engine x set x mode: value [95 % interval]."""
    ci = lambda s, k, f: f"{f(s[k])} [{f(s['ci95'][k][0])}, {f(s['ci95'][k][1])}]"
    p = lambda x: f"{100 * x:.1f}"
    lines = ["| engine | set.mode | sentences | sentence top-1 % | top-1 % past letters | greedy CER % | MRR | top-3 % | KSPC | unreachable % | key ms p50/p95/p99 |",
             "|---|---|---|---|---|---|---|---|---|---|---|"]
    for name, res in result.items():
        for key, s in res.items():
            if isinstance(s, dict) and "ci95" in s:
                lines.append(f"| {name} | {key} | {s['n']} | {ci(s, 'sent_top1', p)} | {ci(s, 'sent_top1_but_letters', p)} | {ci(s, 'cer', lambda x: f'{100 * x:.2f}')} | "
                             f"{ci(s, 'mrr', lambda x: f'{x:.3f}')} | {ci(s, 'top3', p)} | {ci(s, 'kspc', lambda x: f'{x:.3f}')} | "
                             f"{ci(s, 'unreachable', p)} | {s['key_ms']['p50']}/{s['key_ms']['p95']}/{s['key_ms']['p99']} |")
    lines += ["", "| engine | abbreviations (set: n, top-1 %, top-3 %, MRR, unlisted %) | single-char rank p50/p75/p90/p95/p99 (occurrence-weighted) | rank-1 % | page-1 % | peak footprint MB/process |",
              "|---|---|---|---|---|---|"]
    for name, res in result.items():
        ab = "; ".join(f"{k.split('.')[0]}: {v['n']}, {p(v['top1'])}, {p(v['top3'])}, {v['mrr']:.3f}, {p(v['unlisted'])}"
                       for k, v in res.items() if k.endswith(".abbrev"))
        c = res.get("char_rank", {})
        ranks = "/".join(str(c.get(f"p{q}")) for q in (50, 75, 90, 95, 99))
        lines.append(f"| {name} | {ab} | {ranks} | {p(c.get('share_rank1', float('nan')))} | {p(c.get('share_page1', float('nan')))} | "
                     f"{res['peak_footprint_mb_per_process']} |")
    lines += ["", "| engine | set.mode | runs (2+ chars) | longest prefix partial rank p50/p75/p90/p95/p99 | page-1 % | listed % |",
              "|---|---|---|---|---|---|"]
    for name, res in result.items():
        for key, s in res.items():
            pr = s.get("prefix_rank") if isinstance(s, dict) else None
            if pr:
                ranks = "/".join("–" if pr[f"p{q}"] == UNLISTED else str(pr[f"p{q}"]) for q in (50, 75, 90, 95, 99))
                lines.append(f"| {name} | {key} | {pr['runs']} | {ranks} | {p(pr['share_page1'])} | {p(pr['share_listed'])} |")
    d = lambda t, f: f"{f(t[0])} [{f(t[1])}, {f(t[2])}]"
    pp = lambda x: f"{100 * x:+.2f}"
    for name, res in result.items():
        for key, diffs in res.items():
            if key.startswith("minus_"):
                lines += ["", f"Paired, same sentences: {name} minus {key[6:]} (95 % bootstrap interval)", "",
                          "| set.mode | Δ sentence top-1 pp | Δ past letters pp | Δ greedy CER pp | Δ MRR | Δ top-3 pp | Δ KSPC |", "|---|---|---|---|---|---|---|"]
                lines += [f"| {k} | {d(v['sent_top1'], pp)} | {d(v['sent_top1_but_letters'], pp)} | {d(v['cer'], pp)} | {d(v['mrr'], lambda x: f'{x:+.3f}')} | "
                          f"{d(v['top3'], pp)} | {d(v['kspc'], lambda x: f'{x:+.3f}')} |" for k, v in diffs.items()]
            if key.startswith("ranks_minus_"):
                lines += ["", f"Paired ranks: {name} minus {key[12:]} (a lower rank is better; unlisted counts as {LAST})", "",
                          "| group | n | Δ mean rank | Δ first-place pp | Δ page-1 pp |", "|---|---|---|---|---|"]
                lines += [f"| {k} | {v['n']} | {d(v['mean_rank'], lambda x: f'{x:+.3f}')} | {d(v['rank1'], pp)} | {d(v['page1'], pp)} |"
                          for k, v in diffs.items()]
    return "\n".join(lines)


def main():
    p = argparse.ArgumentParser()
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("lexicon")
    r.add_argument("--bin", required=True)
    r.add_argument("--commit", required=True)
    r.add_argument("--name", required=True)
    r.add_argument("--items", default=str(EVAL / "items.tsv"))
    r.add_argument("--shards", type=int, default=2)
    q = sub.add_parser("report")
    q.add_argument("names", nargs="+")
    q.add_argument("--boot", type=int, default=1000)
    q.add_argument("--json", help="also write the full numbers (per source) here")
    c = sub.add_parser("changes")
    c.add_argument("before")
    c.add_argument("after")
    a = p.parse_args()
    {"run": run, "report": report, "changes": changes}[a.cmd](a)


if __name__ == "__main__":
    main()
