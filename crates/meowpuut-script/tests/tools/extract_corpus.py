#!/usr/bin/env python3
"""Rebuild the conformance corpus under tests/corpus/ (LANGUAGE.md §18).

    python3 -I crates/meowpuut-script/tests/tools/extract_corpus.py [--repos DIR] [--groups G,...] [--list]

Groups:
  docs/    every ```meow fence of the spec in this repository,
           docs/mew/{LANGUAGE,HOSTS,CANVAS,AI_PROMPTS}.md. Whether a block is
           valid, a deliberate error or a fragment is a human judgement of the
           surrounding prose; it lives in docs_classes.txt next to this script,
           keyed by id and a content hash, so a changed block is reported
           instead of silently keeping a stale judgement. Cases in docs/ whose
           id does not start with one of these file names are kept by hand and
           left alone.
  site/    every ```meow fence of Meowpuut-Universe/content/docs/mew/*.md. The
           fence's info string is the expectation: ```meow (must check clean),
           ```meow fail=E-XXX-nnn (must fail with exactly that code),
           ```meow unchecked reason="..." (not run).
  legacy/  shipped `@meow` samples of the skin crate: raw string literals in
           crates/meowpuut-skin/{src,tests}/**/*.rs whose text is, or holds a
           ```meow fence with, a script starting with an `@meow` line. Each
           one with a 5.x/6.x header is also written with only its header
           changed to `@meow 8.0` (`<id>-as8`), the header swap of §2.3 C2
           and §18 test 2; its expectation is the human judgement in
           SWAP_EXPECT below (the JSON comparison is tests/s4_legacy.rs).

Each case is <id>.meow plus <id>.expect (`key: value` lines read by
tests/corpus.rs). --list prints every docs/ block with the prose before it,
for classifying. Stale .meow/.expect files of the groups that run are
removed; nothing else is touched. The source files' SHA-256 go to
corpus/SOURCES so a rerun on changed sources is visible in the diff. The site
group needs the website's content under --repos; `--groups docs,legacy` runs
from this repository alone.
"""
import argparse
import hashlib
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).resolve().parent
CRATE = HERE.parent.parent
ROOT = CRATE.parent.parent
CORPUS = CRATE / 'tests' / 'corpus'
FENCE = re.compile(r'^(\s*)(`{3,})(.*)$')
DOC_FILES = ['docs/mew/LANGUAGE.md', 'docs/mew/HOSTS.md', 'docs/mew/CANVAS.md',
             'docs/mew/AI_PROMPTS.md']
DOC_STEMS = tuple(pathlib.Path(r).stem + '-' for r in DOC_FILES)
GROUPS = ('docs', 'site', 'legacy')


def fences(text):
    """Yield (line_no, info, body, nested_in) for every ```meow block,
    including those quoted inside a longer non-meow fence (AI_PROMPTS keeps
    model replies inside ````text blocks)."""
    lines = text.split('\n')
    outer = None  # (ticks, info) of an open non-meow fence
    i = 0
    while i < len(lines):
        m = FENCE.match(lines[i])
        if not m:
            i += 1
            continue
        ticks, info = len(m.group(2)), m.group(3).strip()
        if outer and ticks >= outer[0] and not info:
            outer = None
            i += 1
            continue
        if info.split(' ')[0] == 'meow' and (outer is None or ticks < outer[0]):
            start, body = i + 1, []
            i += 1
            while i < len(lines):
                c = FENCE.match(lines[i])
                if c and len(c.group(2)) >= ticks and not c.group(3).strip():
                    break
                body.append(lines[i])
                i += 1
            yield start, info, '\n'.join(body) + '\n', (outer[1] if outer else None)
            i += 1
            continue
        if outer is None:
            outer = (ticks, info or 'plain')
        i += 1


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def write_case(dirname, case_id, body, fields):
    d = CORPUS / dirname
    (d / f'{case_id}.meow').write_text(body)
    lines = [f'{k}: {v}' for k, v in fields if v is not None]
    (d / f'{case_id}.expect').write_text('\n'.join(lines) + '\n')


