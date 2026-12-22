#!/usr/bin/env python3
"""The evaluation's ground truth (scripts/ime_eval_align.py): split, polyphones by word, variants, keys."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from ime_eval_align import Table, nine_key  # noqa: E402

ROWS = [
    ("yin", "yin2", "银", "銀", 500),
    ("hang", "hang2", "行", "行", 6800),
    ("xing", "xing2", "行", "行", 9000),
    ("yinhang", "yin2hang2", "银行", "銀行", 3000),
    ("wo", "wo3", "我", "我", 9000),
    ("qu", "qu4", "去", "去", 8000),
    ("le", "le5", "了", "了", 9500),
    ("liao", "liao3", "了", "了", 3000),
    ("lv", "lv4", "绿", "綠", 2000),
    ("lvse", "lv4se4", "绿色", "綠色", 900),
    ("se", "se4", "色", "色", 1000),
    ("bad", "ba1", "八", "八", 1),          # key does not spell the reading: ignored
]


class AlignTest(unittest.TestCase):
    def setUp(self):
        self.t = Table(ROWS)

    def test_word_fixes_polyphone(self):
        al = self.t.align("我去銀行")
        self.assertEqual(al.syllables, ["wo", "qu", "yin", "hang"])
        self.assertEqual([f for f, _ in al.words], ["我", "去", "銀行"])
        self.assertEqual(al.poly, 0)

    def test_single_polyphone_counted_and_most_counted_reading(self):
        al = self.t.align("行了")
        self.assertEqual(al.syllables, ["xing", "le"])
        self.assertEqual(al.poly, 2)

    def test_fewest_words_wins_over_counts(self):
        # 綠色 (one word, 900) beats 綠 + 色 (two words, more counts).
        self.assertEqual([f for f, _ in self.t.align("綠色").words], ["綠色"])

    def test_variant_and_simplified_input(self):
        self.assertEqual(self.t.align("我去銀行").variant(), "我去银行")
        self.assertEqual(self.t.align("绿色").variant(), "綠色")
        self.assertEqual(self.t.align("绿色").syllables, ["lv", "se"])

    def test_script_sets(self):
        self.assertEqual((self.t.trad, self.t.simp), ({"銀", "綠"}, {"银", "绿"}))

    def test_unknown_character_is_unaligned(self):
        self.assertIsNone(self.t.align("我八"))

    def test_nine_key(self):
        self.assertEqual(nine_key("lvse"), "5873")
        self.assertEqual(nine_key("abcdefghijklmnopqrstuvwxyz"), "22233344455566677778889999")


if __name__ == "__main__":
    unittest.main()
