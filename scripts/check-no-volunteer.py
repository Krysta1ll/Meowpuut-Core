#!/usr/bin/env python3
"""Checks that the keyboard never volunteers a word of the never-volunteer list, and still types it.

  python3 scripts/check-no-volunteer.py [--resources DIR] [--lib PATH] [--quick] [--skip-typos] [--jobs N] [--show N]

The words come from Resources/Lexicon/blocked-terms.txt (read with scripts/blocked_terms.py) and the
rows the build marked with it (the sixth field `n` of native-pinyin.tsv and native-zhuyin.tsv); none
is written here. Through the C interface of the release library (mimo_base.bin with mimo_en.bin
attached, as the clients load them) it asks:

  predictions  mpn_predict after the 6,000 heaviest words, after each first part of every marked word
               (the first character of a three-character word) and after every marked word, Traditional and Simplified;
               a prediction may not be a marked word nor finish one with the last three characters
               before it (the text the predictor reads)
  prefixes     every key while a marked word is typed in full Pinyin and Zhuyin (each shorter input
               is a completion of it)
  initials     the initials of every marked word (Pinyin with and without zh/ch/sh, Zhuyin first
               symbols, nine-key digits) and its first syllable followed by initials
  typos        one-key typos and fuzzy sounds of every marked word's Pinyin (a key dropped, doubled
               or swapped, a neighbouring key, n/ng, z/zh)
  wrong tones  every marked word typed in full, in Pinyin with digits and in Zhuyin, with each other tone
               on one syllable at a time; not where the word is listed with that reading too. Nor in Zhuyin
               that is also one syllable (ㄕㄨㄟˇ is 水), without the tones before the last
  english      completions of every prefix, corrections of one-key typos, nine-key digits of every
               prefix of the [en] words, next words after the 2,000 heaviest English words and after
               every [en] word
  emoji        associations.json: no key with a listed term, no flag or banned symbol

A candidate volunteers a marked word when it is the word and the keys are not its full spelling, or
when it is not itself a lexicon word and holds a marked word that the keys do not spell. A
prediction volunteers when it is a marked word or completes one with the text before it.
It also checks that every marked word typed in full is among the first 20 candidates: in Pinyin, in
Zhuyin with every tone and in Zhuyin with the tone of the last syllable only (as people type every
other word; not where those keys also read as fewer syllables, ㄕㄨㄟˇ for 水), and that every [zh] term of the list is a marked word of its own (a term that is no
lexicon word is still built from smaller words, and the engine knows the list by its marked rows).
scripts/no-volunteer-known.txt names the words known not to be, as hashes of keys and word; it must
match what is found, so a word that is mended leaves the list (--write-known writes it).

Exit 0 when nothing is volunteered and the lost words are the known ones, 1 otherwise.
"""
import argparse
import collections
import ctypes
import hashlib
import importlib.util
import json
import multiprocessing
import os
import re
import sys
import types
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
import blocked_terms  # noqa: E402

TONES_ZHUYIN = " 6347"
TONES_PINYIN = "12345"
DIGITS = "22233344455566677778889999"
NEIGHBOURS = {
    "q": "wa", "w": "qes", "e": "wrd", "r": "etf", "t": "ryg", "y": "tuh", "u": "yij", "i": "uok", "o": "ipl", "p": "o",
    "a": "qsz", "s": "awdx", "d": "sefc", "f": "drgv", "g": "fthb", "h": "gyjn", "j": "hukm", "k": "jil", "l": "ko",
    "z": "asx", "x": "zsdc", "c": "xdfv", "v": "cfgb", "b": "vghn", "n": "bhjm", "m": "njk",
}
TOP = 10
KNOWN = ROOT / "scripts/no-volunteer-known.txt"
EXACT_TOP = 20


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    loaded = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(loaded)
    return loaded


