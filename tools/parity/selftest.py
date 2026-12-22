"""parity.py selftest: the acceptance of plan H0 for the tool itself. A run of synthetic captures is made and ONE thing is
broken at a time, the way a broken op breaks a capture (a fill, a shadow, a key's size or radius, one frame of a burst,
what the reading screen announces, what is drawn after a memory warning, one of the three places a theme is drawn). Each
break must turn the report red, and the untouched run and an anti-aliasing-sized wobble must stay green. Exit 0 only when
every case came out as expected.

These breaks are made on capture data. A break of a real MDL1 op, re-rendered, needs the platforms' renderers (or Core's
reference raster, crates/meowpuut-kdl/examples/kdl_goldens.rs) and is the M0/C7 job's: this proves the tool sees it."""
import copy
import json
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image

import parity

W, H = 1206, 891
THEME = 'synth'
STATES = 'idle,symbols,rapid_typing,memory_warning'
KEY_W, KEY_H, RADIUS = 103, 129, 25.5


def key_rows():
    keys = []
    for r, count in enumerate((10, 9, 9)):
        x0 = 9 if count == 10 else 69
        for c in range(count):
            keys.append(dict(id=f'r{r}c{c}', label=chr(97 + len(keys) % 26), rect=[x0 + c * 120, 264 + r * 159, KEY_W, KEY_H], radius=RADIUS))
    return keys


