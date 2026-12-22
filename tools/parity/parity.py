"""Keyboard parity (plan H0). Run with: python3 -I tools/parity/parity.py <mode> ...

Compares real captures of the keyboard, by pixels (SSIM and CIEDE2000 on the GPU, as the first parity tool did) and by
geometry (drawn key rectangles, corner radii, the reading-screen frames), and judges each state by its WORST frame.

Modes
  platforms <root>                    <root>/ios against <root>/android          (cross-platform, as before)
  pins --base DIR --head DIR          the same platform at two pins              (cross-pin)
  surfaces --keyboard DIR --preview DIR --still DIR
                                      one pin drawn in three places: the real keyboard, the theme workshop's preview and
                                      the wardrobe's still; compared two by two
  selftest                            breaks one op on purpose at a time and requires the report to turn red

A run directory holds manifest.json and the PNGs it names. A capture row has theme, state, appearance, path, widthPx,
heightPx, scale, clockMs, appCommit, keys [{id, rect:[x,y,w,h], radius}] (pixels), and optionally
  device        phone (default) | pad
  frame         the frame's label inside its state (default: clockMs); a state of several frames has one row per frame,
                or one row with "frames": [{frame, path, clockMs, keys, a11y, ...}]
  glyphMask     a same-size PNG of glyph coverage (white = ink), whose 1-px edges are left out
  a11y          [{id, label, rect:[x,y,w,h]}] the frames the reading screen announces, in pixels
  coreCommit    (or at the top of the manifest, with appCommit, dirty, binaries ...) the pin
A theme, state, appearance, device the catalog (scenarios.json) lists and a run lacks is a red line, not a skipped one.
"""
import argparse
import ctypes
import functools
import hashlib
import html
import json
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter

ROOT = Path(__file__).resolve().parent


class ManifestError(ValueError):
    pass


# ---- GPU metrics (the first parity tool's Metal pipeline, unchanged) ------------------------------------------------

@functools.cache
def metal_device():
    source = ROOT / 'Metrics.swift'
    cache = ROOT / '.build' / 'metal'
    cache.mkdir(parents=True, exist_ok=True)
    name = 'metrics-' + hashlib.sha256(source.read_bytes()).hexdigest()[:16] + '.dylib'
    library = cache / name
    if not library.is_file():
        with tempfile.TemporaryDirectory(dir=cache) as scratch:
            build = Path(scratch) / name
            subprocess.run(['xcrun', 'swiftc', '-O', '-module-cache-path', str(cache / 'modules'),
                            '-emit-library', str(source), '-o', str(build)], check=True)
            build.replace(library)
    api = ctypes.CDLL(str(library))
    ptr = ctypes.c_void_p
    number = ctypes.c_uint32
    api.measure_device.argtypes = [ctypes.c_char_p]
    api.measure_device.restype = ptr
    api.measure_pair.argtypes = [ptr, ptr, ptr, ptr, number, number, ctypes.c_bool]
    api.measure_pair.restype = ptr
    api.measure_region.argtypes = [ptr, number, number, number, number]
    api.measure_region.restype = ctypes.POINTER(ctypes.c_float)
    api.measure_finish.argtypes = [ptr]
    api.measure_finish.restype = None
    device = api.measure_device(str(ROOT / 'metrics.metal').encode())
    if not device:
        raise RuntimeError('Metal metric pipeline unavailable')
    return api, device


class PixelMetrics:
    """Upload a pair once. Region results point directly into the shared Metal buffer."""

    def __init__(self, left, right, keep):
        self.api, device = metal_device()
        height, width = keep.shape
        opaque = left[:, :, 3].min() == right[:, :, 3].min() == 255
        self.handle = self.api.measure_pair(device, left.ctypes.data, right.ctypes.data, keep.ctypes.data, width, height, bool(opaque))
        if not self.handle:
            raise MemoryError('Metal could not allocate the capture pair')

    def region(self, left, top, width, height):
        if width <= 0 or height <= 0:
            raise ValueError('empty comparison region')
        buffer = self.api.measure_region(self.handle, int(left), int(top), int(width), int(height))
        if not buffer:
            raise RuntimeError('Metal region measurement failed')
        return np.ctypeslib.as_array(buffer, shape=(height, width, 2))

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.api.measure_finish(self.handle)