def load_classes():
    classes = {}
    for raw in (HERE / 'docs_classes.txt').read_text().split('\n'):
        line = raw.strip()
        if not line or line.startswith('#'):
            continue
        head, _, note = line.partition('--')
        parts = head.split()
        if len(parts) < 3:
            sys.exit(f'docs_classes.txt: malformed line: {raw}')
        case_id, sha, kind = parts[:3]
        code = next((p for p in parts[3:] if not p.startswith('warn=')), None)
        warn = next((p[5:] for p in parts[3:] if p.startswith('warn=')), None)
        classes[case_id] = (sha, kind, code, warn, note.strip() or None)
    return classes


def docs_group(listing):
    classes = {} if listing else load_classes()
    seen, problems = set(), []
    for rel in DOC_FILES:
        path = ROOT / rel
        text = path.read_text()
        stem = path.stem
        prose = text.split('\n')
        for n, (line, info, body, nested) in enumerate(fences(text), 1):
            case_id = f'{stem}-{n:02}'
            sha = digest(body)[:12]
            if listing:
                ctx = '\n    '.join(prose[max(0, line - 8):line - 1])
                print(f'== {case_id} {sha} {rel}:{line} nested={nested}\n    {ctx}\n  >>> '
                      + '\n  >>> '.join(body.split('\n')[:4]))
                continue
            seen.add(case_id)
            if case_id not in classes:
                problems.append(f'{case_id} ({rel}:{line}, {sha}) is not classified')
                continue
            want_sha, kind, code, warn, note = classes[case_id]
            if want_sha != sha:
                problems.append(f'{case_id} ({rel}:{line}) changed: {want_sha} -> {sha}; reclassify')
                continue
            write_case('docs', case_id, body, [
                ('source', f'{rel}:{line}'), ('kind', kind), ('code', code), ('warn', warn),
                ('nested', f'inside a ```{nested} block' if nested else None), ('note', note)])
    for stale in sorted(set(classes) - seen):
        problems.append(f'{stale} is classified but no longer exists')
    return problems


INFO = re.compile(r'^meow(?:\s+fail=(?P<code>[EWN]-[A-Z]{3}-\d{3}))?(?:\s+unchecked\s+reason="(?P<reason>[^"]*)")?\s*$')


def site_group(repos):
    problems = []
    for path in sorted((repos / 'Meowpuut-Universe/content/docs/mew').glob('*.md')):
        for n, (line, info, body, nested) in enumerate(fences(path.read_text()), 1):
            m = INFO.match(info)
            if not m:
                problems.append(f'{path.name}:{line}: unknown fence info {info!r}')
                continue
            kind = 'unchecked' if m.group('reason') is not None else 'error' if m.group('code') else 'valid'
            write_case('site', f'{path.stem}-{n:02}', body, [
                ('source', f'Meowpuut-Universe/content/docs/mew/{path.name}:{line}'),
                ('kind', kind), ('code', m.group('code')), ('note', m.group('reason'))])
    return problems


RAW = re.compile(r'r(#+)"(.*?)"\1', re.S)

# Header-swapped legacy samples: (kind, code, why). A sample missing here is
# a problem, so a new shipped sample gets a judgement before it counts.
SWAP_EXPECT = {
    'ugc_safety-01': ('error', 'E-SHD-008', 'C-style shader body: the C front end is L2 (L§10.6)'),
    'ugc_theme-01': ('valid', None, 'C2 holds'),
    'ugc_theme-02': ('error', 'E-SYN-004', '`stage` is the withdrawn 7.0 draft block (L2.4), not 6.0 grammar'),
}


