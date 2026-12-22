#!/usr/bin/env python3
"""Whether a lexicon folder was built from this checkout, and whether an app carries that lexicon.

    packed_lexicon.py stamp DIR               written by build-lexicon.sh when DIR is complete
    packed_lexicon.py current DIR             fails unless DIR was built from this checkout's sources
    packed_lexicon.py packed DIR ARTIFACT...  that, and every mimo_*.bin in each app (folder, .app, .apk, .aab, .ipa,
                                              .zip; .zst inside is unpacked) is DIR's; an app without mimo_base.bin fails

The engine and its lexicon change together, and a lexicon of another version can be read wrongly without an error, so
neither a file's presence nor its date says it is the right one.
"""
import hashlib
import subprocess
import sys
import zipfile
from pathlib import Path, PurePosixPath

CORE = Path(__file__).resolve().parents[1]
SOURCES = ["DataSources", "Resources/Lexicon", "scripts"]
STAMP = "lexicon-source.txt"


def source_id() -> str:
    listed = subprocess.run(["git", "-C", str(CORE), "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *SOURCES],
                            check=True, capture_output=True).stdout
    digest = hashlib.sha256()
    for name in sorted({n for n in listed.decode().split("\0") if n}):
        path = CORE / name
        if path.is_file():
            digest.update(f"{name}\0{hashlib.sha256(path.read_bytes()).hexdigest()}\n".encode())
    return digest.hexdigest()


def require_current(folder: Path) -> None:
    stamp = folder / STAMP
    if not stamp.is_file():
        sys.exit(f"error: {folder} does not say which sources it was built from ({STAMP}); build it with {CORE}/scripts/build-lexicon.sh")
    if stamp.read_text().strip() != source_id():
        sys.exit(f"error: the lexicon in {folder} was built from other sources than {CORE}; build it again with its scripts/build-lexicon.sh")


def tables(artifact: Path):
    """(place, table name, bytes) of every mimo table in the app."""
    if artifact.is_dir():
        files = [(str(p), p.read_bytes) for p in sorted(artifact.rglob("mimo_*")) if p.is_file()]
    elif zipfile.is_zipfile(artifact):
        archive = zipfile.ZipFile(artifact)
        files = [(n, lambda n=n: archive.read(n)) for n in archive.namelist() if PurePosixPath(n).name.startswith("mimo_")]
    else:
        sys.exit(f"error: {artifact} is neither a folder nor a zip archive")
    for place, read in files:
        name = PurePosixPath(place).name
        if name.endswith(".bin.zst"):
            yield place, name.removesuffix(".zst"), subprocess.run(["zstd", "-dcq"], input=read(), check=True, capture_output=True).stdout
        elif name.endswith(".bin"):
            yield place, name, read()


def check_packed(folder: Path, artifact: Path) -> None:
    base = None
    for place, name, data in tables(artifact):
        want, digest = folder / name, hashlib.sha256(data).hexdigest()
        if not want.is_file() or hashlib.sha256(want.read_bytes()).hexdigest() != digest:
            sys.exit(f"error: {place} in {artifact} is not the {name} of {folder}")
        if name == "mimo_base.bin":
            base = digest
    if base is None:
        sys.exit(f"error: {artifact} has no mimo_base.bin")
    print(f"lexicon {base} in {artifact}")


def main() -> None:
    # No `match`: Xcode runs this in a build phase with its own Python 3.9.
    command, args = (sys.argv[1], sys.argv[2:]) if len(sys.argv) > 1 else ("", [])
    if command == "stamp" and len(args) == 1:
        (Path(args[0]) / STAMP).write_text(source_id() + "\n")
    elif command == "current" and len(args) == 1:
        require_current(Path(args[0]))
    elif command == "packed" and len(args) > 1:
        require_current(Path(args[0]))
        for artifact in args[1:]:
            check_packed(Path(args[0]), Path(artifact))
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
