"""Diff the fold::math coefficients against fdlibm as carried by FreeBSD msun
(LANGUAGE.md §15). Compares f64 bit patterns: the Rust literal (Python's float()
rounds correctly, as rustc does) against both the C decimal literal and the
hex words in the C comment. Also build the pinned e_log.c and the actual
Rust kernel and compare their output bits. Requires cc and rustc.
Exit status 1 on any mismatch.

    SHA=79d5c5beab281b225e29ce6fbc6128de781ba244   # freebsd/freebsd-src, the revision diffed
    for f in k_sin.c k_cos.c e_rem_pio2.c e_asin.c e_acos.c s_atan.c e_atan2.c e_exp.c e_log.c; do
      curl -fsS -o "$DIR/$f" "https://raw.githubusercontent.com/freebsd/freebsd-src/$SHA/lib/msun/src/$f"
    done
    python3 -I tests/tools/diff_fdlibm.py "$DIR" src/fold/math
"""
import hashlib
import json
import os
import pathlib
import random
import re
import struct
import subprocess
import sys
import tempfile

msun, rs = map(pathlib.Path, sys.argv[1:3])

def bits(v):
    return struct.unpack('<Q', struct.pack('<d', v))[0]

C_LINE = re.compile(r'([-+]?\d\.\d+[eE][-+]?\d+)[^/]*/\*[^*]*?(?:0x)?([0-9A-Fa-f]{8})[ ,]+(?:0x)?([0-9A-Fa-f]{8})')

def c_consts(fname):
    out = {}
    lines = (msun / fname).read_text().splitlines()
    arr = None; idx = 0
    for ln in lines:
        m_arr = re.match(r'.*?(\w+)\[\d*\]\s*=', ln)
        if m_arr:
            arr = m_arr.group(1); idx = 0
        m = C_LINE.search(ln)
        if not m:
            continue
        dec, h, l = m.groups()
        name_m = re.match(r'\s*(\w+)\s*=', ln)
        if name_m and name_m.group(1) not in ('static', 'double'):
            key = name_m.group(1); arr = None
        elif arr:
            key = f'{arr}[{idx}]'; idx += 1
        else:
            continue
        out[key] = (bits(float(dec)), int(h + l, 16), dec)
    return out

STD = {
    'std::f64::consts::FRAC_PI_2': 1.57079632679489661923132169163975144,
    'std::f64::consts::FRAC_PI_4': 0.785398163397448309615660845819875721,
    'std::f64::consts::PI': 3.14159265358979323846264338327950288,
    'std::f64::consts::FRAC_2_PI': 0.636619772367581343075535053490057448,
    'std::f64::consts::LOG2_E': 1.44269504088896340735992468100189214,
}

def rust_val(expr):
    expr = expr.strip().rstrip(',;')
    if expr == '1.5 / f64::EPSILON':
        return 1.5 * 2.0**52
    if expr in STD:
        return STD[expr]
    return float(expr.replace('_', ''))

def rust_consts(fname):
    text = (rs / fname).read_text()
    out = {}
    for m in re.finditer(r'const (\w+): f64 = ([^;]+);', text):
        out[m.group(1)] = rust_val(m.group(2))
    for m in re.finditer(r'const (\w+): \[f64; \d+\] = \[(.*?)\];', text, re.S):
        for i, e in enumerate(x for x in m.group(2).split(',') if x.strip()):
            out[f'{m.group(1)}[{i}]'] = rust_val(e)
    for m in re.finditer(r'(\d{3}\.\d[\d_]*)', text):  # inline thresholds in exp()
        out.setdefault('literal ' + m.group(1), float(m.group(1).replace('_', '')))
    return out