def legacy_group():
    problems = []
    skin = ROOT / 'crates' / 'meowpuut-skin'
    files = sorted(list((skin / 'src').rglob('*.rs')) + list((skin / 'tests').rglob('*.rs')))
    for path in files:
        text = path.read_text()
        n = 0
        for m in RAW.finditer(text):
            raw = m.group(2)
            line = text.count('\n', 0, m.start(2)) + 1
            inner = list(fences(raw))
            if inner:
                pieces = [(line + l - 1, body) for l, _, body, _ in inner]
            elif re.match(r'\s*@meow\b', raw):
                pieces = [(line, raw.lstrip('\n'))]
            else:
                continue
            for at, body in pieces:
                if not re.match(r'\s*@meow\b', body):
                    continue
                n += 1
                rel = path.relative_to(ROOT)
                case_id = f'{path.stem}-{n:02}'
                write_case('legacy', case_id, body, [
                    ('source', f'{rel}:{at}'), ('kind', 'legacy')])
                if re.match(r'\s*@meow [56]\.', body):
                    if case_id not in SWAP_EXPECT:
                        problems.append(f'legacy/{case_id}: no SWAP_EXPECT judgement for its header swap')
                        continue
                    kind, code, why = SWAP_EXPECT[case_id]
                    swapped = re.sub(r'@meow [56]\.\d+', '@meow 8.0', body, count=1)
                    write_case('legacy', f'{case_id}-as8', swapped, [
                        ('source', f'{rel}:{at} with the header changed to @meow 8.0'),
                        ('kind', kind), ('code', code), ('why', why)])
    return problems


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--repos', type=pathlib.Path, default=ROOT.parent.parent,
                    help='the directory that holds the website checkout (Meowpuut-Universe/); only the site group reads it')
    ap.add_argument('--groups', default=','.join(GROUPS),
                    help='comma-separated groups to rebuild (default: all three)')
    ap.add_argument('--list', action='store_true', help='print docs/ blocks with context and exit')
    args = ap.parse_args()
    if args.list:
        docs_group(True)
        return
    groups = args.groups.split(',')
    if not set(groups) <= set(GROUPS):
        sys.exit(f'--groups: unknown group in {args.groups!r}; known: {", ".join(GROUPS)}')
    for group in groups:
        d = CORPUS / group
        d.mkdir(parents=True, exist_ok=True)
        for old in list(d.glob('*.meow')) + list(d.glob('*.expect')):
            if group != 'docs' or old.name.startswith(DOC_STEMS):
                old.unlink()
    run = {'docs': lambda: docs_group(False), 'site': lambda: site_group(args.repos), 'legacy': legacy_group}
    problems = [p for g in groups for p in run[g]()]
    sources = {}
    if 'docs' in groups:
        sources.update((r, ROOT / r) for r in DOC_FILES)
    if 'site' in groups:
        site = args.repos / 'Meowpuut-Universe/content/docs/mew'
        sources.update((f'Meowpuut-Universe/content/docs/mew/{s.name}', s) for s in sorted(site.glob('*.md')))
    # A partial run keeps the hashes of the groups it did not read.
    kept = {}
    for line in (CORPUS / 'SOURCES').read_text().splitlines()[1:]:
        sha, _, rel = line.partition('  ')
        kept[rel] = sha
    owned = tuple(prefix for g, prefix in (('docs', 'docs/mew/'), ('site', 'Meowpuut-Universe/')) if g in groups)
    lines = {rel: sha for rel, sha in kept.items() if not rel.startswith(owned)}
    lines.update((rel, digest(path.read_text())) for rel, path in sources.items())
    with open(CORPUS / 'SOURCES', 'w') as out:
        out.write('# sha256 of the extracted sources (written by tests/tools/extract_corpus.py)\n')
        for rel in sorted(lines, key=lambda r: (not r.startswith('docs/'), r)):
            out.write(f'{lines[rel]}  {rel}\n')
    for p in problems:
        print('problem:', p, file=sys.stderr)
    counts = {g: len(list((CORPUS / g).glob('*.meow'))) for g in groups}
    print('extracted', counts)
    sys.exit(1 if problems else 0)


if __name__ == '__main__':
    main()
