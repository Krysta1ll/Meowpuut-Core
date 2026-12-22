#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
OUT="${1:-.build/lexicon}"
mkdir -p .build "$OUT"
# Written again at the end: an interrupted build must not pass for a finished one.
rm -f "$OUT/lexicon-source.txt"
converter="$(mktemp -d "$PWD/.build/converter.XXXXXX")"
stage="$(mktemp -d "$PWD/.build/stage.XXXXXX")"
trap 'rm -rf "$converter" "$stage"' EXIT

swiftc scripts/ConvertScript.swift -o "$converter/convert-script"
# Compile source TSVs / Japanese / Emoji / Zhuyin metadata into an ephemeral staging dir,
# then emit ONLY the slim MeowNano-Universal runtime bundle (~12.4 MiB vs 132+ MiB legacy!).
python3 scripts/compile-native-lexicon.py "$stage" "$converter/convert-script"

# Pack unified MEOWNANO-BASE-1 (`mimo_base.bin`, ~8.09 MB: INT4 neural core + MEOWTAB-V7 + Hot-Delta).
# Replaces legacy mimo_base.bin (91M), mimo_pairs.bin (18M), mimo_trigrams.bin (4.2M),
# mimo_nlm.bin (5.2M), and mimo_assoc.bin (6.0M)!
python3 scripts/pack_meownano_base.py --lexicon-src "$stage" --out "$OUT/mimo_base.bin" --converter "$converter/convert-script"

# Copy runtime companion artifacts (excluding legacy 91M/18M/42M/21M tables!)
for f in mimo_jp.bin associations.json native-japanese.json native-japanese.tsv; do
  [ -f "$stage/$f" ] && cp "$stage/$f" "$OUT/$f"
done
python3 -I scripts/mimo_jp_binary.py stamp "$OUT/mimo_jp.bin" "$OUT/mimo_base.bin"
# The source reading tables stay beside the bundle for the checks (check-mimo-jp.py, build-windows-check.sh);
# no client ships them.
mkdir -p "$OUT/check-sources"
cp "$stage/native-pinyin.tsv" "$stage/native-zhuyin.tsv" "$stage/tone-uses.tsv" "$OUT/check-sources/"
# The syllables the lexicon is read with, for the dynamic Zhuyin layout of the keyboards.
python3 -I scripts/zhuyin_syllables.py "$stage/native-zhuyin.tsv" "$OUT/zhuyin-syllables.tsv"
# Slim standalone English lexicon (`mimo_en.bin`, 1.20 MB: 30k words + 40k pairs).
python3 -I scripts/mimo_en_binary.py "$OUT/mimo_en.bin"
# Japanese next-word politeness table (`mimo_jp_next.bin`, 1.4 MB; zero Japanese regression).
python3 -I scripts/mimo_jp_next.py pack "$OUT/mimo_jp_next.bin"
python3 scripts/copy-lexicon-notices.py "$OUT/Licenses"
# The never-volunteer list as the clients read it (hashes, no readable text; Sources/NeverVolunteer.swift).
python3 scripts/blocked_terms.py --client "$OUT/never-volunteer.txt"
if [ -f DataSources/mimo-cangjie/mimo_cangjie.bin ]; then
  cp DataSources/mimo-cangjie/mimo_cangjie.bin "$OUT/mimo_cangjie.bin"
fi
if [ -f DataSources/mimo-cangjie/UNICODE-LICENSE.txt ]; then
  mkdir -p "$OUT/Licenses"
  cp DataSources/mimo-cangjie/UNICODE-LICENSE.txt "$OUT/Licenses/Unicode-Unihan.txt"
fi
# Remove any stale legacy binaries if rebuilding into an existing directory.
rm -f "$OUT/mimo_pairs.bin" "$OUT/mimo_trigrams.bin" "$OUT/mimo_nlm.bin" "$OUT/mimo_assoc.bin" \
      "$OUT/native-pinyin.tsv" "$OUT/native-zhuyin.tsv" "$OUT/language-evidence.sqlite"
# Asks the engine of this checkout: a lexicon that volunteers a listed word, or that cannot be asked, gets no stamp.
# The typos (four keys in five) are for a release: check-no-volunteer.py without --skip-typos.
python3 scripts/check-no-volunteer.py --resources "$OUT" --skip-typos --show 0
python3 -I scripts/packed_lexicon.py stamp "$OUT"