def load_core(lib):
    core = ctypes.CDLL(str(lib))
    ptr, text, number, size = ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int, ctypes.c_size_t
    for name, result, arguments in (
            ("mpn_lexicon_create_from_base", ptr, (text, size, number)),
            ("mpn_lexicon_attach_pairs", number, (ptr, text, size, ptr, ptr)),
            ("mpn_lexicon_attach_english", number, (ptr, text, size, ptr, ptr)),
            ("mpn_session_create", ptr, (ptr,)),
            ("mpn_nine_key_session_create", ptr, (ptr,)),
            ("mpn_set_simplified", None, (ptr, number)),
            ("mpn_add_japanese_word", number, (ptr, text, text, number)),
            ("mpn_key", number, (ptr, ctypes.c_int32)),
            ("mpn_clear", None, (ptr,)),
            ("mpn_candidate_count", size, (ptr,)),
            ("mpn_candidate", text, (ptr, size)),
            ("mpn_candidate_consumed", size, (ptr, size)),
            ("mpn_predict", size, (ptr, text, size)),
            ("mpn_prediction", text, (ptr, size)),
            ("mpn_text_no_suggest", number, (ptr, text)),
            ("mpn_english_open", ptr, (ctypes.c_void_p, size, number)),
            ("mpn_english_query_create", ptr, ()),
            ("mpn_english_complete", size, (ptr, ptr, text, text, ctypes.c_uint32)),
            ("mpn_english_correct", size, (ptr, ptr, text, text, ctypes.c_uint32)),
            ("mpn_english_predict", size, (ptr, ptr, text, ctypes.c_uint32)),
            ("mpn_english_nine_key", size, (ptr, ptr, text, text, ctypes.c_uint32)),
            ("mpn_english_text", text, (ptr, size))):
        function = getattr(core, name)
        function.restype, function.argtypes = result, arguments
    return core


class Lexicon:
    """The rows of native-pinyin.tsv and native-zhuyin.tsv: every text, and the marked words with the
    keys that spell them in full (letters without tones)."""

    def __init__(self, resources):
        self.texts = set()
        self.spelled = collections.defaultdict(set)   # marked text -> full spellings (pinyin letters, zhuyin keys)
        self.pinyin = {}                              # marked text -> (reading, bare) of its heaviest full pinyin row
        self.zhuyin = {}
        self.toned = {"pinyin": collections.defaultdict(set), "zhuyin": collections.defaultdict(set)}  # marked text -> full readings, every tone typed
        self.simplified = {}                          # marked text -> its Simplified text
        self.traditional = set()                      # marked texts that Traditional Pinyin output spells
        self.zhuyin_texts = set()                     # marked texts of Zhuyin rows (Zhuyin output is Traditional)
        self.heaviest = []                            # (weight, hant, hans) of unmarked words
        self.keep = set()                             # everyday words that hold a listed word (`k`: 印度支那)
        self.fewest = {}                              # Zhuyin keys without tones -> fewest syllables of a row
        anywhere, _, keep = blocked_terms._zh()
        for mode in ("pinyin", "zhuyin"):
            best = {}
            with open(resources / f"check-sources/native-{mode}.tsv", encoding="utf-8") as rows:
                next(rows)
                for line in rows:
                    fields = line.rstrip("\n").split("\t")
                    if len(fields) < 5:
                        break  # the context table follows
                    bare, reading, hant, hans, weight = fields[:5]
                    self.texts.update((hant, hans))
                    if mode == "zhuyin":
                        n = sum(reading.count(k) for k in TONES_ZHUYIN)
                        self.fewest[bare] = min(self.fewest.get(bare, n), n)
                    if len(fields) == 6 and fields[5] == "k":
                        self.keep.update((hant, hans))
                    marked = len(fields) == 6 and fields[5] == "n"
                    full = mode == "zhuyin" or (bare.islower() and fully_spelled(reading))
                    if marked and full:
                        if mode == "pinyin":
                            self.traditional.add(hant)
                        else:
                            self.zhuyin_texts.add(hant)
                        for text in (hant, hans):
                            self.spelled[text].add(bare.lower())
                            self.toned[mode][text].add(reading)
                            self.simplified[text] = hans
                            if best.get(text, (-1,))[0] < int(weight):
                                best[text] = (int(weight), reading, bare)
                    elif mode == "pinyin" and full and not marked and 2 <= len(hans) <= 4 and bare.islower():
                        self.heaviest.append((int(weight), hant, hans))
            getattr(self, mode).update({text: (reading, bare) for text, (_, reading, bare) in best.items()})
        # A marked text inside another text counts only when it holds a term that matches anywhere
        # (a whole-word term, =term, is not volunteered by a longer word that happens to hold it).
        self.inside = {t for t, hans in self.simplified.items()
                       if len(t) >= 2 and hans not in keep and anywhere.search(hans)}
        self.longest = max(map(len, self.spelled), default=1)
        self.heaviest.sort(reverse=True)