# ---- Runs and the catalog ---------------------------------------------------------------------------------------------

def number_label(v):
    v = float(v)
    return str(int(v)) if v == int(v) else str(v)


def theme_of(row):
    return row.get('theme') or row.get('themeId') or row.get('theme_id')


def clock_of(row):
    v = row.get('clockMs', row.get('clock_ms'))
    return None if v is None else float(v)


def frame_label(row):
    if row.get('frame') is not None:
        return str(row['frame'])
    clock = clock_of(row)
    return number_label(clock if clock is not None else 0)


class Run:
    """One manifest. frames[(theme, state, appearance, device)][frame label] = capture row."""

    def __init__(self, root: Path, name: str):
        self.root, self.name = root, name
        path = root / 'manifest.json'
        obj = json.loads(path.read_text()) if path.exists() else {}
        rows = obj if isinstance(obj, list) else obj.get('captures', [])
        self.meta = {} if isinstance(obj, list) else {k: v for k, v in obj.items() if k != 'captures'}
        self.frames = {}
        for row in rows:
            base = {k: v for k, v in row.items() if k != 'frames'}
            for item in (row.get('frames') or [{}]):
                merged = {**base, **item}
                ident = (theme_of(merged), merged.get('state'), merged.get('appearance'), merged.get('device') or 'phone')
                if not all(ident):
                    raise ManifestError(f'Invalid capture {ident} in {path}')
                label = frame_label(merged)
                table = self.frames.setdefault(ident, {})
                if label in table:
                    raise ManifestError(f'Duplicate capture {ident} frame {label} in {path}')
                for key in ('appCommit', 'coreCommit', 'dirty'):
                    if key not in merged and key in self.meta:
                        merged[key] = self.meta[key]
                table[label] = merged

    def pin(self, row=None):
        row = row or {}
        return {k: row.get(k, self.meta.get(k)) for k in ('appCommit', 'coreCommit', 'dirty')}


def load_catalog(path=None):
    catalog = json.loads(Path(path or ROOT / 'scenarios.json').read_text())
    defaults = catalog['defaults']
    states = {}
    for state, spec in catalog['states'].items():
        merged = {**defaults, **spec}
        merged['frames'] = spec['frames']
        states[state] = merged
    catalog['resolved'] = states
    return catalog


def load_thresholds(mode, path=None):
    data = json.loads(Path(path or ROOT / 'thresholds.json').read_text())
    return {**data['default'], **data.get(mode, {})}


# ---- Comparing one frame ----------------------------------------------------------------------------------------------

def path_in(root, name):
    base = root.resolve()
    path = (base / name).resolve()
    if not path.is_relative_to(base):
        raise ValueError('Capture path outside its run')
    return path


def load_rgba(path):
    with Image.open(path) as image:
        return np.ascontiguousarray(image.convert('RGBA'))


def edge_mask(run, row, size):
    if not row.get('glyphMask'):
        return np.zeros(size[::-1], dtype=bool)
    with Image.open(path_in(run.root, row['glyphMask'])) as mask:
        if mask.size != size:
            raise ValueError('Glyph mask size differs')
        binary = mask.convert('L').point(lambda x: 255 if x >= 128 else 0)
        # One inside boundary pixel; mask silhouettes belong to glyphs only.
        return np.asarray(binary) != np.asarray(binary.filter(ImageFilter.MinFilter(3)))


def key_table(row):
    table = {k['id']: k for k in row.get('keys', [])}
    return table, len(table) != len(row.get('keys', []))


def a11y_table(row):
    table = {a['id']: a for a in row.get('a11y') or []}
    return table, len(table) != len(row.get('a11y') or [])


