#!/usr/bin/env python3
"""Train & quantize Meowpuut's 3.4MB Self-Normalizing Residual GRU Reranker (MIMO-NLM-1).

Runs on GCP Vertex AI V100/T4 CUDA GPU (or local Apple M4 MPS).
Phase 1: Causal LM pretraining with Self-Normalizing penalty (log Z(h) -> 0) on 2.1M+ MIT sentences.
Phase 2: Discriminative Stage-1 N-Best ListNet fine-tuning on real Rust Stage-1 hard negatives
         using the EXACT inference formula (single tied dot-product per char, zero softmax).
Phase 3: Symmetric per-row INT8 quantization -> MIMO-NLM-1 binary (~3.39 MB).

>>> import torch
>>> m = SelfNormGRU(vocab_size=64, hidden_dim=32, num_layers=2)
>>> x = torch.randint(0, 64, (2, 8))
>>> logits = m(x)
>>> logits.shape
torch.Size([2, 8, 64])
"""
import argparse
import gzip
import json
import math
import os
import struct
import subprocess
import time
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

MAGIC = b"MIMO-NLM-1\x00\x00"


class RMSNorm(nn.Module):
    def __init__(self, dim: int, eps: float = 1e-6):
        super().__init__()
        self.eps = eps
        self.weight = nn.Parameter(torch.ones(dim))

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        rms = torch.rsqrt(x.pow(2).mean(dim=-1, keepdim=True) + self.eps)
        return x * rms * self.weight


class SelfNormGRU(nn.Module):
    def __init__(self, vocab_size: int = 6400, hidden_dim: int = 320, num_layers: int = 2):
        super().__init__()
        self.vocab_size = vocab_size
        self.hidden_dim = hidden_dim
        self.num_layers = num_layers
        self.emb = nn.Embedding(vocab_size, hidden_dim)
        self.norms = nn.ModuleList([RMSNorm(hidden_dim) for _ in range(num_layers)])
        self.grus = nn.ModuleList([nn.GRU(hidden_dim, hidden_dim, batch_first=True) for _ in range(num_layers)])
        self.final_norm = RMSNorm(hidden_dim)
        self.out_bias = nn.Parameter(torch.zeros(vocab_size))
        nn.init.normal_(self.emb.weight, std=0.04)

    def hidden_states(self, x: torch.Tensor) -> torch.Tensor:
        h = self.emb(x)
        for norm, gru in zip(self.norms, self.grus):
            g_out, _ = gru(norm(h))
            h = h + g_out
        return self.final_norm(h)

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        o = self.hidden_states(x)
        return F.linear(o, self.emb.weight, self.out_bias)

    def score_targets(self, x_in: torch.Tensor, y_tgt: torch.Tensor, mask: torch.Tensor) -> torch.Tensor:
        """Exact inference-time self-normalized score: sum_t (<o_t, E[y_t]> + b[y_t])."""
        o = self.hidden_states(x_in)
        e_tgt = self.emb(y_tgt)
        b_tgt = self.out_bias[y_tgt]
        tok_scores = (o * e_tgt).sum(dim=-1) + b_tgt
        return (tok_scores * mask).sum(dim=-1)


def encode_lines(lines: list[str], char2id: dict[str, int], max_len: int = 44) -> list[list[int]]:
    out = []
    for s in lines:
        ids = [0] + [char2id.get(ch, 2) for ch in s[:max_len]] + [1]
        if len(ids) >= 5:
            out.append(ids)
    return out


def make_batches(seqs: list[list[int]], batch_size: int, rng: np.random.Generator):
    order = rng.permutation(len(seqs))
    # Length-bucketed mini-batches for minimal padding waste
    block = batch_size * 32
    for start in range(0, len(order), block):
        chunk = sorted(order[start : start + block], key=lambda idx: len(seqs[idx]))
        for b0 in range(0, len(chunk), batch_size):
            b = chunk[b0 : b0 + batch_size]
            if len(b) < 2:
                continue
            raw_mlen = max(len(seqs[i]) for i in b)
            # Snap to 3 fixed bucket sizes so MPS/CUDA allocators reuse memory cleanly (zero fragmentation)
            mlen = 17 if raw_mlen <= 17 else (29 if raw_mlen <= 29 else 46)
            x = np.zeros((len(b), mlen - 1), dtype=np.int64)
            y = np.full((len(b), mlen - 1), -100, dtype=np.int64)
            for r, idx in enumerate(b):
                s = seqs[idx]
                L = len(s) - 1
                x[r, :L] = s[:-1]
                y[r, :L] = s[1:]
            yield x, y


