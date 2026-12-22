#!/usr/bin/env python3
"""Builds Resources/Lexicon/emoji-picker.tsv, the emoji the keyboards' picker panels list, from
Unicode's emoji-test.txt (Emoji 15.0, DataSources/unicode-emoji, Unicode License v3).

  python3 scripts/build-emoji-picker.py          rewrite emoji-picker.tsv
  python3 scripts/build-emoji-picker.py --check  fail when the file differs from what this would write

Rows are `Traditional|Simplified group name<TAB>emoji`, groups in the order of the panel, emoji in the
order of emoji-test.txt. The first group (常用) is hand-picked below and repeats emoji of the others on
purpose; no other group repeats an emoji. Only the standard library; the output depends on nothing else.

What is kept: fully-qualified entries of Emoji 15.0 or older (iOS 17 is the oldest system, and newer emoji
draw as boxes), without skin-tone sequences (the picker types one tone) and without the Component group.
What is never offered (the product never volunteers political content): every flag of a country or
region (the Flags group except the five below), U+1F38C crossed flags, the peace symbol, and the map
of one country and a national monument. 🏁 🚩 🏴 🏳️ 🏴‍☠️ stay, under 活動.
"""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "DataSources/unicode-emoji/emoji-test.txt"
TARGET = ROOT / "Resources/Lexicon/emoji-picker.tsv"
MAX_VERSION = 15.0

# (group name, subgroups of emoji-test.txt), in panel order. A subgroup follows the order of the file.
PANEL = [
    ("表情|表情", ["face-smiling", "face-affection", "face-tongue", "face-hand", "face-neutral-skeptical", "face-sleepy",
                 "face-unwell", "face-hat", "face-glasses", "face-concerned", "face-negative", "face-costume",
                 "cat-face", "monkey-face"]),
    ("愛心|爱心", ["heart", "emotion"]),
    ("手勢|手势", ["hand-fingers-open", "hand-fingers-partial", "hand-single-finger", "hand-fingers-closed", "hands", "hand-prop"]),
    ("身體|身体", ["body-parts"]),
    ("人物|人物", ["person", "person-gesture", "person-role", "person-fantasy", "person-activity", "person-sport",
                 "person-resting", "family", "person-symbol"]),
    ("動物|动物", ["animal-mammal", "animal-bird", "animal-amphibian", "animal-reptile", "animal-marine", "animal-bug"]),
    ("植物|植物", ["plant-flower", "plant-other"]),
    ("飲食|饮食", ["food-fruit", "food-vegetable", "food-prepared", "food-asian", "food-marine", "food-sweet", "drink", "dishware"]),
    ("地點|地点", ["place-map", "place-geographic", "place-building", "place-religious", "place-other"]),
    ("交通|交通", ["transport-ground", "transport-water", "transport-air", "hotel"]),
    ("天氣|天气", ["time", "sky & weather"]),
    ("活動|活动", ["event", "award-medal", "sport", "game", "arts & crafts", "flag"]),
    ("服飾|服饰", ["clothing"]),
    ("音樂|音乐", ["sound", "music", "musical-instrument"]),
    ("物品|物品", ["phone", "computer", "light & video", "book-paper", "money", "mail", "writing", "office", "lock", "tool",
                 "science", "medical", "household", "other-object"]),
    ("符號|符号", ["transport-sign", "warning", "arrow", "religion", "zodiac", "av-symbol", "gender", "math", "punctuation",
                 "currency", "other-symbol", "keycap", "alphanum", "geometric"]),
]

# Of the Flags group only these stay (checkered, triangular, black, white, pirate).
KEPT_FLAGS = {"1F3C1", "1F6A9", "1F3F4", "1F3F3 FE0F", "1F3F4 200D 2620 FE0F"}
# Not offered: the Japan-shaped map, the Statue of Liberty, the peace symbol (the associations table bans it too).
LEFT_OUT = {"1F5FE", "1F5FD", "262E FE0F"}

