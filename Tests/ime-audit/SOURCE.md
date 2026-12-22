# IME audit reference sets

Read by `crates/meowpuut-ime-audit` (`scripts/ime-audit.py`, and the lexicon gate in
`scripts/check-lexicon.py`). Made by `scripts/ime-audit-refs.py` from one source:

- **Unihan 18.0.0** (Unicode Character Database), https://www.unicode.org/Public/18.0.0/ucd/Unihan.zip,
  fetched 2026-12-04, 8,340,649 bytes, sha256 `4c93ea9c1f636451729a840978f1667a53886af37ba854fdcce109721c63d43e`
  (the same file `scripts/mimo_jp_pipeline.py` pins). Licence: Unicode-3.0, which allows redistribution
  with the notice (`Licenses/mimo-jp-Unicode-3.0.txt` in the built lexicon).

```sh
python3 -I scripts/ime-audit-refs.py --unihan <dir with Unihan_*.txt> --out Tests/ime-audit
```

| file | rows | sha256 |
|---|---|---|
| `characters.tsv` | 10,133 | `84b2773590c98c638405d2ee82074776c432261709cbd7ba48754a03d2c255f6` |
| `variants.tsv` | 16,140 | `bb7328cdaf8a4b2d3b7bfeb2f5e2be881fcf97bedc8412cdacb35b239d57fb80` |

- Simplified set: 通用规范汉字表 (kTGH), 一级 = positions 1–3,500, with 通用规范汉字字典 readings
  (kTGHZ2013) and kMandarin.
- Traditional set: Big5 常用字 (kBigFive A440–C67E, 5,401 characters).
- Reading counts: 现代汉语频率词典 (kHanyuPinlu). Variants: kTraditionalVariant, kSimplifiedVariant,
  kSemanticVariant, kZVariant; Big5 membership (kBigFive).

## Kept outside the repository

The full audit (kept outside the repository) also used, with the URLs, dates and sha256 recorded there:

- 教育部《常用國字標準字體表》 (4,808 characters) as the Traditional set: no redistribution licence.
- 教育部《國語辭典簡編本》 Zhuyin readings: CC BY-ND 3.0 TW, so an extract may not be redistributed.
- SUBTLEX-CH word frequencies (check C's 20,000 words): no redistribution licence.
- CC-CEDICT readings of those words: CC BY-SA 4.0; kept with the list it reads.
