#!/bin/bash
# Regenerates fixtures/layout/ios/*.json from the iOS keyboard's own geometry sources.
#   bash gen/run-ios.sh <path to the Meowpuut-iOS checkout> [ref, default release/next-ios-2]
# The host sources are read with `git show <ref>:…` into a temporary folder: the host checkout is not touched.
# They are compiled for this Mac with swiftc, as scripts/test-ios.sh compiles the keyboard's unit tests
# (no simulator, no device).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
host="${1:?usage: run-ios.sh <Meowpuut-iOS checkout> [ref]}"
ref="${2:-release/next-ios-2}"
commit="$(git -C "$host" rev-parse "$ref^{commit}")"
export DEVELOPER_DIR="${MEOWPUUT_XCODE_DIR:-/Applications/Xcode.app/Contents/Developer}"
# The KeyTouchModel test's source list in scripts/test-ios.sh, and the candidate strip.
sources=(iOS/tests/Support/InputMode.swift iOS/InterfaceText.swift iOS/SharedKeyboardSettings.swift
  iOS/Keyboard/KeyboardGeometry.swift Sources/Appearance.swift Sources/CatSprites.swift Sources/CatSpriteData.swift
  iOS/Keyboard/KeyboardKeys.swift iOS/Keyboard/ZhuyinDynamic.swift iOS/Keyboard/ZhuyinPinyinHints.swift
  iOS/Keyboard/CandidateStripLayout.swift)
work="$(mktemp -d "${TMPDIR:-/tmp}/layout-fixtures-ios.XXXXXX")"
# The temporary folder is left to the system's temp cleanup.
files=()
for f in "${sources[@]}"; do
  mkdir -p "$work/src/$(dirname "$f")"
  git -C "$host" show "$commit:$f" > "$work/src/$f"
  files+=("$work/src/$f")
done
xcrun swiftc -O "${files[@]}" "$here/ios/main.swift" -o "$work/geomdump"
out="$here/../ios"
mkdir -p "$out"
touch "$work/stamp"
"$work/geomdump" "$out" "$commit"
# A case this run no longer writes is stale: say so, so it is removed by hand with the change that dropped it.
stale="$(find "$out" -name '*.json' ! -newer "$work/stamp")"
[ -z "$stale" ] || { echo "stale fixtures (not written by this run):" >&2; echo "$stale" >&2; exit 1; }
