#!/usr/bin/env python3
"""Multi-threaded OpenAI GPT corpus & full-domain lexicon expander for Meowpuut-Core.

Features:
  - High-concurrency ThreadPoolExecutor runner (--workers 32..64) with rate-limit backoff.
  - Auto model capability handling (GPT-5 reasoning_effort=minimal vs GPT-4.1 temperature).
  - Real-time token/USD ledger + hard --max-budget-usd circuit breaker + crash-safe resume.
  - Delegates quality audit & DataSources ingestion to scripts/openai_ingest.py.

Examples:
  export OPENAI_API_KEY="sk-..."
  python3 scripts/openai_corpus_expander.py models
  python3 scripts/openai_corpus_expander.py run --mode both --model gpt-6-luna --workers 48 --max-budget-usd 20
  python3 scripts/openai_corpus_expander.py ingest --run-dir .build/openai-expand/<run_id> --batch-id 10

>>> estimate_usd("gpt-6-luna", 1000000, 0, 1000000)
0.6
>>> is_reasoning_model("gpt-6-luna"), is_reasoning_model("gpt-4.1-mini")
(True, False)
"""
import argparse
import concurrent.futures
import json
import os
import random
import sys
import threading
import time
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
import openai_ingest  # noqa: E402
import openai_prompts  # noqa: E402

# Standard online API pricing ($ per 1M tokens: input, cached_input, output)
PRICING = {
    "gpt-6-luna": (0.10, 0.01, 0.50),
    "gpt-5.6-luna": (0.20, 0.02, 1.00),
    "gpt-5-nano": (0.05, 0.005, 0.40),
    "gpt-5-mini": (0.25, 0.025, 2.00),
    "gpt-5": (1.25, 0.125, 10.00),
    "gpt-5.1": (1.25, 0.125, 10.00),
    "gpt-5.2": (1.75, 0.175, 14.00),
    "gpt-4.1-nano": (0.10, 0.025, 0.40),
    "gpt-4.1-mini": (0.40, 0.10, 1.60),
    "gpt-4.1": (2.00, 0.50, 8.00),
    "gpt-4o-mini": (0.15, 0.075, 0.60),
    "gpt-4o": (2.50, 1.25, 10.00),
}


def is_reasoning_model(model: str) -> bool:
    m = model.lower()
    return m.startswith(("gpt-6", "gpt-5", "o1", "o3", "o4")) or "luna" in m


def model_prices(model: str) -> tuple[float, float, float]:
    m = model.lower()
    for key in sorted(PRICING, key=len, reverse=True):
        if m == key or m.startswith(key + "-"):
            return PRICING[key]
    return (0.40, 0.10, 1.60)


def estimate_usd(model: str, in_tok: int, cached_tok: int, out_tok: int) -> float:
    p_in, p_cache, p_out = model_prices(model)
    uncached = max(0, in_tok - cached_tok)
    return round((uncached * p_in + cached_tok * p_cache + out_tok * p_out) / 1e6, 6)


def make_client():
    from openai import OpenAI
    api_key = os.environ.get("OPENAI_API_KEY")
    if not api_key:
        raise SystemExit("ERROR: 請先設定環境變數 OPENAI_API_KEY（例如 export OPENAI_API_KEY='sk-...'）")
    base_url = os.environ.get("OPENAI_BASE_URL") or None
    return OpenAI(api_key=api_key, base_url=base_url, max_retries=0, timeout=180.0)