def quantize_rows_i8(mat: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    mat = mat.astype(np.float32, copy=False)
    amax = np.max(np.abs(mat), axis=1)
    scales = np.where(amax > 1e-8, amax / 127.0, 1.0).astype(np.float32)
    q = np.clip(np.rint(mat / scales[:, None]), -127, 127).astype(np.int8)
    return scales, q


def export_mimo_nlm(model: SelfNormGRU, vocab: list[int], nlm_weight: float, out_path: Path) -> None:
    model.eval()
    sd = {k: v.detach().cpu().float().numpy() for k, v in model.state_dict().items()}
    V, D, L = model.vocab_size, model.hidden_dim, model.num_layers
    assert len(vocab) == V

    buf = bytearray()
    buf += struct.pack("<12sIIIIfIIII16s", MAGIC, 1, V, D, L, float(nlm_weight), 0, 1, 2, 0, b"\x00" * 16)
    assert len(buf) == 64
    buf += np.array(vocab, dtype="<u4").tobytes()

    emb_s, emb_q = quantize_rows_i8(sd["emb.weight"])
    buf += emb_s.astype("<f4").tobytes()
    buf += emb_q.tobytes()
    buf += sd["out_bias"].astype("<f4").tobytes()

    for li in range(L):
        buf += sd[f"norms.{li}.weight"].astype("<f4").tobytes()
        w_ih_s, w_ih_q = quantize_rows_i8(sd[f"grus.{li}.weight_ih_l0"])
        buf += w_ih_s.astype("<f4").tobytes()
        buf += w_ih_q.tobytes()
        buf += sd[f"grus.{li}.bias_ih_l0"].astype("<f4").tobytes()

        w_hh_s, w_hh_q = quantize_rows_i8(sd[f"grus.{li}.weight_hh_l0"])
        buf += w_hh_s.astype("<f4").tobytes()
        buf += w_hh_q.tobytes()
        buf += sd[f"grus.{li}.bias_hh_l0"].astype("<f4").tobytes()

    buf += sd["final_norm.weight"].astype("<f4").tobytes()
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(bytes(buf))
    print(f"Exported {out_path} ({len(buf):,} bytes, {len(buf)/1e6:.2f} MB), nlm_weight={nlm_weight:.4f}")


def eval_dev(model: SelfNormGRU, dev_seqs: list[list[int]], device: torch.device) -> tuple[float, float]:
    model.eval()
    tot_ce = tot_z2 = tot_tok = 0.0
    rng = np.random.default_rng(0)
    with torch.no_grad():
        for x_np, y_np in make_batches(dev_seqs, 256, rng):
            x = torch.from_numpy(x_np).to(device)
            y = torch.from_numpy(y_np).to(device)
            logits = model(x)
            mask = (y != -100)
            ce = F.cross_entropy(logits.view(-1, model.vocab_size), y.view(-1), ignore_index=-100, reduction="sum")
            logz = torch.logsumexp(logits, dim=-1)
            z2 = (logz.pow(2) * mask).sum()
            tot_ce += ce.item()
            tot_z2 += z2.item()
            tot_tok += mask.sum().item()
    return tot_ce / max(1.0, tot_tok), math.sqrt(tot_z2 / max(1.0, tot_tok))


def finetune_nbest(model: SelfNormGRU, nbest_path: Path, char2id: dict[str, int], device: torch.device, epochs: int, lr: float) -> float:
    with gzip.open(nbest_path, "rt", encoding="utf-8") as f:
        rows = [json.loads(ln) for ln in f if ln.strip()]
    rng = np.random.default_rng(42)
    rng.shuffle(rows)
    n_val = min(4000, len(rows) // 10)
    val_rows, tr_rows = rows[:n_val], rows[n_val:]
    print(f"Phase 2 N-Best Fine-Tuning: train={len(tr_rows):,} val={len(val_rows):,}")

    # Learnable alpha (nlm_weight) initialized at 0.35
    log_alpha = nn.Parameter(torch.tensor(math.log(0.35), device=device))
    opt = torch.optim.AdamW(list(model.parameters()) + [log_alpha], lr=lr, weight_decay=0.01)

    def eval_nbest(subset):
        model.eval()
        alpha = log_alpha.exp().item()
        ok_s1 = ok_comb = 0
        with torch.no_grad():
            for i in range(0, len(subset), 64):
                batch = subset[i : i + 64]
                flat_in, flat_tgt, grp_slices, s1_all, gold_all = [], [], [], [], []
                off = 0
                for r in batch:
                    cands = r["cands"]
                    for c in cands:
                        ids = [0] + [char2id.get(ch, 2) for ch in c] + [1]
                        flat_in.append(ids[:-1]); flat_tgt.append(ids[1:])
                    grp_slices.append((off, off + len(cands))); off += len(cands)
                    s1_all.append(r["s1"]); gold_all.append(r["gold"])
                ml = max(len(z) for z in flat_in)
                xi = torch.zeros((len(flat_in), ml), dtype=torch.long, device=device)
                yt = torch.zeros((len(flat_in), ml), dtype=torch.long, device=device)
                mk = torch.zeros((len(flat_in), ml), dtype=torch.float32, device=device)
                for idx, (a, b) in enumerate(zip(flat_in, flat_tgt)):
                    xi[idx, :len(a)] = torch.tensor(a, dtype=torch.long)
                    yt[idx, :len(b)] = torch.tensor(b, dtype=torch.long)
                    mk[idx, :len(a)] = 1.0
                sc_nlm = model.score_targets(xi, yt, mk).cpu().numpy()
                for (a, b), s1, g in zip(grp_slices, s1_all, gold_all):
                    if g == 0: ok_s1 += 1
                    if int(np.argmax(np.array(s1) + alpha * sc_nlm[a:b])) == g: ok_comb += 1
        return ok_s1 / len(subset), ok_comb / len(subset), alpha

    s1_acc, pre_acc, a0 = eval_nbest(val_rows)
    print(f"  Before Phase 2: Stage-1={s1_acc*100:.2f}% -> Pretrained NLM (alpha={a0:.3f})={pre_acc*100:.2f}%")

    best_acc = pre_acc
    best_state = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}
    best_alpha = a0

    for ep in range(1, epochs + 1):
        model.train()
        rng.shuffle(tr_rows)
        tot_loss, steps = 0.0, 0
        for i in range(0, len(tr_rows), 48):
            batch = tr_rows[i : i + 48]
            flat_in, flat_tgt, grp_slices, s1_list, gold_list = [], [], [], [], []
            off = 0
            for r in batch:
                cands = r["cands"]
                for c in cands:
                    ids = [0] + [char2id.get(ch, 2) for ch in c] + [1]
                    flat_in.append(ids[:-1]); flat_tgt.append(ids[1:])
                grp_slices.append((off, off + len(cands))); off += len(cands)
                s1_list.append(r["s1"]); gold_list.append(r["gold"])
            ml = max(len(z) for z in flat_in)
            xi = torch.zeros((len(flat_in), ml), dtype=torch.long, device=device)
            yt = torch.zeros((len(flat_in), ml), dtype=torch.long, device=device)
            mk = torch.zeros((len(flat_in), ml), dtype=torch.float32, device=device)
            for idx, (a, b) in enumerate(zip(flat_in, flat_tgt)):
                xi[idx, :len(a)] = torch.tensor(a, dtype=torch.long)
                yt[idx, :len(b)] = torch.tensor(b, dtype=torch.long); mk[idx, :len(a)] = 1.0
            opt.zero_grad(set_to_none=True)
            sc_nlm = model.score_targets(xi, yt, mk)
            alpha = log_alpha.exp().clamp(0.05, 2.0)
            loss = sum(
                F.cross_entropy((torch.tensor(s1, dtype=torch.float32, device=device) + alpha * sc_nlm[a:b]).unsqueeze(0), torch.tensor([g], device=device))
                for (a, b), s1, g in zip(grp_slices, s1_list, gold_list)
            ) / len(batch)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            opt.step()
            tot_loss += loss.item(); steps += 1
        s1_a, v_acc, cur_a = eval_nbest(val_rows)
        print(f"  Phase 2 Epoch {ep}/{epochs}: loss={tot_loss/max(1,steps):.4f} val_acc={v_acc*100:.2f}% (Stage1={s1_a*100:.2f}%) alpha={cur_a:.4f}")
        if v_acc >= best_acc:
            best_acc = v_acc
            best_alpha = cur_a
            best_state = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}

    model.load_state_dict({k: v.to(device) for k, v in best_state.items()})
    return best_alpha


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--data-dir", required=True, help="Local dir or gs:// URI containing vocab.json, train.txt.gz, dev.txt.gz, nbest_train.jsonl.gz")
    ap.add_argument("--out-bin", required=True, help="Local path or gs:// URI for exported mimo_nlm.bin")
    ap.add_argument("--hidden-dim", type=int, default=320)
    ap.add_argument("--num-layers", type=int, default=2)
    ap.add_argument("--epochs", type=int, default=4)
    ap.add_argument("--nbest-epochs", type=int, default=3)
    ap.add_argument("--batch-size", type=int, default=384)
    ap.add_argument("--lr", type=float, default=2.5e-3)
    ap.add_argument("--sn-weight", type=float, default=0.10, help="Self-normalizing (log Z)^2 penalty weight")
    args = ap.parse_args()

    work = Path("/tmp/mimo_nlm_work")
    work.mkdir(parents=True, exist_ok=True)
    if args.data_dir.startswith("gs://"):
        fuse_dir = Path("/gcs") / args.data_dir[5:].rstrip("/")
        if (fuse_dir / "vocab.json").exists():
            local_data = fuse_dir
            print(f"Using Vertex AI GCS FUSE mount: {local_data}", flush=True)
        else:
            local_data = work / "data"
            local_data.mkdir(exist_ok=True)
            for fn in ("vocab.json", "train.txt.gz", "dev.txt.gz"):
                src = f"{args.data_dir.rstrip('/')}/{fn}"
                try:
                    subprocess.run(["gsutil", "cp", src, str(local_data / fn)], check=True)
                except FileNotFoundError:
                    subprocess.run(["gcloud", "storage", "cp", src, str(local_data / fn)], check=True)
    else:
        local_data = Path(args.data_dir)

    device = torch.device("cuda" if torch.cuda.is_available() else ("mps" if torch.backends.mps.is_available() else "cpu"))
    print(f"Device: {device} | hidden={args.hidden_dim} layers={args.num_layers} epochs={args.epochs}")

    vocab = json.loads((local_data / "vocab.json").read_text(encoding="utf-8"))
    char2id = {chr(cp): i for i, cp in enumerate(vocab) if i >= 3}
    with gzip.open(local_data / "train.txt.gz", "rt", encoding="utf-8") as f:
        train_seqs = encode_lines([ln.strip() for ln in f if ln.strip()], char2id)
    with gzip.open(local_data / "dev.txt.gz", "rt", encoding="utf-8") as f:
        dev_seqs = encode_lines([ln.strip() for ln in f if ln.strip()], char2id)
    print(f"Encoded train={len(train_seqs):,} dev={len(dev_seqs):,} vocab={len(vocab)}")

    model = SelfNormGRU(vocab_size=len(vocab), hidden_dim=args.hidden_dim, num_layers=args.num_layers).to(device)
    n_params = sum(p.numel() for p in model.parameters())
    print(f"Model params: {n_params:,}")

    opt = torch.optim.AdamW(model.parameters(), lr=args.lr, weight_decay=0.01)
    total_steps = args.epochs * (len(train_seqs) // args.batch_size + 1)
    sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, T_max=max(1, total_steps), eta_min=args.lr * 0.05)
    scaler = torch.cuda.amp.GradScaler(enabled=(device.type == "cuda"))

    rng = np.random.default_rng(20261129)
    t0 = time.time()
    for ep in range(1, args.epochs + 1):
        model.train()
        ce_sum = z2_sum = tok_sum = 0.0
        for step, (x_np, y_np) in enumerate(make_batches(train_seqs, args.batch_size, rng), 1):
            x = torch.from_numpy(x_np).to(device, non_blocking=True)
            y = torch.from_numpy(y_np).to(device, non_blocking=True)
            mask = (y != -100)
            opt.zero_grad(set_to_none=True)
            with torch.amp.autocast(device_type=device.type, dtype=torch.float16, enabled=(device.type == "cuda")):
                logits = model(x)
                ce = F.cross_entropy(logits.view(-1, len(vocab)), y.view(-1), ignore_index=-100)
                logz = torch.logsumexp(logits.float(), dim=-1)
                z2 = (logz.pow(2) * mask).sum() / mask.sum().clamp_min(1)
                loss = ce + args.sn_weight * z2
            scaler.scale(loss).backward()
            scaler.unscale_(opt)
            torch.nn.utils.clip_grad_norm_(model.parameters(), 1.0)
            scaler.step(opt)
            scaler.update()
            sched.step()
            nt = mask.sum().item()
            ce_sum += ce.item() * nt
            z2_sum += z2.item() * nt
            tok_sum += nt
            if step % 250 == 0 and device.type == "mps":
                torch.mps.empty_cache()
            if step % 500 == 0:
                print(f"  ep {ep} step {step}: ce={ce_sum/tok_sum:.3f} ppl={math.exp(min(20, ce_sum/tok_sum)):.2f} rms(logZ)={math.sqrt(z2_sum/tok_sum):.3f} elapsed={time.time()-t0:.0f}s", flush=True)
        d_ce, d_z = eval_dev(model, dev_seqs, device)
        print(f"Epoch {ep}/{args.epochs} DONE: dev_ce={d_ce:.3f} dev_ppl={math.exp(min(20, d_ce)):.2f} dev_rms_logZ={d_z:.4f} ({time.time()-t0:.0f}s)", flush=True)

    # Export Phase-1 pretrained checkpoint & binary before Phase-2 so Phase-1 work is always persisted!
    p1_bin = work / "mimo_nlm_phase1.bin"
    export_mimo_nlm(model, vocab, 0.35, p1_bin)
    if args.out_bin.startswith("gs://"):
        p1_uri = args.out_bin.replace(".bin", "_phase1.bin")
        fuse_p1 = Path("/gcs") / p1_uri[5:]
        if fuse_p1.parent.exists():
            fuse_p1.write_bytes(p1_bin.read_bytes())
        else:
            try:
                subprocess.run(["gsutil", "cp", str(p1_bin), p1_uri], check=True)
            except FileNotFoundError:
                subprocess.run(["gcloud", "storage", "cp", str(p1_bin), p1_uri], check=True)
        print(f"Saved Phase-1 binary to {p1_uri}", flush=True)

    alpha = 0.35
    nbest_file = local_data / "nbest_train.jsonl.gz"
    if not nbest_file.exists() and args.data_dir.startswith("gs://"):
        # Re-check via gsutil/gcloud in case it finished uploading during Phase 1
        src_nb = f"{args.data_dir.rstrip('/')}/nbest_train.jsonl.gz"
        dst_nb = work / "nbest_train.jsonl.gz"
        for cmd in (["gsutil", "cp", src_nb, str(dst_nb)], ["gcloud", "storage", "cp", src_nb, str(dst_nb)]):
            try:
                if subprocess.run(cmd, check=False).returncode == 0 and dst_nb.exists():
                    nbest_file = dst_nb
                    break
            except FileNotFoundError:
                pass
    if nbest_file.exists() and args.nbest_epochs > 0:
        alpha = finetune_nbest(model, nbest_file, char2id, device, args.nbest_epochs, lr=3e-4)
        d_ce2, d_z2 = eval_dev(model, dev_seqs, device)
        print(f"After Phase 2: dev_ce={d_ce2:.3f} dev_ppl={math.exp(min(20, d_ce2)):.2f} dev_rms_logZ={d_z2:.4f}", flush=True)

    local_out = work / "mimo_nlm.bin" if args.out_bin.startswith("gs://") else Path(args.out_bin)
    export_mimo_nlm(model, vocab, alpha, local_out)
    if args.out_bin.startswith("gs://"):
        fuse_out = Path("/gcs") / args.out_bin[5:]
        if fuse_out.parent.exists():
            fuse_out.write_bytes(local_out.read_bytes())
            print(f"Wrote final binary via GCS FUSE to {fuse_out}", flush=True)
        else:
            try:
                subprocess.run(["gsutil", "cp", str(local_out), args.out_bin], check=True)
            except FileNotFoundError:
                subprocess.run(["gcloud", "storage", "cp", str(local_out), args.out_bin], check=True)
            print(f"Uploaded final binary to {args.out_bin}", flush=True)


if __name__ == "__main__":
    main()