def compare_a11y(sides, rows, spec, limits, issues, required):
    """The announced frames of both sides agree, and each side's announced frame is where its key is drawn."""
    tables = []
    for side, row in zip(sides, rows):
        table, duplicated = a11y_table(row)
        if duplicated:
            issues.append(f'duplicate a11y ID on {side}')
        tables.append(table)
    if required and not all(tables):
        issues.append('missing a11y frames on ' + ' and '.join(s for s, t in zip(sides, tables) if not t))
        return None
    if not any(tables):
        return None
    worst = 0.0
    for ident in sorted(set(tables[0]) | set(tables[1])):
        if not all(ident in t for t in tables):
            issues.append('unmatched a11y frame ' + ident)
            continue
        a, b = (t[ident] for t in tables)
        drift = float(np.max(np.abs(np.array(a['rect'], dtype=float) - np.array(b['rect'], dtype=float))))
        worst = max(worst, drift)
        if drift > limits['a11yPx']:
            issues.append(f'a11y frame {ident} differs by {drift:.2f} px')
        if a.get('label') is not None and b.get('label') is not None and a['label'] != b['label']:
            issues.append(f'a11y label of {ident} differs')
    for side, row, table in zip(sides, rows, tables):
        keys, _ = key_table(row)
        for ident, element in table.items():
            if ident in keys:
                drift = float(np.max(np.abs(np.array(element['rect'], dtype=float) - np.array(keys[ident]['rect'], dtype=float))))
                worst = max(worst, drift)
                if drift > limits['a11yPx']:
                    issues.append(f'{side}: a11y frame {ident} is {drift:.2f} px from the drawn key')
    return {'maxDriftPx': worst, 'elements': len(tables[0])}