def call_once(client, model: str, task: dict, max_out: int, reasoning_effort: str, temp: float) -> dict:
    msgs = [
        {"role": "system", "content": task["system"]},
        {"role": "user", "content": task["user"]},
    ]
    kwargs = {"model": model, "messages": msgs}
    if is_reasoning_model(model):
        kwargs["max_completion_tokens"] = max_out
        if reasoning_effort and reasoning_effort != "default":
            kwargs["reasoning_effort"] = reasoning_effort
        if reasoning_effort == "none":
            kwargs["temperature"] = temp
    else:
        kwargs["max_tokens"] = max_out
        kwargs["temperature"] = temp

    for attempt in range(7):
        try:
            resp = client.chat.completions.create(**kwargs)
            text = (resp.choices[0].message.content or "") if resp.choices else ""
            u = resp.usage
            in_tok = getattr(u, "prompt_tokens", 0) or 0
            out_tok = getattr(u, "completion_tokens", 0) or 0
            p_det = getattr(u, "prompt_tokens_details", None)
            c_det = getattr(u, "completion_tokens_details", None)
            cached_tok = getattr(p_det, "cached_tokens", 0) or 0
            reason_tok = getattr(c_det, "reasoning_tokens", 0) or 0
            return {
                "id": task["id"], "mode": task["mode"], "field": task["field"],
                "register": task["register"], "script": task["script"],
                "model": model, "text": text, "in_tok": in_tok,
                "cached_tok": cached_tok, "out_tok": out_tok, "reason_tok": reason_tok,
                "usd": estimate_usd(model, in_tok, cached_tok, out_tok),
            }
        except Exception as e:
            msg = str(e)
            if "reasoning_effort" in msg and "reasoning_effort" in kwargs:
                kwargs.pop("reasoning_effort", None)
                continue
            if "temperature" in msg and "temperature" in kwargs:
                kwargs.pop("temperature", None)
                continue
            if "max_tokens" in msg and "max_tokens" in kwargs:
                kwargs["max_completion_tokens"] = kwargs.pop("max_tokens")
                continue
            status = getattr(e, "status_code", None)
            retryable = status in (408, 409, 429, 500, 502, 503, 504) or "rate" in msg.lower() or "timeout" in msg.lower()
            if not retryable or attempt == 6:
                raise
            time.sleep(min(45.0, (1.6 ** attempt) + random.uniform(0.2, 1.5)))
    raise RuntimeError("unreachable")


def cmd_models(_args):
    client = make_client()
    ids = sorted(m.id for m in client.models.list().data)
    picks = [m for m in ids if any(k in m for k in ("luna", "gpt-6", "gpt-5", "gpt-4.1", "gpt-4o"))]
    print(f"Total models accessible: {len(ids)}")
    print("Recommended candidates available on your key:")
    for m in picks:
        p = model_prices(m)
        print(f"  - {m:32s}  est $/1M in={p[0]:.3f} cache={p[1]:.4f} out={p[2]:.2f}")


def build_task_list(args) -> list[dict]:
    tasks = []
    if args.mode in ("terms", "both"):
        tasks.extend(openai_prompts.build_term_tasks(args.term_reqs, args.terms_per_req, args.seed))
    if args.mode in ("sentences", "both"):
        tasks.extend(openai_prompts.build_sentence_tasks(args.sent_reqs, args.lines_per_req, args.seed + 1))
    return tasks


def cmd_run(args):
    run_dir = Path(args.out_dir) if args.out_dir else (ROOT / ".build/openai-expand" / f"{args.model}-{args.mode}-{int(time.time())}")
    run_dir.mkdir(parents=True, exist_ok=True)
    ckpt = run_dir / "responses.jsonl"

    done_ids: set[str] = set()
    spent_usd = 0.0
    if ckpt.exists():
        for ln in ckpt.read_text(encoding="utf-8", errors="ignore").splitlines():
            if ln.strip():
                rec = json.loads(ln)
                done_ids.add(rec["id"])
                spent_usd += float(rec.get("usd", 0.0))

    tasks = [t for t in build_task_list(args) if t["id"] not in done_ids]
    print(f"Run dir: {run_dir}")
    print(f"Model: {args.model} | Workers: {args.workers} | Remaining: {len(tasks)} (done={len(done_ids)}, spent=${spent_usd:.2f})")
    if not tasks:
        return

    client = make_client()
    lock = threading.Lock()
    stop_evt = threading.Event()
    stats = Counter(ok=0, err=0, in_tok=0, cached_tok=0, out_tok=0, reason_tok=0, lines=0)
    t0 = time.time()

    def worker(task: dict):
        if stop_evt.is_set():
            return None
        max_out = args.max_out_terms if task["mode"] == "terms" else args.max_out_sent
        return call_once(client, args.model, task, max_out, args.reasoning_effort, args.temperature)

    with open(ckpt, "a", encoding="utf-8") as fout, concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as pool:
        pending = {}
        it = iter(tasks)
        for _ in range(min(args.workers * 2, len(tasks))):
            t = next(it, None)
            if t is not None:
                pending[pool.submit(worker, t)] = t

        while pending:
            done_futs, _ = concurrent.futures.wait(pending, return_when=concurrent.futures.FIRST_COMPLETED)
            for fut in done_futs:
                task = pending.pop(fut)
                try:
                    res = fut.result()
                except Exception as exc:
                    stats["err"] += 1
                    print(f"[ERR] {task['id']}: {exc}", file=sys.stderr)
                    res = None

                if res is not None:
                    n_lines = sum(1 for x in res["text"].splitlines() if x.strip())
                    with lock:
                        fout.write(json.dumps(res, ensure_ascii=False) + "\n")
                        fout.flush()
                        spent_usd += res["usd"]
                        stats["ok"] += 1
                        stats["in_tok"] += res["in_tok"]
                        stats["cached_tok"] += res["cached_tok"]
                        stats["out_tok"] += res["out_tok"]
                        stats["reason_tok"] += res["reason_tok"]
                        stats["lines"] += n_lines
                        if spent_usd >= args.max_budget_usd:
                            stop_evt.set()
                        if stats["ok"] % max(1, args.log_every) == 0 or stop_evt.is_set():
                            tps = stats["out_tok"] / max(0.1, time.time() - t0)
                            print(
                                f"[{stats['ok']}/{len(tasks)}] err={stats['err']} lines={stats['lines']:,} "
                                f"out={stats['out_tok']/1e6:.2f}M ({tps:.0f} tok/s) reason={stats['reason_tok']:,} "
                                f"cost=${spent_usd:.2f}/${args.max_budget_usd:.2f}"
                            )

                if not stop_evt.is_set():
                    nxt = next(it, None)
                    if nxt is not None:
                        pending[pool.submit(worker, nxt)] = nxt

    print(f"DONE: ok={stats['ok']} err={stats['err']} lines={stats['lines']:,} spent=${spent_usd:.2f} run_dir={run_dir}")


