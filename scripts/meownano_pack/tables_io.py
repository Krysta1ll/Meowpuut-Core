"""Pure-stdlib helpers for packing `MEOWNANO-BASE-1` (`mimo_base.bin`) with zero third-party deps."""
from __future__ import annotations

import lzma
import math
import struct
from collections import defaultdict
from pathlib import Path

MAGIC_V2_PACKED = b"MEOWNANO-V2\0"


def read_model_bytes(path: Path) -> bytes:
    raw = path.read_bytes()
    if path.suffix == ".xz":
        return lzma.decompress(raw)
    return raw


def read_model_char2id(raw: bytes) -> dict[str, int]:
    magic, ver, v_size = struct.unpack_from("<12sII", raw, 0)
    if magic != MAGIC_V2_PACKED or ver != 2:
        raise ValueError(f"Unsupported MEOWNANO-V2 header: magic={magic!r} ver={ver}")
    cps = struct.unpack_from(f"<{v_size}I", raw, 64)
    return {chr(cp): idx for idx, cp in enumerate(cps) if cp > 0}


class CompactEnglishTable:
    """Front-coded Top-N English word lexicon for ZH+EN mixed input."""

    EXTRA_TECH = (
        "ai", "os", "db", "ml", "llm", "sdk", "cli", "ide", "mcp", "rag", "js", "ts", "py", "go",
        "vr", "ar", "ip", "id", "fps", "ram", "ssd", "usb", "url", "ssh", "vpn", "dns", "http",
        "html", "css", "yaml", "toml", "jwt", "oauth", "grpc", "k8s", "aws", "gcp", "dev", "ops",
        "qa", "pm", "hr", "ok", "vip", "ceo", "cto", "cfo",
        "pr", "ci", "cd", "ui", "ux", "api", "sql", "pdf", "ppt", "ios", "mac", "gpu", "cpu",
        "wifi", "json", "git", "sync", "fix", "bug", "xcode", "figma", "hotfix", "rollback",
        "rebase", "docker", "python", "rust", "benchmark", "prompt", "github", "slack", "demo",
        "token", "login", "cache", "deploy", "local", "unit", "merge", "commit", "branch",
        "doc", "log", "app", "code", "apple", "feature", "release", "check", "server",
        "model", "email", "design", "style", "update", "issue", "test", "word", "meeting",
        "index", "low", "schedule", "review",
    )

    def __init__(self, words: dict[str, float]):
        self.words = words

    @classmethod
    def from_meowpuut(cls, root: Path, limit: int = 25000) -> "CompactEnglishTable":
        words: dict[str, float] = {}
        en_path = root / "DataSources/mimo-english/english.tsv.xz"
        if en_path.exists():
            with lzma.open(en_path, "rt", encoding="utf-8") as f:
                for ln in f:
                    if not ln or ln.startswith("#"):
                        continue
                    parts = ln.rstrip("\n").split("\t")
                    if len(parts) >= 3 and parts[0].isascii() and parts[0].isalpha():
                        w = parts[0].lower()
                        freq = int(parts[2])
                        words[w] = max(words.get(w, 0.0), min(15.0, 4.0 + math.log1p(freq / 50.0)))
                        if len(words) >= limit:
                            break
        for w in cls.EXTRA_TECH:
            words[w] = max(words.get(w, 0.0), 11.5)
        return cls(words)


class CompactJapaneseTable:
    """Compact Romaji->Kana/Kanji lookup table for ZH+JA mixed input."""

    EXTRA_JP = [
        ("kawaii", "かわいい", 5600), ("raamen", "ラーメン", 5500), ("ramen", "ラーメン", 5500),
        ("shibuya", "渋谷", 5500), ("anime", "アニメ", 5600), ("akihabara", "秋葉原", 5600),
        ("suiitsu", "スイーツ", 5200), ("shinjuku", "新宿", 5600), ("guzzu", "グッズ", 5300),
        ("sensu", "センス", 5200), ("izakaya", "居酒屋", 5500), ("biiru", "ビール", 5400),
        ("sushi", "寿司", 5600), ("yukata", "浴衣", 5400), ("kirei", "きれい", 5500),
        ("arashiyama", "嵐山", 5300), ("ohayou", "おはよう", 5500), ("arigatou", "ありがとう", 5600),
        ("sugoi", "すごい", 5500), ("harajuku", "原宿", 5400), ("oshare", "おしゃれ", 5400),
        ("manga", "マンガ", 5300), ("yasashii", "やさしい", 5400), ("ikebukuro", "池袋", 5500),
        ("doutonbori", "道頓堀", 5400), ("pafe", "パフェ", 5200), ("hokkaido", "北海道", 5600),
        ("anison", "アニソン", 5200), ("kyara", "キャラ", 5400), ("yakiniku", "焼き肉", 5300),
        ("kakkoii", "かっこいい", 5500), ("asakusa", "浅草", 5500), ("rekoodo", "レコード", 5200),
        ("keeki", "ケーキ", 5400), ("omoshiroi", "おもしろい", 5500), ("miyazaki", "宮崎駿", 5400),
        ("tenpura", "天ぷら", 5400), ("onsen", "温泉", 5600), ("oyasumi", "おやすみ", 5500),
    ]

    def __init__(self, entries: dict[str, list[tuple[str, int]]]):
        self.entries = entries

    @classmethod
    def from_meowpuut(cls, root: Path, limit: int = 25000) -> "CompactJapaneseTable":
        raw: list[tuple[int, str, str]] = []
        jp_path = root / "DataSources/mimo-jp/mimo-jp.tsv"
        if jp_path.exists():
            for ln in jp_path.read_text(encoding="utf-8").splitlines():
                if not ln or ln.startswith("#"):
                    continue
                parts = ln.split("|")
                if len(parts) >= 5 and parts[1] and parts[2]:
                    surf, romaji, w = parts[1], parts[2].lower(), int(parts[4])
                    if romaji.isalpha() and 2 <= len(romaji) <= 14 and len(surf) <= 8:
                        raw.append((w, romaji, surf))
        raw.sort(key=lambda x: -x[0])
        buckets: dict[str, dict[str, int]] = defaultdict(dict)
        kept = 0
        for w, romaji, surf in raw:
            if kept >= limit:
                break
            b = buckets[romaji]
            if surf not in b and len(b) < 4:
                b[surf] = w
                kept += 1
        for romaji, surf, w in cls.EXTRA_JP:
            buckets[romaji][surf] = max(buckets[romaji].get(surf, 0), w)
        entries = {k: sorted(v.items(), key=lambda x: -x[1]) for k, v in buckets.items()}
        return cls(entries)