def compare_frame(runs, rows, sides, spec, frame_spec, limits, policy, diff_png, keys_required=True):
    """runs, rows, sides: the two parties. Returns a frame result; never raises for a data problem."""
    result = dict(status='fail', issues=[], images={})
    issues = result['issues']
    paths = []
    for run, row, side in zip(runs, rows, sides):
        path = path_in(run.root, row.get('path') or f"{row['theme']}/{row['state']}-{row['appearance']}.png")
        result['images'][side] = path.as_uri()
        if not path.is_file():
            issues.append(f'missing {side} PNG')
        paths.append(path)
    if issues:
        result['status'] = 'missing'
        return result
    left_image, right_image = map(load_rgba, paths)
    sizes = [(img.shape[1], img.shape[0]) for img in (left_image, right_image)]
    same_canvas = sizes[0] == sizes[1]
    if not same_canvas:
        issues.append(f'canvas size {sizes[0]} vs {sizes[1]}')
    w, h = map(min, zip(*sizes))
    for row, size, side in zip(rows, sizes, sides):
        width = row.get('widthPx', row.get('width'))
        height = row.get('heightPx', row.get('height'))
        if not row.get('appCommit'):
            issues.append(f'missing app commit on {side}')
        if (width, height) != size:
            issues.append(f'manifest size disagrees with PNG on {side}')
        if spec.get('canvasWidthPx') and size[0] != spec['canvasWidthPx']:
            issues.append(f'noncanonical canvas on {side}')
        if spec.get('scale') and row.get('scale') != spec['scale']:
            issues.append(f'noncanonical scale on {side}')
    pins = [(r.get('appCommit'), r.get('coreCommit')) for r in rows]
    if policy == 'same-core' and any(p[1] for p in pins) and pins[0][1] != pins[1][1]:
        issues.append(f'different Core revisions: {pins[0][1]} / {pins[1][1]}')
    if policy == 'same-pin' and pins[0] != pins[1]:
        issues.append(f'different pins: {pins[0]} / {pins[1]}')
    times = [clock_of(r) for r in rows]
    expected = None if frame_spec is None else float(frame_spec['clockMs'])
    if expected is None:
        if times[0] != times[1]:
            issues.append('unmatched clock metadata')
    elif times != [expected, expected]:
        issues.append('unmatched clock metadata')
    left_mask, right_mask = (edge_mask(run, row, size)[:h, :w] for run, row, size in zip(runs, rows, sizes))
    keep = ~(left_mask | right_mask)
    # Same coordinates in both original images, with no stretching or alignment correction.
    if not same_canvas:
        left_image = np.ascontiguousarray(left_image[:h, :w])
        right_image = np.ascontiguousarray(right_image[:h, :w])
    result['excludedGlyphEdgePixels'] = int(np.count_nonzero(~keep))
    result['glyphMasksAvailable'] = sum(bool(r.get('glyphMask')) for r in rows)

    def scores(k, s, d):
        if not k.any():
            raise ValueError('empty comparison region')
        score, over = float(s[k].mean()), float((d[k] > 3).mean())
        return dict(ssim=score, shareOver3=over, pixels=int(k.sum()),
                    passed=score >= limits['ssim'] and over <= limits['shareOver3'])

    with PixelMetrics(left_image, right_image, keep) as metrics:
        everything = metrics.region(0, 0, w, h)
        result['whole' if same_canvas else 'overlap'] = scores(keep, everything[:, :, 0], everything[:, :, 1])
        max_w, max_h = map(max, zip(*sizes))
        heat = np.empty((max_h, max_w, 3), dtype=np.uint8)
        heat[:] = (255, 195, 0)
        heat[:h, :w, 1:] = 0
        heat[:h, :w, 0] = np.where(keep, np.minimum(everything[:, :, 1] * 16, 255), 0).astype(np.uint8)
        result['keys'] = {}
        tables, duplicated = zip(*(key_table(r) for r in rows))
        if any(duplicated):
            issues.append('duplicate key ID')
        if keys_required and not all(tables):
            issues.append('missing key geometry')
        if all(tables):
            for key in sorted(set(tables[0]) | set(tables[1])):
                if not all(key in t for t in tables):
                    issues.append('unmatched key ' + key)
                    continue
                k1, k2 = (t[key] for t in tables)

                def bounds(k):
                    x, y, width, height = k['rect']
                    return np.array([x, y, x + width, y + height, k['radius']], dtype=float)

                ref, other = bounds(k1), bounds(k2)
                if not np.isfinite([ref, other]).all() or any(k['radius'] < 0 or min(k['rect'][2:]) <= 0 for k in (k1, k2)):
                    raise ValueError('invalid geometry for ' + key)
                drift = float(max(np.max(abs(ref - other)), np.max(abs(np.array(k1['rect']) - k2['rect']))))
                left, top = np.maximum(0, np.floor(ref[:2])).astype(int)
                right, bottom = np.minimum([w, h], np.ceil(ref[2:4])).astype(int)
                if right <= left or bottom <= top:
                    result['keys'][key] = dict(pixels=0, geometryErrorPx=drift, passed=False)
                    continue
                entire_key = right >= ref[2] and bottom >= ref[3] and ref[0] >= 0 and ref[1] >= 0
                crop = np.s_[top:bottom, left:right]
                pixels = metrics.region(left, top, right - left, bottom - top)
                key_score = scores(keep[crop], pixels[:, :, 0], pixels[:, :, 1])
                key_score.update(geometryErrorPx=drift,
                                 passed=bool(entire_key and key_score['passed'] and drift <= limits['geometryPx']))
                result['keys'][key] = key_score
    diff_png.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(heat).save(diff_png)
    result['images']['diff'] = diff_png.as_uri()
    a11y_required = bool(spec.get('a11y'))
    result['a11y'] = compare_a11y(sides, rows, spec, limits, issues, a11y_required)
    score = result.get('whole') or result['overlap']
    if not issues and score['passed'] and all(s['passed'] for s in result['keys'].values()):
        result['status'] = 'pass'
    return result


def severity(frame):
    """Sort key: the worst frame is the smallest."""
    order = {'error': 0, 'missing': 1, 'fail': 2, 'pass': 3}
    keys = frame.get('keys', {}).values()
    ssim = min([s['ssim'] for s in keys if 'ssim' in s] + [(frame.get('whole') or frame.get('overlap') or {}).get('ssim', 2)])
    over = max([s['shareOver3'] for s in keys if 'shareOver3' in s] + [(frame.get('whole') or frame.get('overlap') or {}).get('shareOver3', 0)])
    return order[frame['status']], ssim, -over


# ---- Comparing a state: every frame, the worst decides -------------------------------------------------------------

def slug(text):
    return ''.join(c if c.isalnum() or c in '-_.@' else '_' for c in str(text))