def cmd_batch_export(args):
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    tasks = build_task_list(args)
    with open(out, "w", encoding="utf-8") as f:
        for t in tasks:
            max_out = args.max_out_terms if t["mode"] == "terms" else args.max_out_sent
            body = {"model": args.model, "messages": [{"role": "system", "content": t["system"]}, {"role": "user", "content": t["user"]}]}
            if is_reasoning_model(args.model):
                body["max_completion_tokens"] = max_out
                if args.reasoning_effort and args.reasoning_effort != "default":
                    body["reasoning_effort"] = args.reasoning_effort
                if args.reasoning_effort == "none":
                    body["temperature"] = args.temperature
            else:
                body["max_tokens"] = max_out
                body["temperature"] = args.temperature
            f.write(json.dumps({"custom_id": t["id"], "method": "POST", "url": "/v1/chat/completions", "body": body}, ensure_ascii=False) + "\n")
    print(f"Exported {len(tasks)} OpenAI Batch API requests to {out}")


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("models", help="List accessible OpenAI models and estimated $/1M pricing")

    for name in ("run", "batch-export"):
        p = sub.add_parser(name)
        p.add_argument("--mode", choices=["terms", "sentences", "both"], default="both")
        p.add_argument("--model", default="gpt-6-luna")
        p.add_argument("--term-reqs", type=int, default=400)
        p.add_argument("--terms-per-req", type=int, default=160)
        p.add_argument("--sent-reqs", type=int, default=2000)
        p.add_argument("--lines-per-req", type=int, default=200)
        p.add_argument("--max-out-terms", type=int, default=4096)
        p.add_argument("--max-out-sent", type=int, default=5500)
        p.add_argument("--reasoning-effort", default="none", help="For GPT-6 Luna / GPT-5: none/minimal/low/default")
        p.add_argument("--temperature", type=float, default=0.92)
        p.add_argument("--seed", type=int, default=20261127)
        if name == "run":
            p.add_argument("--workers", type=int, default=48)
            p.add_argument("--max-budget-usd", type=float, required=True)
            p.add_argument("--out-dir", default="")
            p.add_argument("--log-every", type=int, default=10)
        else:
            p.add_argument("--out", default=str(ROOT / ".build/openai-expand/batch.jsonl"))

    pi = sub.add_parser("ingest", help="Audit, deduplicate, filter eval leaks, and ingest into DataSources")
    pi.add_argument("--run-dir", required=True)
    pi.add_argument("--batch-id", default="10")
    pi.add_argument("--dry-run", action="store_true")

    args = ap.parse_args()
    if args.cmd == "ingest":
        openai_ingest.ingest_run(Path(args.run_dir), args.batch_id, args.dry_run)
    else:
        {"models": cmd_models, "run": cmd_run, "batch-export": cmd_batch_export}[args.cmd](args)


if __name__ == "__main__":
    main()