def fully_spelled(reading):
    """A pinyin reading of whole syllables (not initials: t1a1m2)."""
    return all(re.search("[aeiouv]", s) for s in re.split("[1-5]", reading) if s)


def letters(keys, pinyin):
    if pinyin:
        return re.sub("[^a-z]", "", keys.lower())
    return "".join(k for k in keys if k not in TONES_ZHUYIN + "'")


class Checker:
    def __init__(self, lexicon, show):
        self.lex = lexicon
        self.found = collections.defaultdict(list)
        self.counts = collections.Counter()
        self.show = show

    def report(self, kind, keys, text):
        self.found[kind].append((keys, text))

    def candidate_volunteers(self, keys, text, pinyin, spell=None):
        """`keys`: the keys the candidate reads (its consumed part). `spell` turns a full spelling
        into keys (nine-key digits); by default the letters of the keys are compared."""
        typed = letters(keys, pinyin) if spell is None else keys.replace("'", "")
        spellings = lambda t: {spell(s) if spell else s for s in self.lex.spelled[t]} - {None}
        if text in self.lex.spelled:
            return typed not in spellings(text)
        if text in self.lex.texts:
            return False
        n, longest = len(text), self.lex.longest
        # A listed word inside an everyday word that holds it (密支那) is not looked for.
        kept = [(a, b) for a in range(n) for b in range(a + 3, n + 1) if text[a:b] in self.lex.keep]
        for a in range(n):
            for b in range(a + 2, min(n, a + longest) + 1):
                part = text[a:b]
                if any(ka <= a and b <= kb for ka, kb in kept):
                    continue
                if part in self.lex.inside and not any(s in typed for s in spellings(part)):
                    return True
        return False

    def prediction_volunteers(self, before, prediction):
        """The predictor reads the last three characters before the cursor."""
        if prediction in self.lex.spelled:
            return True
        tail = before[-3:]
        joined = tail + prediction
        n = len(joined)
        for a in range(len(tail)):
            for b in range(len(tail) + 1, min(n, a + self.lex.longest) + 1):
                if joined[a:b] in self.lex.inside or (a == 0 and joined[a:b] in self.lex.spelled and b - a == n):
                    return True
        return False


def type_keys(core, session, keys, each):
    """Types `keys` key by key into a cleared session; `each(prefix)` after every key."""
    core.mpn_clear(session)
    for end, key in enumerate(keys, 1):
        core.mpn_key(session, ord(key))
        each(keys[:end])


def candidates(core, session, top):
    count = min(core.mpn_candidate_count(session), top)
    return [core.mpn_candidate(session, i).decode("utf-8") for i in range(count)]


def read_candidates(core, session, top):
    """(text, input bytes it reads) of the first `top` candidates."""
    count = min(core.mpn_candidate_count(session), top)
    return [(core.mpn_candidate(session, i).decode("utf-8"), core.mpn_candidate_consumed(session, i)) for i in range(count)]


def keypad(spelling):
    """Nine-key digits of a Pinyin spelling (None for Zhuyin keys)."""
    if not (spelling.isascii() and spelling.isalpha()):
        return None
    return "".join(DIGITS[ord(c) - 97] for c in spelling.lower())


def initials_of(reading, pinyin):
    """Initials keys of a full reading: (first letters, with zh/ch/sh in full) or Zhuyin first symbols."""
    if pinyin:
        syllables = [s for s in re.split("[1-5]", reading) if s]
        short = "".join(s[0] for s in syllables)
        full = "".join(s[:2] if s[:2] in ("zh", "ch", "sh") else s[0] for s in syllables)
        mixed = syllables[0] + "".join(s[0] for s in syllables[1:])
        return syllables, {short, full, mixed} - {"".join(syllables)}
    syllables = [s for s in re.split("[" + re.escape(TONES_ZHUYIN) + "]", reading) if s]
    return syllables, {"".join(s[0] for s in syllables)} - {"".join(syllables)}


