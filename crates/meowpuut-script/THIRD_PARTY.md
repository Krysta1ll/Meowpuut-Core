# Third-party code

## fdlibm (via FreeBSD `msun`, musl and the MIT `libm` crate)

`src/fold/math/{trig,inverse,exp_log}.rs` port the algorithms and polynomial coefficients of Sun's fdlibm as carried by FreeBSD `msun`, musl libc and the Rust `libm` crate: the kernels `__sin` and `__cos`, the small and medium paths of `__rem_pio2`, `asin`, `acos`, `atan`, `exp` (with musl's `scalbn`) and `log`. LANGUAGE.md §15 requires these functions to be pure Rust and pinned, so they do not depend on the platform's math library.

The Rust code follows the published fdlibm algorithms and decimal coefficients. The logarithm is pinned to FreeBSD’s `e_log.c` at revision `79d5c5beab281b225e29ce6fbc6128de781ba244`. The default Rust suite checks 38 logarithm bit pairs and seven sine/cosine pairs from compiled msun. The small reduction paths through about 9π/4 affect the last bit for some inputs. `tests/tools/diff_fdlibm.py` compiles the pinned C logarithm and the Rust kernel, then compares outputs for powers of two and adjacent doubles, branch boundaries, random bit patterns, and special values. It checks NaNs by class because Mew maps every NaN to zero. The wider platform-libm accuracy grids cover all ten transcendental functions in `tests/s4_math.rs`. Note 89 in `SPEC_NOTES.md` records the remaining algorithm differences.

Coefficient diff (2026-12-03): every constant of `fold::math` (83 comparisons: `S1`–`S6`, `C1`–`C6`, `invpio2`, `pio2_{1,2,3}{,t}`, `pio2_hi/lo`, `pS0`–`pS5`, `qS1`–`qS4`, `atanhi/atanlo/aT`, `pi`, `pi_lo`, `ln2HI/LO`, `invln2`, `P1`–`P5`, the `exp` thresholds, `Lg1`–`Lg7`) was compared bit for bit with both the decimal literal and the hex words of FreeBSD `lib/msun/src/{k_sin,k_cos,e_rem_pio2,e_asin,e_acos,s_atan,e_atan2,e_exp,e_log}.c` at freebsd/freebsd-src commit `79d5c5beab281b225e29ce6fbc6128de781ba244`: **0 mismatches**. `tests/tools/diff_fdlibm.py` repeats the diff (its docstring has the fetch commands). The branch thresholds on the high word (`0x3e500000`, `0x3e46a09e`, `0x3e400000`, `0x3fe921fb`, `0x3fef3333`, `0x3c600000`, `0x44100000`, `0x3fdc0000`, `0x3ff30000`, `0x3fe60000`, `0x40038000`, `0x3fd62e42`, `0x3ff0a2b2`, `0x3e300000`) were checked by hand against the same files.

fdlibm's notice, which applies to the coefficients and algorithms:

> Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved.
>
> Developed at SunPro, a Sun Microsystems, Inc. business.
> Permission to use, copy, modify, and distribute this software is freely granted, provided that this notice is preserved.

musl is MIT-licensed (Copyright © 2005–2020 Rich Felker, et al.); the `libm` crate is MIT/Apache-2.0.


## Unicode character data

The safety gate uses a generated snapshot of Unicode 15.1.0 for NFKC and decimal digits. Reproduce the data with `python3 -I tests/tools/unicode_tables.py` using Python with that UCD version. The [Unicode notice](src/check/unicode/LICENSE.txt) accompanies the tables. [Unicode normalization, revision 54](https://www.unicode.org/reports/tr15/tr15-54.html)
