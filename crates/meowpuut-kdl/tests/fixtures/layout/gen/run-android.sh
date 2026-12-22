#!/bin/bash
# Regenerates fixtures/layout/android/*.json from the Android app's own Geometry.kt and Keys.kt.
#   bash gen/run-android.sh <path to the Meowpuut-Android checkout> [ref, default release/next-android-2]
# The host sources are read with `git show <ref>:…` into a temporary folder: the host checkout is not touched.
# Needs the Kotlin 2.2.10 compiler jars in ~/.gradle/caches (any Gradle build of the app leaves them) and a JDK.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
host="${1:?usage: run-android.sh <Meowpuut-Android checkout> [ref]}"
ref="${2:-release/next-android-2}"
commit="$(git -C "$host" rev-parse "$ref^{commit}")"
java="${JAVA:-/Applications/Android Studio.app/Contents/jbr/Contents/Home/bin/java}"
[ -x "$java" ] || java="$(command -v java)"
cache="$HOME/.gradle/caches/modules-2/files-2.1"
jar() { find "$cache/$1" -name "*.jar" ! -name "*-sources.jar" | head -1; }
stdlib="$(jar org.jetbrains.kotlin/kotlin-stdlib/2.2.10)"
compiler="$(jar org.jetbrains.kotlin/kotlin-compiler-embeddable/2.2.10):$stdlib:$(jar org.jetbrains.kotlin/kotlin-script-runtime/2.2.10)"
compiler+=":$(jar org.jetbrains.kotlin/kotlin-reflect/2.2.10):$(jar org.jetbrains.kotlin/kotlin-daemon-embeddable/2.2.10)"
compiler+=":$(jar org.jetbrains.intellij.deps/trove4j/1.0.20200330):$(jar org.jetbrains.kotlinx/kotlinx-coroutines-core-jvm/1.8.0)"
compiler+=":$(jar org.jetbrains/annotations/13.0)"

work="$(mktemp -d "${TMPDIR:-/tmp}/layout-fixtures-android.XXXXXX")"
# The temporary folder is left to the system's temp cleanup.
ime=Android/app/src/main/java/com/krysta1ll/meowpuut/android/ime
for f in Geometry.kt Keys.kt; do git -C "$host" show "$commit:$ime/$f" > "$work/$f"; done
"$java" -cp "$compiler" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib -no-reflect -cp "$stdlib" -d "$work/out" \
  "$work/Geometry.kt" "$work/Keys.kt" "$here/android/Stubs.kt" "$here/android/InputMode.kt" "$here/android/Dump.kt" 2>&1 \
  | grep -v -e '^warning:' -e '^WARNING' -e '^$' || true
[ -f "$work/out/com/krysta1ll/meowpuut/android/ime/DumpKt.class" ] || { echo "FAIL: the generator does not compile" >&2; exit 1; }
out="$here/../android"
mkdir -p "$out"
touch "$work/stamp"
"$java" -XX:+IgnoreUnrecognizedVMOptions -cp "$work/out:$stdlib" com.krysta1ll.meowpuut.android.ime.DumpKt "$out" "$commit"
# A case this run no longer writes is stale: say so, so it is removed by hand with the change that dropped it.
stale="$(find "$out" -name '*.json' ! -newer "$work/stamp")"
[ -z "$stale" ] || { echo "stale fixtures (not written by this run):" >&2; echo "$stale" >&2; exit 1; }