def paint(state, label, mut):
    """A small keyboard: a patterned ground, a shadow and a face for every key, a stand-in glyph, the pressed key darker."""
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    img = np.empty((H, W, 4), dtype=np.uint8)
    img[:, :, 0] = 200 + 30 * np.sin(xx / 70)
    img[:, :, 1] = 205 + 25 * np.sin(yy / 55 + xx / 300)
    img[:, :, 2] = 215 + 20 * np.cos(xx / 90 + yy / 120)
    img[:, :, 3] = 255
    pressed = None
    if state == 'rapid_typing':
        pressed = (int(label) // 90 - 1) % 10
    keys = key_rows()
    for index, key in enumerate(keys):
        x, y, w, h = key['rect']
        if not mut.get('drop_shadow'):
            img[y + 9:y + h + 9, x:x + w] = (95, 95, 105, 255)
        face = np.array((170, 190, 230, 255) if index == pressed else (240, 240, 244, 255), dtype=np.int16)
        if mut.get('fill') and (mut.get('only_label') in (None, label)) and (mut.get('only_key') in (None, index)):
            face[0] += mut['fill']
        img[y:y + h, x:x + w] = face.clip(0, 255).astype(np.uint8)
        gx, gy = x + w // 2, y + h // 2
        size = 10 if state != 'symbols' else 16
        img[gy - size:gy + size, gx - size:gx + size] = (30, 30, 40, 255)
    if state == 'memory_warning' and label == 'after' and mut.get('after_differs'):
        img[264:264 + KEY_H, 9:9 + KEY_W] = (255, 0, 0, 255)
    if state == 'memory_warning' and label == 'after' and mut.get('after_lost_legend'):
        # one key's legend gone: 20 × 20 px of a 1206 × 891 canvas
        gx, gy = 9 + KEY_W // 2, 264 + KEY_H // 2
        img[gy - 10:gy + 10, gx - 10:gx + 10] = (240, 240, 244, 255)
    return img


def frames_of(catalog, state):
    return [f['label'] for f in catalog['resolved'][state]['frames']], catalog['resolved'][state]


def make_run(name, catalog, pin=('app0', 'core0'), mut=None):
    """In memory: images {(state, label): array}, rows [capture rows], manifest meta."""
    mut = mut or {}
    images, rows = {}, []
    for state in STATES.split(','):
        labels, spec = frames_of(catalog, state)
        for frame in spec['frames']:
            label = frame['label']
            images[(state, label)] = paint(state, label, mut)
            row = dict(theme=THEME, state=state, appearance='light', path=f'{THEME}/{state}-{label}-light.png', frame=label,
                       widthPx=W, heightPx=H, scale=3, clockMs=frame['clockMs'], appCommit=pin[0], coreCommit=pin[1],
                       keys=copy.deepcopy(key_rows()))
            if spec.get('a11y'):
                row['a11y'] = [dict(id=k['id'], label=k['label'], rect=list(k['rect'])) for k in key_rows()]
            rows.append(row)
    return dict(images=images, rows=rows, meta=dict(platform=name, appCommit=pin[0], coreCommit=pin[1], dirty=False))


def write_run(directory: Path, run):
    for (state, label), img in run['images'].items():
        path = directory / THEME / f'{state}-{label}-light.png'
        path.parent.mkdir(parents=True, exist_ok=True)
        Image.fromarray(img).save(path)
    (directory / 'manifest.json').write_text(json.dumps(dict(run['meta'], captures=run['rows'])))


def row_of(run, state, label):
    return next(r for r in run['rows'] if r['state'] == state and r['frame'] == label)


def drop_frame(run, state, label):
    run['rows'] = [r for r in run['rows'] if not (r['state'] == state and r['frame'] == label)]


# ---- the cases ---------------------------------------------------------------------------------------------------------

def pins_case(catalog, edit, base_mut=None):
    """edit(head_run) breaks the head run; returns (mode, argv-builder)."""
    def build(tmp):
        base = make_run('base', catalog, pin=('app0', 'core0'), mut=base_mut)
        head = make_run('head', catalog, pin=('app1', 'core1'), mut=base_mut)
        edit(head)
        write_run(tmp / 'base', base)
        write_run(tmp / 'head', head)
        return ['pins', '--base', str(tmp / 'base'), '--head', str(tmp / 'head')]
    return build


def op_fill(head):
    # "an op draws the key face in another colour": the same op, wrong parameter, on every key
    head['images'] = {k: paint(k[0], k[1], dict(fill=14)) for k in head['images']}


def op_shadow(head):
    head['images'] = {k: paint(k[0], k[1], dict(drop_shadow=True)) for k in head['images']}


def op_one_frame(head):
    # one frame of a burst has a key face in the wrong colour; every other frame is right
    head['images'][('rapid_typing', '450')] = paint('rapid_typing', '450', dict(fill=40, only_key=4))


def op_size(head):
    for state in ('idle',):
        row_of(head, state, '0')['keys'][13]['rect'][2] += 1.5


def op_radius(head):
    row_of(head, 'idle', '0')['keys'][2]['radius'] = 28


def a11y_off(head):
    row_of(head, 'idle', '0')['a11y'][5]['rect'][0] += 2


def a11y_missing(head):
    del row_of(head, 'idle', '0')['a11y']


def clock_off(head):
    row_of(head, 'rapid_typing', '270')['clockMs'] = 300


def no_frame(head):
    drop_frame(head, 'rapid_typing', '630')


def no_state(head):
    head['rows'] = [r for r in head['rows'] if r['state'] != 'memory_warning']


def wobble(head):
    # what anti-aliasing differences look like: one level here and there
    rng = np.random.default_rng(7)
    for key, img in head['images'].items():
        noise = rng.integers(-1, 2, size=img.shape[:2], dtype=np.int16)
        mask = rng.random(img.shape[:2]) < 0.05
        out = img.astype(np.int16)
        out[:, :, :3] += (noise * mask)[:, :, None]
        head['images'][key] = out.clip(0, 255).astype(np.uint8)


def surfaces_case(catalog, edit):
    def build(tmp):
        runs = {n: make_run(n, catalog, pin=('app0', 'core0')) for n in ('keyboard', 'preview', 'still')}
        edit(runs)
        for n, run in runs.items():
            write_run(tmp / n, run)
        return ['surfaces'] + [a for n in runs for a in ('--' + n, str(tmp / n))]
    return build


def platforms_case(catalog, edit):
    def build(tmp):
        ios = make_run('ios', catalog, pin=('app0', 'core0'))
        android = make_run('android', catalog, pin=('app1', 'core0'))
        edit(ios, android)
        write_run(tmp / 'root' / 'ios', ios)
        write_run(tmp / 'root' / 'android', android)
        return ['platforms', str(tmp / 'root')]
    return build


def still_fill(runs):
    runs['still']['images'] = {k: paint(k[0], k[1], dict(fill=14)) for k in runs['still']['images']}


def preview_one_key(runs):
    runs['preview']['images'][('symbols', '0')] = paint('symbols', '0', dict(fill=50, only_key=3))


def core_differs(ios, android):
    for r in android['rows']:
        r['coreCommit'] = 'core9'
    android['meta']['coreCommit'] = 'core9'


def memory_both_broken(catalog):
    # after a memory warning BOTH runs draw something else: pairwise they agree, inside each run they do not
    def build(tmp):
        mut = dict(after_differs=True)
        base = make_run('base', catalog, pin=('app0', 'core0'), mut=mut)
        head = make_run('head', catalog, pin=('app1', 'core1'), mut=mut)
        write_run(tmp / 'base', base)
        write_run(tmp / 'head', head)
        return ['pins', '--base', str(tmp / 'base'), '--head', str(tmp / 'head')]
    return build


def issues_of(summary):
    """Every reason the report gives, in one string."""
    lines = []
    for c in summary['captures']:
        lines += c['issues']
        for f in c['frames'].values():
            lines += f['issues']
            lines += [('key %s geometry %.2f px' % (k, v['geometryErrorPx'])) if v['geometryErrorPx'] > 0.5 else ('key %s pixels' % k)
                      for k, v in f.get('keys', {}).items() if not v.get('passed', True)]
            lines += ['pixels' for k in (f.get('whole') or f.get('overlap') or {},) if k and not k['passed']]
    return '\n'.join(lines)


def says(text):
    return lambda summary: text in issues_of(summary)


def a11y_both_off(catalog):
    # the reading screen is wrong in the same way on both sides: they agree, the drawn keys do not
    def build(tmp):
        base = make_run('base', catalog, pin=('app0', 'core0'))
        head = make_run('head', catalog, pin=('app1', 'core1'))
        for run in (base, head):
            row_of(run, 'idle', '0')['a11y'][7]['rect'][1] += 3
        write_run(tmp / 'base', base)
        write_run(tmp / 'head', head)
        return ['pins', '--base', str(tmp / 'base'), '--head', str(tmp / 'head')]
    return build


def memory_one_key_lost(catalog):
    # after a memory warning BOTH runs lose one key's legend: the canvas score passes, the pairs agree, the key differs
    def build(tmp):
        mut = dict(after_lost_legend=True)
        base = make_run('base', catalog, pin=('app0', 'core0'), mut=mut)
        head = make_run('head', catalog, pin=('app1', 'core1'), mut=mut)
        write_run(tmp / 'base', base)
        write_run(tmp / 'head', head)
        return ['pins', '--base', str(tmp / 'base'), '--head', str(tmp / 'head')]
    return build


def main():
    catalog = parity.load_catalog()
    cases = [
        # name, builder, expected red?, a check on the summary
        ('control: identical runs at two pins', pins_case(catalog, lambda head: None), False, None),
        ('control: anti-aliasing-sized wobble', pins_case(catalog, wobble), False, None),
        ('op: key face colour wrong', pins_case(catalog, op_fill), True, says('pixels')),
        ('op: shadow layer missing', pins_case(catalog, op_shadow), True, says('pixels')),
        ('op: one frame of a burst wrong (worst frame decides)', pins_case(catalog, op_one_frame), True,
         lambda s: next(c for c in s['captures'] if c['state'] == 'rapid_typing')['worst']['frame'] == '450'),
        ('geometry: a key 1.5 px wide', pins_case(catalog, op_size), True, says('key r1c3 geometry 1.50 px')),
        ('geometry: a key radius', pins_case(catalog, op_radius), True, says('key r0c2 geometry 2.50 px')),
        ('reading screen: a frame 2 px off', pins_case(catalog, a11y_off), True, says('a11y frame r0c5 differs by 2.00 px')),
        ('reading screen: announced frames off the drawn keys on both sides', a11y_both_off(catalog), True, says('is 3.00 px from the drawn key')),
        ('reading screen: frames missing', pins_case(catalog, a11y_missing), True, says('missing a11y frames on head')),
        ('clock: a frame at the wrong time', pins_case(catalog, clock_off), True, says('unmatched clock metadata')),
        ('coverage: a frame of a burst missing', pins_case(catalog, no_frame), True, says('missing head capture')),
        ('coverage: a whole state missing', pins_case(catalog, no_state), True, says('missing head capture')),
        ('memory warning: after differs from before in both runs', memory_both_broken(catalog), True,
         says('after differ')),
        ('memory warning: one key lost its legend in both runs (the canvas still passes)', memory_one_key_lost(catalog), True, says('keys r0c0')),
        ('surfaces: three places identical', surfaces_case(catalog, lambda runs: None), False, None),
        ('surfaces: the wardrobe still has another face colour', surfaces_case(catalog, still_fill), True,
         lambda s: all(c['pair'] != 'keyboard|preview' or c['status'] == 'pass' for c in s['captures'])),
        ('surfaces: the workshop preview draws one key wrongly', surfaces_case(catalog, preview_one_key), True,
         lambda s: {c['pair'] for c in s['captures'] if c['status'] != 'pass'} == {'keyboard|preview', 'preview|still'}),
        ('platforms: same Core', platforms_case(catalog, lambda ios, android: None), False, None),
        ('platforms: different Core revisions', platforms_case(catalog, core_differs), True, says('different Core revisions')),
    ]
    failures = 0
    for name, build, want_red, check in cases:
        with tempfile.TemporaryDirectory() as scratch:
            tmp = Path(scratch)
            argv = build(tmp)
            out = tmp / 'out'
            code = parity.main(argv + ['--out', str(out), '--themes', THEME, '--states', STATES, '--appearances', 'light'])
            summary = json.loads((out / 'summary.json').read_text())
            report = (out / 'report.html').read_text()
            red = bool(summary['red'])
            problems = []
            if red != want_red:
                problems.append(f'expected {"red" if want_red else "green"}, report is {"red" if red else "green"}')
            if (code != 0) != want_red:
                problems.append(f'exit code {code}')
            if want_red and 'background:#c62828' not in report:
                problems.append('the report has no red banner')
            if not want_red and 'background:#2e7d32' not in report:
                problems.append('the report has no green banner')
            if check is not None and not check(summary):
                problems.append('the report does not point at the broken part')
            print(('ok    ' if not problems else 'FAIL  ') + name + ('' if not problems else '  -> ' + '; '.join(problems)))
            if want_red and not problems:
                print('      the report says: ' + (issues_of(summary).split('\n')[0][:110] or '(pixels)'))
            failures += bool(problems)
    # A --theme-list that is not there stops the run (exit 2) instead of shrinking the coverage unseen.
    with tempfile.TemporaryDirectory() as scratch:
        tmp = Path(scratch)
        argv = pins_case(catalog, lambda head: None)(tmp)
        code = parity.main(argv + ['--out', str(tmp / 'out'), '--theme-list', str(tmp / 'no-such-themes.json')])
        problems = [] if code == 2 and not (tmp / 'out' / 'summary.json').exists() else [f'exit code {code} for a missing --theme-list']
        print(('ok    ' if not problems else 'FAIL  ') + 'a --theme-list that is not there stops the run' + ('' if not problems else '  -> ' + '; '.join(problems)))
        failures += bool(problems)
    print(f'\n{len(cases) + 1 - failures}/{len(cases) + 1} as expected')
    return 1 if failures else 0