def compare_state(pair, ident, spec, limits, out):
    """pair = (name, left Run, right Run, policy). ident = (theme, state, appearance, device)."""
    name, left, right, policy = pair
    theme, state, appearance, device = ident
    result = dict(pair=name, theme=theme, state=state, appearance=appearance, device=device, status='fail',
                  issues=[], frames={})
    tables = [run.frames.get(ident, {}) for run in (left, right)]
    wanted = [f['label'] for f in spec['frames']] if spec else []
    labels = wanted + sorted({l for t in tables for l in t} - set(wanted), key=lambda s: (len(s), s))
    by_label = {f['label']: f for f in spec['frames']} if spec else {}
    spec = spec or {}
    sides = (left.name, right.name)
    for label in labels:
        rows = [t.get(label) for t in tables]
        if not all(rows):
            absent = ' and '.join(s for s, r in zip(sides, rows) if r is None)
            result['frames'][label] = dict(status='missing', issues=[f'missing {absent} capture'], images={})
            continue
        diff_png = out / 'diff' / slug(name) / slug(theme) / slug(device) / f'{slug(state)}@{slug(label)}-{appearance}.png'
        try:
            result['frames'][label] = compare_frame((left, right), rows, sides, spec, by_label.get(label), limits, policy, diff_png)
        except (ValueError, KeyError, OSError, TypeError) as exc:
            result['frames'][label] = dict(status='error', issues=[str(exc)], images={})
    # A frame of a state is its own check: a state with no capture at all is one red line.
    if not result['frames']:
        result['status'] = 'missing'
        result['issues'].append('no capture of this state on ' + ' or '.join(sides))
        return result
    # What must hold inside one run, whatever the other run does (e.g. after a memory warning the keyboard looks as before).
    for invariant in spec.get('invariants', []):
        if invariant['kind'] != 'same-run-equal':
            continue
        first, second = invariant['frames']
        for run in (left, right):
            table = run.frames.get(ident, {})
            if first not in table or second not in table:
                result['issues'].append(f'{run.name}: invariant needs frames {first} and {second}')
                continue
            diff_png = out / 'diff' / slug(name) / slug(theme) / slug(device) / f'{slug(state)}@{first}-vs-{second}-{run.name}-{appearance}.png'
            try:
                check = compare_frame((run, run), (table[first], table[second]), (f'{run.name}:{first}', f'{run.name}:{second}'),
                                      {**spec, 'a11y': False}, None, limits, 'any', diff_png, keys_required=False)
                check['issues'] = [i for i in check['issues'] if not i.startswith('unmatched clock')]
            except (ValueError, KeyError, OSError, TypeError) as exc:
                check = dict(status='error', issues=[str(exc)], images={})
            result.setdefault('invariants', {})[f'{run.name}:{first}=={second}'] = check
            score = check.get('whole') or check.get('overlap')
            # A key that differs is a difference even where the whole canvas still passes (a lost legend is 0.04 % of it).
            lost = sorted(k for k, v in check.get('keys', {}).items() if not v.get('passed', True))
            if check['status'] in ('error', 'missing') or check['issues'] or lost or (score and not score['passed']):
                what = '; '.join(check['issues']) or (f'keys {", ".join(lost[:5])}' if lost else 'pixels')
                result['issues'].append(f'{run.name}: {first} and {second} differ ({what})')
    frames = sorted(result['frames'].items(), key=lambda kv: severity(kv[1]))
    worst_label, worst = frames[0]
    score = worst.get('whole') or worst.get('overlap') or {}
    result['worst'] = dict(frame=worst_label, status=worst['status'], ssim=score.get('ssim'), shareOver3=score.get('shareOver3'))
    statuses = {f['status'] for f in result['frames'].values()}
    for status in ('error', 'missing', 'fail'):
        if status in statuses:
            result['status'] = status
            break
    else:
        result['status'] = 'pass'
    if result['status'] == 'pass' and result['issues']:
        result['status'] = 'fail'
    return result


# ---- Coverage, running, reporting -------------------------------------------------------------------------------------

def expected_idents(catalog, themes, states, appearances, tier):
    idents = []
    for state, spec in catalog['resolved'].items():
        if states and state not in states:
            continue
        if tier == 'smoke' and spec.get('tier') != 'smoke':
            continue
        for theme in themes:
            for appearance in (appearances or spec['appearances']):
                idents.append((theme, state, appearance, spec['device']))
    return idents