PAIRS = [
    ('trig.rs', 'k_sin.c', {f'S{i}': f'S{i}' for i in range(1, 7)}),
    ('trig.rs', 'k_cos.c', {f'C{i}': f'C{i}' for i in range(1, 7)}),
    ('trig.rs', 'e_rem_pio2.c', {'INVPIO2': 'invpio2', 'PIO2_1': 'pio2_1', 'PIO2_1T': 'pio2_1t',
                                  'PIO2_2': 'pio2_2', 'PIO2_2T': 'pio2_2t', 'PIO2_3': 'pio2_3', 'PIO2_3T': 'pio2_3t'}),
    ('inverse.rs', 'e_asin.c', {'PIO2_HI': 'pio2_hi', 'PIO2_LO': 'pio2_lo',
                                **{f'PS{i}': f'pS{i}' for i in range(6)}, **{f'QS{i}': f'qS{i}' for i in range(1, 5)}}),
    ('inverse.rs', 'e_acos.c', {'PIO2_HI': 'pio2_hi', 'PIO2_LO': 'pio2_lo',
                                **{f'PS{i}': f'pS{i}' for i in range(6)}, **{f'QS{i}': f'qS{i}' for i in range(1, 5)}}),
    ('inverse.rs', 's_atan.c', {**{f'ATAN_HI[{i}]': f'atanhi[{i}]' for i in range(4)},
                                **{f'ATAN_LO[{i}]': f'atanlo[{i}]' for i in range(4)},
                                **{f'AT[{i}]': f'aT[{i}]' for i in range(11)}}),
    ('inverse.rs', 'e_atan2.c', {'PI': 'pi', 'PI_LO': 'pi_lo'}),
    ('exp_log.rs', 'e_exp.c', {'LN2HI': 'ln2HI[0]', 'LN2LO': 'ln2LO[0]', 'INVLN2': 'invln2',
                               **{f'P{i}': f'P{i}' for i in range(1, 6)},
                               'literal 709.782_712_893_383_973_096': 'o_threshold',
                               'literal 745.133_219_101_941_108_42': 'u_threshold'}),
    ('exp_log.rs', 'e_log.c', {'LN2HI': 'ln2_hi', 'LN2LO': 'ln2_lo', **{f'LG{i}': f'Lg{i}' for i in range(1, 8)}}),
]

bad = 0; n = 0
for rfile, cfile, mapping in PAIRS:
    c = c_consts(cfile); r = rust_consts(rfile)
    for rk, ck in mapping.items():
        n += 1
        if ck not in c or rk not in r:
            print(f'MISSING  {rfile}:{rk} <-> {cfile}:{ck}  (c has: {sorted(c)[:40]})'); bad += 1; continue
        cdec, chex, dec = c[ck]
        rv = r[rk]
        if ck == 'u_threshold':
            rv = -rv  # Rust compares x < -745.13…
        rb = bits(rv)
        status = 'ok' if rb == chex == cdec else 'MISMATCH'
        if status != 'ok':
            bad += 1
        print(f'{status:8} {rfile}:{rk:12} {rb:016X}  C {cfile}:{ck} hex {chex:016X} dec {cdec:016X}')
print(f'{n} compared, {bad} mismatches')
if bad:
    sys.exit(1)

# Copy the upstream source verbatim into an isolated build directory. Only
# the FreeBSD private header's word accessors and weak alias need a shim.
C_HEADER = """
#include <stdint.h>
#include <string.h>
typedef uint32_t u_int32_t;
#define __weak_reference(a, b)
static uint64_t word(double x) {
    uint64_t bits;
    memcpy(&bits, &x, sizeof(bits));
    return bits;
}
#define GET_HIGH_WORD(h, x) ((h) = (int32_t)(word(x) >> 32))
#define EXTRACT_WORDS(h, l, x) do { GET_HIGH_WORD(h, x); (l) = (uint32_t)word(x); } while (0)
#define SET_HIGH_WORD(x, h) do { \
    uint64_t w = (word(x) & UINT32_MAX) | ((uint64_t)(uint32_t)(h) << 32); \
    memcpy(&(x), &w, sizeof(w)); \
} while (0)
"""

C_DRIVER = """
#include <stdio.h>
double msun_log(double);
int main(void) {
    double x;
    while (fread(&x, sizeof(x), 1, stdin) == 1) {
        double y = msun_log(x);
        if (fwrite(&y, sizeof(y), 1, stdout) != 1) return 1;
    }
    return ferror(stdin) || fflush(stdout);
}
"""