def typos(bare):
    """One-key typos and fuzzy sounds of plain letters, at most 12."""
    out = []
    n = len(bare)
    for i in (n // 2, n - 2, 1):
        if 0 < i < n:
            out.append(bare[:i] + bare[i + 1:])                       # a key dropped
            out.append(bare[:i] + bare[i] + bare[i:])                 # a key doubled
            out.append(bare[:i - 1] + bare[i] + bare[i - 1] + bare[i + 1:])  # two keys swapped
            near = NEIGHBOURS.get(bare[i], "")
            if near:
                out.append(bare[:i] + near[0] + bare[i + 1:])         # a neighbouring key
    out.append(re.sub("ng$", "n", bare) if bare.endswith("ng") else re.sub("n$", "ng", bare))
    out.append(re.sub("^(z|c|s)h", r"\1", bare) if re.match("^[zcs]h", bare) else re.sub("^([zcs])", r"\1h", bare))
    out.append(bare + "g" if bare.endswith("n") else bare + "n")
    return [t for t in dict.fromkeys(out) if t != bare][:12]


def check_chinese(core, base, resources, lex, checker, quick, skip_typos, shard):
    """`shard` takes one worker's share of a list; the shares of all workers make the list."""
    py = core.mpn_lexicon_create_from_base(base, len(base), 1)
    english = ctypes.create_string_buffer((resources / "mimo_en.bin").read_bytes())
    if not core.mpn_lexicon_attach_english(py, english, len(english) - 1, None, None):
        sys.exit("check-no-volunteer: mimo_en.bin was not accepted")
    zy = core.mpn_lexicon_create_from_base(base, len(base), 0)
    pool = json.loads((resources / "native-japanese.json").read_text(encoding="utf-8"))
    sessions = {}
    for script in "ts":
        session = core.mpn_session_create(py)
        core.mpn_set_simplified(session, 1 if script == "s" else 0)
        for reading, entries in pool.items():
            if entries:
                core.mpn_add_japanese_word(session, reading.encode(), entries[0]["text"].encode(), entries[0]["weight"])
        sessions[script] = session
    zhuyin = core.mpn_session_create(zy)
    nine = core.mpn_nine_key_session_create(py)
    core.mpn_set_simplified(nine, 1)
    hold = english

    def watch(session, pinyin, kind, top=TOP, spell=None):
        def each(keys):
            checker.counts[kind] += 1
            for text, consumed in read_candidates(core, session, top):
                if checker.candidate_volunteers(keys[:consumed], text, pinyin, spell):
                    checker.report(kind, keys, text)
        return each

    words = shard(sorted(lex.pinyin, key=lambda t: (lex.simplified[t], t)))
    by_script = {"s": [t for t in words if t == lex.simplified[t]], "t": [t for t in words if t in lex.traditional]}
    # Typed in full: no shorter input offers the word, and the full spelling still does.
    lost = []
    for script, session in sessions.items():
        for text in by_script[script]:
            reading, bare = lex.pinyin[text]
            spelling = bare.lower()
            type_keys(core, session, spelling, watch(session, True, "prefix (pinyin)"))
            if text not in candidates(core, session, EXACT_TOP) and not text.isascii():
                lost.append((spelling, text))
    for text in shard(sorted(lex.zhuyin_texts)):
        reading = lex.zhuyin[text][0]
        type_keys(core, zhuyin, reading, watch(zhuyin, False, "prefix (zhuyin)"))
        if text not in candidates(core, zhuyin, EXACT_TOP):
            lost.append((reading, text))
        # Only the last syllable's tone, as most people type Zhuyin; not where the same keys also read
        # as fewer syllables (ㄕㄨㄟˇ is 水): there the engine wants every tone, as the full spelling.
        last_tone = "".join(k for k in reading[:-1] if k not in TONES_ZHUYIN) + reading[-1]
        syllables = sum(reading.count(k) for k in TONES_ZHUYIN)
        if last_tone != reading and lex.fewest.get(letters(reading, False), syllables) >= syllables:
            type_keys(core, zhuyin, last_tone, lambda keys: None)
            if text not in candidates(core, zhuyin, EXACT_TOP):
                lost.append((last_tone, text))
    # Initials, Zhuyin first symbols, nine-key initials digits.
    for text in words:
        reading, bare = lex.pinyin[text]
        syllables, keys = initials_of(reading, True)
        if len(syllables) < 2:
            continue
        for script in "ts" if not quick else "s":
            for k in keys:
                type_keys(core, sessions[script], k, watch(sessions[script], True, "initials (pinyin)"))
        type_keys(core, nine, keypad("".join(s[0] for s in syllables)), watch(nine, True, "initials (nine-key)", spell=keypad))
        type_keys(core, nine, keypad(bare)[:-1], watch(nine, True, "prefix (nine-key)", spell=keypad))
    for text in shard(sorted(lex.zhuyin)):
        reading, _ = lex.zhuyin[text]
        syllables, keys = initials_of(reading, False)
        if len(syllables) >= 2:
            for k in keys:
                type_keys(core, zhuyin, k, watch(zhuyin, False, "initials (zhuyin)"))
    # One-key typos and fuzzy sounds.
    for text in words if not skip_typos else ():
        _, bare = lex.pinyin[text]
        for typo in typos(bare.lower()):
            for script in "s" if quick else "ts":
                type_keys(core, sessions[script], typo, watch(sessions[script], True, "typos (pinyin)"))
    # Next-word associations.
    seeds = set()
    for _, hant, hans in lex.heaviest[:6000]:
        seeds.update((hant, hans))
    for text in lex.spelled:
        if not text.isascii():
            seeds.add(text)
            seeds.update(text[:i] for i in range(1, len(text)))
    for script, session in sessions.items():
        for seed in shard(sorted(seeds)):
            n = core.mpn_predict(session, seed.encode(), 16)
            checker.counts["predictions"] += 1
            for i in range(n):
                prediction = core.mpn_prediction(session, i).decode("utf-8")
                if checker.prediction_volunteers(seed, prediction):
                    checker.report("predictions", seed, prediction)
    return lost, hold


def check_tones(core, base, lex, checker, shard):
    """A marked word is spelled only with its own tones. The letters are the word's here, so
    `candidate_volunteers`, which compares letters, cannot tell."""
    zhuyin = core.mpn_session_create(core.mpn_lexicon_create_from_base(base, len(base), 0))
    pinyin = core.mpn_lexicon_create_from_base(base, len(base), 1)
    scripts = {False: core.mpn_session_create(pinyin), True: core.mpn_session_create(pinyin)}
    for simplified, session in scripts.items():
        core.mpn_set_simplified(session, int(simplified))
    for mode, tones in (("pinyin", TONES_PINYIN), ("zhuyin", TONES_ZHUYIN)):
        for text in shard(sorted(lex.toned[mode])):
            if mode == "pinyin":
                sessions = [s for hans, s in scripts.items() if (text == lex.simplified[text] if hans else text in lex.traditional)]
            else:
                sessions = [zhuyin] if text in lex.zhuyin_texts else []
            own = lex.toned[mode][text]
            wrong = {reading[:at] + tone + reading[at + 1:]
                     for reading in own for at, key in enumerate(reading) if key in tones for tone in tones} - own
            if mode == "zhuyin" and len(text) > 1:
                for reading in own:
                    bare = letters(reading, False)
                    if lex.fewest.get(bare) == 1:
                        wrong |= {bare, bare + reading[-1]}
            for keys in sorted(wrong):
                for session in sessions:
                    checker.counts[f"wrong tones ({mode})"] += 1
                    type_keys(core, session, keys, lambda _: None)
                    if text in candidates(core, session, core.mpn_candidate_count(session)):
                        checker.report(f"wrong tones ({mode})", keys, text)


class KnownCore:
    """Stands in for the engine in `known_answers`: offers 試食 for the keys in `offers` and nothing else."""
    def __init__(self, offers):
        self.offers, self.typed = offers, ""

    def __getattr__(self, name):
        return lambda *_: 1

    def mpn_clear(self, _session):
        self.typed = ""

    def mpn_key(self, _session, key):
        self.typed += chr(key)

    def mpn_candidate_count(self, _session):
        return int(self.typed in self.offers)

    def mpn_candidate(self, _session, _index):
        return "試食".encode()


def known_answers():
    """check_tones on an engine whose mistakes are known. The fourth tone's Zhuyin key is a Pinyin tone digit."""
    lex = types.SimpleNamespace(toned={"pinyin": {"試食": {"shi4shi2"}}, "zhuyin": {"試食": {"g4g6"}}},
                                simplified={"試食": "试食"}, traditional={"試食"}, zhuyin_texts={"試食"}, fewest={"gg": 2})
    wrong = {"pinyin": {f"shi{a}shi2" for a in "1235"} | {f"shi4shi{b}" for b in "1345"},
             "zhuyin": {f"g{a}g6" for a in " 637"} | {f"g4g{b}" for b in " 347"}}
    right = {"shi4shi2", "g4g6", "shishi", "gg6"}
    for offers in (right, right | {"shi4shi3"}, right | {"g3g6"}, right | wrong["pinyin"] | wrong["zhuyin"]):
        checker = Checker(lex, 0)
        check_tones(KnownCore(offers), b"", lex, checker, list)
        for mode, keys in wrong.items():
            kind = f"wrong tones ({mode})"
            found = [k for k, _ in checker.found.get(kind, [])]
            if checker.counts[kind] != len(keys) or sorted(found) != sorted(keys & offers):
                sys.exit(f"check-no-volunteer: {kind} does not find its known answers")


def check_marks(core, base, lex, checker):
    # The engine's own answer for client filtering.
    session = core.mpn_session_create(core.mpn_lexicon_create_from_base(base, len(base), 1))
    for text in sorted(lex.spelled):
        if not core.mpn_text_no_suggest(session, text.encode()):
            checker.report("mpn_text_no_suggest", text, "not marked")
    checker.counts["mpn_text_no_suggest"] += len(lex.spelled)
    # Every [zh] term is a marked word of its own (a whole-word term, =term, is marked `w` and is
    # not looked for inside other text, so it is not counted here).
    terms = [t for t in blocked_terms.sections()["zh"] if not t.startswith("=") and len(t) >= 2]
    for term in terms:
        if term not in lex.spelled:
            checker.report("list terms with rows", term, "no marked row")
    checker.counts["list terms with rows"] += len(terms)


def check_english(core, resources, checker):
    data = (resources / "mimo_en.bin").read_bytes()
    buffer = ctypes.create_string_buffer(data)
    english = core.mpn_english_open(buffer, len(data), 1)
    query = core.mpn_english_query_create()
    listed = blocked_terms.en_words()

    def results(n):
        return [core.mpn_english_text(query, i).decode("utf-8") for i in range(n)]

    def key(word):
        return re.sub("[^a-z]", "", word.lower())

    def volunteered(items, typed, digits=False):
        """Listed words among `items` that `typed` does not spell in full."""
        spelled = lambda w: (keypad(key(w)) if digits else key(w)) == typed.lower()
        return [w for w in items if blocked_terms.en_hit(w) and not spelled(w)]

    for word in sorted(listed):
        if not word.isalpha():
            continue
        for i in range(1, len(word)):
            prefix = word[:i]
            checker.counts["english completions"] += 1
            for w in volunteered(results(core.mpn_english_complete(query, english, prefix.encode(), None, 0)), prefix):
                checker.report("english completions", prefix, w)
            digits = "".join(DIGITS[ord(c) - 97] for c in prefix)
            checker.counts["english nine-key"] += 1
            for w in volunteered(results(core.mpn_english_nine_key(query, english, digits.encode(), None, 0)), digits, True):
                checker.report("english nine-key", digits, w)
        for typo in typos(word):
            checker.counts["english corrections"] += 1
            for w in volunteered(results(core.mpn_english_correct(query, english, typo.encode(), None, 0)), typo):
                checker.report("english corrections", typo, w)
    reader = module("mimo_en_binary", ROOT / "scripts/mimo_en_binary.py").Reader(data)
    heaviest = sorted(range(reader.n), key=lambda r: -reader.weight(r))[:2000]
    pairs = blocked_terms.en_pairs()
    seeds = [reader.spelling(r) for r in heaviest] + sorted(listed) + sorted({l for l, _ in pairs}) + [""]
    for seed in seeds:
        checker.counts["english next words"] += 1
        before = (seed + " ").encode() if seed else None
        offered = results(core.mpn_english_predict(query, english, before, 0))
        for w in volunteered(offered, ""):
            checker.report("english next words", seed, w)
        for w in offered:
            if (blocked_terms.plain_form(seed), blocked_terms.plain_form(w)) in pairs:
                checker.report("english next words", seed, w)
    return buffer


def check_emoji(resources, checker):
    emoji = module("build_emoji_associations", ROOT / "scripts/build-emoji-associations.py")
    table = json.loads((resources / "associations.json").read_text(encoding="utf-8"))
    for lang, entries in table.items():
        for word, entry in entries.items():
            checker.counts["emoji"] += 1
            if emoji.never_offered(lang, word):
                checker.report("emoji", f"{lang} key", word)
            for symbol in entry[0]:
                if emoji.banned(symbol):
                    checker.report("emoji", f"{lang} {word}", " ".join(f"U+{ord(c):04X}" for c in symbol))


def known_row(keys, text):
    return hashlib.sha256(f"{keys}\t{text}".encode()).hexdigest()[:16]


def forked(work, parts):
    """work(0) … work(parts - 1), each in a process of its own. One that fails stops the check."""
    context = multiprocessing.get_context("fork")
    running = []
    for part in range(parts):
        receive, send = context.Pipe(duplex=False)
        process = context.Process(target=lambda part=part, send=send: send.send(work(part)), daemon=True)
        process.start()
        send.close()
        running.append((process, receive))
    for process, receive in running:
        try:
            yield receive.recv()
        except EOFError:
            sys.exit("check-no-volunteer: a worker stopped before it was done")
        process.join()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--resources", default=str(ROOT / ".build/lexicon"))
    parser.add_argument("--lib", help="libmeowpuut_ffi to load; without it the library is built with cargo")
    parser.add_argument("--quick", action="store_true", help="initials and typos in the Simplified session only")
    parser.add_argument("--skip-typos", action="store_true", help="leave out the typos, four keys in five: for every lexicon build")
    parser.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    parser.add_argument("--write-known", action="store_true", help="write the words lost now as the known ones")
    parser.add_argument("--show", type=int, default=5, help="examples shown per kind (counts only with 0)")
    args = parser.parse_args()
    known_answers()
    resources = Path(args.resources)
    lib = args.lib or module("golden", ROOT / "scripts/check-chinese-golden.py").build_library()
    lex = Lexicon(resources)
    checker = Checker(lex, args.show)
    base = (resources / "mimo_base.bin").read_bytes()
    lost = []

    def work(part):
        # Every worker has an engine of its own; the rows read above are shared with it.
        core, own = load_core(lib), Checker(lex, args.show)
        missing = []
        if part < args.jobs:
            missing, _hold = check_chinese(core, base, resources, lex, own, args.quick, args.skip_typos, lambda rows: rows[part::args.jobs])
            check_tones(core, base, lex, own, lambda rows: rows[part::args.jobs])
        else:
            check_marks(core, base, lex, own)
            _hold = check_english(core, resources, own)
            check_emoji(resources, own)
        return own.counts, dict(own.found), missing

    for counts, found, missing in forked(work, args.jobs + 1):
        checker.counts.update(counts)
        for kind, rows in found.items():
            checker.found[kind] += rows
        lost += missing
    print(f"marked words: {len(lex.spelled)} texts ({len(lex.pinyin)} with a Pinyin spelling, {len(lex.zhuyin)} Zhuyin); "
          f"[en] words: {len(blocked_terms.en_words())}")
    failed = False
    for kind in sorted(set(checker.counts) | set(checker.found)):
        found = checker.found.get(kind, [])
        print(f"{kind:24} {checker.counts[kind]:8} checked  {len(found):5} volunteered")
        failed |= bool(found)
        for keys, text in found[:args.show]:
            print(f"    {keys!r} -> {text}")
    print(f"{'typed in full':24} {len(lex.pinyin) + len(lex.zhuyin_texts):8} words    {len(lost):5} not in the first {EXACT_TOP}")
    missing = {known_row(keys, text): (keys, text) for keys, text in lost}
    if args.write_known:
        KNOWN.write_text("".join(f"{row}\n" for row in sorted(missing)), encoding="utf-8")
    known = set(KNOWN.read_text(encoding="utf-8").split())
    added, mended = missing.keys() - known, known - missing.keys()
    print(f"{'':24} {len(added):8} not known  {len(mended):5} known but typed now: take them off {KNOWN.name}")
    for row in sorted(added)[:args.show]:
        print("    {!r} -> {} missing".format(*missing[row]))
    failed |= bool(added or mended)
    print("FAIL" if failed else "PASS: nothing on the list is volunteered; no marked word is newly lost to its full spelling")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