def run_pairs(mode, pairs, catalog, themes, args, limits, out):
    states = set(args.states.split(',')) if args.states else None
    appearances = args.appearances.split(',') if args.appearances else None
    wanted = set()
    if mode == 'surfaces':
        surf = set(catalog['surfaces']['states'])
        states = surf if states is None else states & surf
    for ident in expected_idents(catalog, themes, states, appearances, args.tier):
        wanted.add(ident)
    present = set()
    for _, left, right, _ in pairs:
        present |= left.frames.keys() | right.frames.keys()
    present = {i for i in present if (not states or i[1] in states) and (not appearances or i[2] in appearances)
               and (not args.themes or i[0] in themes)}
    results = []
    for pair in pairs:
        for ident in sorted(wanted | present):
            spec = catalog['resolved'].get(ident[1])
            try:
                results.append(compare_state(pair, ident, spec, limits, out))
            except (ValueError, KeyError, OSError, TypeError) as exc:
                results.append(dict(pair=pair[0], theme=ident[0], state=ident[1], appearance=ident[2], device=ident[3],
                                    status='error', issues=[str(exc)], frames={}))
    results.sort(key=lambda r: (r['status'] == 'pass',) + (severity_of_state(r)))
    return results


def severity_of_state(result):
    worst = result.get('worst') or {}
    return ({'error': 0, 'missing': 1, 'fail': 2, 'pass': 3}[result['status']], worst.get('ssim') if worst.get('ssim') is not None else 2)


def counts_of(results):
    return {s: sum(r['status'] == s for r in results) for s in ('pass', 'fail', 'missing', 'error')}


def write_report(out, mode, results, meta):
    counts = counts_of(results)
    red = counts['fail'] + counts['missing'] + counts['error']
    (out / 'summary.json').write_text(json.dumps(dict(mode=mode, counts=counts, red=bool(red) or not results, **meta, captures=results),
                                                 ensure_ascii=False, indent=2, allow_nan=False))
    esc = html.escape
    banner = ('<div class=banner style="background:#2e7d32">全部通過 · ' + esc(str(counts)) + '</div>' if not red and results else
              '<div class=banner style="background:#c62828">未通過 ' + str(red) + ' / ' + str(len(results)) + ' · ' + esc(str(counts)) + '</div>')
    body = ['<!doctype html><meta charset=utf-8><title>鍵盤對等報告</title><style>body{font:16px system-ui;margin:2em;background:#fafafa}'
            '.banner{color:#fff;padding:.8em 1em;font-weight:700;font-size:1.2em;border-radius:6px}'
            '.pass{color:#2e7d32}.fail,.missing,.error{color:#c62828;font-weight:700}'
            'figure{display:inline-block;width:31%;margin:0 1% 0 0}img{width:100%}pre{overflow:auto}</style>',
            f'<h1>鍵盤對等報告 · {esc(mode)}</h1>', banner, '<pre>' + esc(json.dumps(meta, ensure_ascii=False, indent=1)) + '</pre>']
    if not results:
        body.append('<p class=fail>沒有任何比對結果：沒有清單或沒有擷取，不能算通過。</p>')
    for r in results:
        title = ' / '.join(str(r[k]) for k in ('pair', 'theme', 'device', 'state', 'appearance'))
        body.append(f'<h2 class={r["status"]}>{esc(title)} · {r["status"]}</h2>')
        if r.get('worst'):
            w = r['worst']
            body.append('<p>最差幀 <b>%s</b>（%s）%s</p>' % (esc(str(w['frame'])), esc(w['status']),
                        '' if w['ssim'] is None else ' · SSIM %.5f · ΔE₀₀ 大於 3 占 %.3f%%' % (w['ssim'], 100 * w['shareOver3'])))
        if r['issues']:
            body.append('<p class=fail>' + esc('; '.join(r['issues'])) + '</p>')
        for label, f in r['frames'].items():
            if f['status'] == 'pass':
                continue
            body.append(f'<h3 class={f["status"]}>幀 {esc(label)} · {f["status"]}</h3><p>{esc(", ".join(f["issues"]))}</p>')
            for side, url in f.get('images', {}).items():
                body.append(f'<figure><figcaption>{esc(side)}</figcaption><a href="{html.escape(url)}"><img loading=lazy src="{html.escape(url)}"></a></figure>')
            if 'whole' in f or 'overlap' in f:
                body.append('<details><summary>按鍵區域</summary><pre>' + esc(json.dumps(f['keys'], indent=2, ensure_ascii=False)) + '</pre></details>')
    (out / 'report.html').write_text('\n'.join(body))
    print(json.dumps(counts))
    return 0 if results and not red else 1