RUST_DRIVER = """
use std::io::{self, Read, Write};
fn main() -> io::Result<()> {
    let mut input = Vec::new();
    io::stdin().read_to_end(&mut input)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    for chunk in input.chunks_exact(8) {
        let x = f64::from_ne_bytes(chunk.try_into().unwrap());
        out.write_all(&math::log(x).to_ne_bytes())?;
    }
    out.flush()
}
"""

def log_inputs():
    rng = random.Random(0xFD11B)
    # Nonnegative finite random bit patterns include subnormals. Exercise
    # both neighbours of every exact power of two and of each high-word
    # branch near 1 (k = 0) and at two other scales (k != 0).
    words = {rng.randrange(0x7ff0000000000000) for _ in range(100_000)}
    for exponent in range(1, 0x7ff):
        words.update((exponent << 52) + delta for delta in (-1, 0, 1))
    for exponent in (0x3fe, 0x3ff, 0x400):
        for fraction in (0, 1, 0x6147a, 0x6a09c, 0x6b851, 0xffffe, 0xfffff):
            boundary = (exponent << 52) | (fraction << 32)
            words.update(boundary + delta for delta in (-1, 0, 1, 0xffffffff))
    words.update(bits(x) for x in (0., -0., -1., float("inf"), float("-inf"), float("nan")))
    words.update((1, 0x7fefffffffffffff))
    return sorted(words)

def diff_log(directory):
    source = (msun / 'e_log.c').read_bytes()
    if hashlib.sha256(source).hexdigest() != '650a675a9fb841c48c350b0d7dad4f819e62b4dc1bd402bdb173486fddde222e':
        sys.exit('e_log.c does not match freebsd/freebsd-src 79d5c5be')
    (directory / 'e_log.c').write_bytes(source)
    (directory / 'math_private.h').write_text(C_HEADER)
    (directory / 'math.h').write_text('/* e_log.c needs no public declarations. */\n')
    (directory / 'driver.c').write_text(C_DRIVER)
    modules = {'math': rs / 'mod.rs', 'limits': rs.parent.parent / 'limits.rs'}
    imports = ''.join(f'#[path={json.dumps(str(p.resolve()), ensure_ascii=False)}] mod {name};\n'
                      for name, p in modules.items())
    (directory / 'driver.rs').write_text(imports + RUST_DRIVER)
    subprocess.run([os.environ.get('CC', 'cc'), '-O2', '-ffp-contract=off', '-fno-builtin',
                    '-Dlog=msun_log', 'e_log.c', 'driver.c', '-o', 'c_log'], cwd=directory, check=True)
    subprocess.run(['rustc', '--edition=2021', '-O', '-Awarnings', 'driver.rs', '-o', 'rust_log'],
                   cwd=directory, check=True)
    inputs = log_inputs()
    data = b''.join(struct.pack('=Q', x) for x in inputs)
    reference, actual = (subprocess.check_output([directory / exe], input=data) for exe in ('c_log', 'rust_log'))
    if len(reference) != len(data) or len(actual) != len(data):
        sys.exit('incomplete log differential output')
    mismatches = 0
    for x, (want,), (got,) in zip(inputs, struct.iter_unpack('=Q', reference), struct.iter_unpack('=Q', actual)):
        # NaN signs/payloads are target-specific; Mew maps every NaN to zero.
        if want != got and not (is_nan_word(want) and is_nan_word(got)):
            if mismatches < 5:
                print(f'log({x:016x}): msun {want:016x}, Rust {got:016x}')
            mismatches += 1
    print(f'{len(inputs)} log results compared, {mismatches} mismatches (NaNs by class)')
    return mismatches

def is_nan_word(word):
    return (word & 0x7fffffffffffffff) > 0x7ff0000000000000

with tempfile.TemporaryDirectory() as directory:
    sys.exit(1 if diff_log(pathlib.Path(directory).resolve()) else 0)