# The first group: the emoji of the keyboards' earlier lists first (cats leading, the product is about two cats), then what is
# typed most. Written in any form; the fully-qualified one of the list is what the file gets.
COMMON = (
    "🐱 🐈 🐈‍⬛ 😺 😸 😹 😻 🙀 😿 😽 😼 😾 🐾 "
    "😀 😄 😁 😂 🤣 😊 😍 🥰 😘 😋 😎 🤔 🙄 😅 😢 😭 😡 😴 🥺 😳 🫠 😮 🙂 🙃 😉 😌 🥹 😤 "
    "👋 👍 👎 👌 ✌️ 👏 🙏 💪 🤝 🫶 "
    "❤️ 💕 💖 💔 ✨ 🔥 💯 ✅ ❌ ❗ ❓ 💤 🎉 🎂 🎁 🌸 🌈 ☀️ 🌙 ⭐ "
    "🍜 🍙 🍣 🍰 ☕ 🧋 🍵 🍎 🍓 🐶 🐻 🐼 🐰 🦊 🎵 🎮 📷 📚 ✈️ 🚗 🏠 ⏰"
).split()


def plain(symbol):
    """The emoji without variation selectors, to compare spellings of one emoji."""
    return symbol.replace("️", "")


def read(path):
    """[(group, subgroup, code points text, emoji, version)] of the fully-qualified lines."""
    rows, group, subgroup = [], "", ""
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.startswith("# group:"):
            group = line.split(":", 1)[1].strip()
        elif line.startswith("# subgroup:"):
            subgroup = line.split(":", 1)[1].strip()
        elif line and not line.startswith("#"):
            codes, rest = line.split(";", 1)
            status, comment = rest.split("#", 1)
            if status.strip() != "fully-qualified":
                continue
            symbol, version = comment.split()[:2]
            rows.append((group, subgroup, codes.strip(), symbol, float(version[1:])))
    return rows


def build(rows):
    kept = {}
    for group, subgroup, codes, symbol, version in rows:
        points = [int(c, 16) for c in codes.split()]
        if group == "Component" or version > MAX_VERSION or any(0x1F3FB <= p <= 0x1F3FF for p in points):
            continue
        if group == "Flags":
            if subgroup != "flag" or codes not in KEPT_FLAGS:
                continue
        if codes in LEFT_OUT or any(0x1F1E6 <= p <= 0x1F1FF for p in points):
            continue
        kept.setdefault(subgroup, []).append(symbol)
    placed = set()
    out = []
    for name, subgroups in PANEL:
        for subgroup in subgroups:
            for symbol in kept.get(subgroup, []):
                out.append((name, symbol))
            placed.add(subgroup)
    missing = set(kept) - placed
    if missing:
        raise SystemExit(f"subgroups with no panel group: {sorted(missing)}")
    by_plain = {plain(symbol): symbol for _, symbol in out}
    common = []
    for item in COMMON:
        if plain(item) not in by_plain:
            raise SystemExit(f"{item} of COMMON is not in the list")
        common.append(by_plain[plain(item)])
    if len(set(common)) != len(common):
        raise SystemExit("COMMON repeats an emoji")
    return [("常用|常用", symbol) for symbol in common] + out


def main():
    rows = build(read(SOURCE))
    lines = [
        "# Emoji of the keyboards' picker panels, generated by scripts/build-emoji-picker.py from Unicode's emoji-test.txt",
        "# (Emoji 15.0, DataSources/unicode-emoji, Unicode License v3). Do not edit by hand. Columns, separated by a tab:",
        "# group named Traditional|Simplified, emoji. Groups are in panel order and emoji in the order of emoji-test.txt;",
        "# the first group is hand-picked and repeats emoji of the others. No skin-tone sequences, no flags of countries.",
    ] + [f"{name}\t{symbol}" for name, symbol in rows]
    text = "\n".join(lines) + "\n"
    if "--check" in sys.argv:
        if not TARGET.exists() or TARGET.read_text(encoding="utf-8") != text:
            raise SystemExit(f"{TARGET} is out of date: run python3 scripts/build-emoji-picker.py")
        print(f"{TARGET.name} is up to date")
        return
    TARGET.write_text(text, encoding="utf-8")
    groups = {}
    for name, _ in rows:
        groups[name] = groups.get(name, 0) + 1
    print(f"{TARGET.name}: {len(rows) - groups['常用|常用']} emoji (+{groups['常用|常用']} 常用) in {len(groups)} groups")
    for name, count in groups.items():
        print(f"  {name}\t{count}")


if __name__ == "__main__":
    main()
