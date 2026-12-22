#!/usr/bin/env bash
# Proves that a theme saved by the apps' Studios (crates/meowpuut-kdl/tests/fixtures/compat/new-studio-save.meow) works
# on older Cores and on this one: for each revision, a temporary `git worktree` gets scripts/compat-old-core/harness.rs
# and the fixture, and runs the harness through the C ABI (mkd_thm_compile, mkd_layout_resolve, mkd_layout_hit).
#   - A Core without the host grid (the iOS 1.6.0 pin b45c95b, and 3293f33): the theme compiles, every key solves
#     exactly as with the `//@mew` lines deleted, and each key is hit at its centre.
#   - A Core with it (default: HEAD): the `//@mew` rules apply on their page only, every other key keeps the host's
#     frame, and each key is hit at its centre.
# Usage: scripts/compat-old-core.sh [rev ...]          (default: b45c95b 3293f33 HEAD)
# Env:   COMPAT_SCRATCH  where the worktrees and their shared cargo target go (default: $TMPDIR/meowpuut-compat)
set -euo pipefail

repo=$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)
fixture="$repo/crates/meowpuut-kdl/tests/fixtures/compat/new-studio-save.meow"
harness="$repo/scripts/compat-old-core/harness.rs"
scratch=${COMPAT_SCRATCH:-${TMPDIR:-/tmp}/meowpuut-compat}
revs=("$@")
[ ${#revs[@]} -gt 0 ] || revs=(b45c95b 3293f33 HEAD)
mkdir -p "$scratch"

trees=()
cleanup() {
  for t in "${trees[@]}"; do git -C "$repo" worktree remove --force "$t" >/dev/null 2>&1 || true; done
  git -C "$repo" worktree prune
}
trap cleanup EXIT

failed=0
for rev in "${revs[@]}"; do
  sha=$(git -C "$repo" rev-parse --short "$rev^{commit}")
  tree="$scratch/core-$sha"
  [ ! -e "$tree" ] || git -C "$repo" worktree remove --force "$tree" 2>/dev/null || rm -rf "$tree"
  git -C "$repo" worktree add --detach --quiet "$tree" "$sha"
  trees+=("$tree")
  if git -C "$repo" grep -q FLAG_HOST_GRID "$sha" -- crates/meowpuut-kdl/src/layout/mli.rs; then mode=new; else mode=old; fi
  cp "$harness" "$tree/crates/meowpuut-ffi/tests/compat_harness.rs"
  # The page fixtures are read from CARGO_MANIFEST_DIR (tests/common/layout_pages.rs): give the ffi crate the kdl's.
  mkdir -p "$tree/crates/meowpuut-ffi/tests/fixtures"
  ln -sfn "$tree/crates/meowpuut-kdl/tests/fixtures/layout" "$tree/crates/meowpuut-ffi/tests/fixtures/layout"
  echo "== $rev ($sha): $mode Core"
  if (cd "$tree" && MEW_COMPAT_FIXTURE="$fixture" MEW_COMPAT_MODE=$mode CARGO_TARGET_DIR="$scratch/target" \
      cargo test -q -p meowpuut-ffi --features kdl --test compat_harness -- --nocapture 2>&1 \
      | grep -E '^\[(old|new)\]|panicked|assertion|left:|right:|^error|test result'); then
    echo "== $rev ($sha): PASS"
  else
    echo "== $rev ($sha): FAIL"
    failed=1
  fi
done
exit $failed