def themes_of(args, runs):
    if args.themes:
        return args.themes.split(',')
    themes = set()
    if args.theme_list:
        # A list that was asked for and is not there is not "no required themes": the coverage would shrink unseen.
        catalog = Path(args.theme_list)
        if not catalog.is_file():
            raise ManifestError(f'--theme-list {catalog} is not a file')
        try:
            themes |= set(json.loads(catalog.read_text()))
        except (ValueError, OSError) as exc:
            raise ManifestError(f'--theme-list {catalog}: {exc}') from exc
    for run in runs:
        themes |= {i[0] for i in run.frames}
    return sorted(themes)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest='mode', required=True)
    common = argparse.ArgumentParser(add_help=False)
    common.add_argument('--out', type=Path, default=Path('parity-out'), help='where report.html, summary.json and the diff PNGs go')
    common.add_argument('--catalog', type=Path)
    common.add_argument('--thresholds', type=Path)
    common.add_argument('--themes', help='comma list; default: every theme a run has, and --theme-list')
    common.add_argument('--theme-list', help='a themes.json whose keys are theme ids that must all be present')
    common.add_argument('--states')
    common.add_argument('--appearances')
    common.add_argument('--tier', choices=('smoke', 'full'), default='full')
    common.add_argument('--skip-a11y', action='store_true', help='do not require the reading-screen frames (captures made before H0 have none)')
    p = sub.add_parser('platforms', parents=[common])
    p.add_argument('root', type=Path)
    p = sub.add_parser('pins', parents=[common])
    p.add_argument('--base', type=Path, required=True)
    p.add_argument('--head', type=Path, required=True)
    p.add_argument('--labels', default='base,head')
    p = sub.add_parser('surfaces', parents=[common])
    for name in ('keyboard', 'preview', 'still'):
        p.add_argument('--' + name, type=Path, required=True)
    sub.add_parser('selftest')
    args = parser.parse_args(argv)
    if args.mode == 'selftest':
        # -I leaves the script's folder off sys.path: say where selftest.py is.
        sys.path.insert(0, str(ROOT))
        import selftest
        return selftest.main()
    catalog = load_catalog(args.catalog)
    if args.skip_a11y:
        for spec in catalog['resolved'].values():
            spec['a11y'] = False
    limits = load_thresholds(args.mode, args.thresholds)
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    try:
        if args.mode == 'platforms':
            ios, android = Run(args.root / 'ios', 'ios'), Run(args.root / 'android', 'android')
            pairs, runs = [('ios|android', ios, android, 'same-core')], [ios, android]
        elif args.mode == 'pins':
            a, b = args.labels.split(',')
            base, head = Run(args.base, a), Run(args.head, b)
            pairs, runs = [(f'{a}|{b}', base, head, 'any')], [base, head]
        else:
            runs = [Run(getattr(args, n), n) for n in ('keyboard', 'preview', 'still')]
            kb, pv, st = runs
            pairs = [('keyboard|preview', kb, pv, 'same-pin'), ('keyboard|still', kb, st, 'same-pin'), ('preview|still', pv, st, 'same-pin')]
    except ManifestError as exc:
        print('FAIL:', exc, file=sys.stderr)
        return 2
    meta = dict(runs={r.name: dict(root=str(r.root), pin=r.pin(), meta={k: v for k, v in r.meta.items() if k in ('platform', 'renderer', 'avd', 'udid', 'gpu', 'binaries', 'apkSha256')}) for r in runs},
                thresholds=limits)
    try:
        themes = themes_of(args, runs)
    except ManifestError as exc:
        print('FAIL:', exc, file=sys.stderr)
        return 2
    results = run_pairs(args.mode, pairs, catalog, themes, args, limits, out)
    return write_report(out, args.mode, results, meta)


if __name__ == '__main__':
    sys.exit(main())
