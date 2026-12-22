// C ABI of the Rust engine (crates/meowpuut-ffi). Drop-in replacement for the
// former C++ Core/MeowpuutCore.h; existing declarations are unchanged.
#ifndef MEOWPUUT_CORE_H
#define MEOWPUUT_CORE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MPNLexicon MPNLexicon;
typedef struct MPNCangjieLexicon MPNCangjieLexicon;
typedef struct MPNSession MPNSession;

// The loader accepts either a MIMO-BIN-1 binary image or a UTF-8 TSV dictionary.
// Sessions retain the loaded lexicon independently.
MPNLexicon *mpn_lexicon_create(const char *data, size_t size);
// Extracts and loads either Pinyin (pinyin != 0) or Zhuyin (pinyin == 0) from a
// MIMO-BASE-1 (mimo_base.bin) container. The engine copies what it reads
// to the heap (about 44 MB for pinyin, 26 MB for zhuyin with the lexicon of
// 2026-11-11), so data may be freed when this returns.
MPNLexicon *mpn_lexicon_create_from_base(const char *data, size_t size, int pinyin);

// Same, but reads the container in place instead of copying it, so the
// lexicon costs file pages (from a mapped file) instead of heap.
//
// Ownership: the engine takes the bytes over on every call. release(context)
// is called exactly once: when mpn_lexicon_destroy has been called and every
// session created from the lexicon has been destroyed (whichever happens
// last, on that thread), or before this function returns NULL on failure.
// Until then data[0..size) must stay valid and unchanged; unmap or free it in
// release. release must be callable from any thread. With a NULL release the
// caller keeps the bytes alive until the lexicon and all its sessions are
// destroyed.
//
// A version 2 file has index sections and nothing large is built on the heap;
// with a version 1 file the hash indexes (about 6 MiB) are built at load.
typedef void (*MPNReleaseFn)(void *context);
MPNLexicon *mpn_lexicon_create_from_base_in_place(const char *data, size_t size, int pinyin,
                                                  MPNReleaseFn release, void *context);
// Attaches the word-pair table (mimo_pairs.bin) to a lexicon, read in place;
// the decoder then scores each word with the word after it and with the start
// and end of the input. Call it before creating sessions. Returns 1 when
// attached, 0 when the bytes are not a pair table for this lexicon (made for
// another word list) or sessions already exist; the lexicon then ranks as
// without a table. Ownership as for mpn_lexicon_create_from_base_in_place:
// release(context) is called exactly once, when the lexicon and all its
// sessions are destroyed, or before this function returns 0.
int mpn_lexicon_attach_pairs(MPNLexicon *lexicon, const char *data, size_t size,
                             MPNReleaseFn release, void *context);
// Stage-2 bridge-trigram and skip-1 table (mimo_trigrams.bin, format MIMO-TRI-1).
// Ownership and attachment preconditions as for mpn_lexicon_attach_pairs.
int mpn_lexicon_attach_trigrams(MPNLexicon *lexicon, const char *data, size_t size,
                                MPNReleaseFn release, void *context);
// Stage-2B INT8 self-normalizing neural reranker (mimo_nlm.bin, format MIMO-NLM-1).
// Ownership and attachment preconditions as for mpn_lexicon_attach_pairs.
int mpn_lexicon_attach_nlm(MPNLexicon *lexicon, const char *data, size_t size,
                           MPNReleaseFn release, void *context);
// Script-aware cross-word association table (mimo_assoc.bin, format MIMO-ASC-1).
// Ownership and attachment preconditions as for mpn_lexicon_attach_pairs.
int mpn_lexicon_attach_assoc(MPNLexicon *lexicon, const char *data, size_t size,
                             MPNReleaseFn release, void *context);
// Weekly / hot-update delta table (`MEOWDLTA-V1`, ~100–300 KB) stacked on top of a
// `MEOWNANO-BASE-1` lexicon. Bytes are parsed immediately and `release` is invoked before return.
int mpn_lexicon_attach_hot_delta(MPNLexicon *lexicon, const char *data, size_t size,
                                 MPNReleaseFn release, void *context);
void mpn_lexicon_destroy(MPNLexicon *lexicon);
// Heap bytes held by the lexicon tables (memory diagnostics); 0 for NULL.
// Bytes read in place are not counted.
size_t mpn_lexicon_heap_bytes(const MPNLexicon *lexicon);
MPNSession *mpn_session_create(const MPNLexicon *lexicon);
// A Pinyin session whose composition keys are ASCII digits 2–9. An apostrophe
// after a digit adds a word boundary and is omitted from commits. NULL for Zhuyin.
MPNSession *mpn_nine_key_session_create(const MPNLexicon *lexicon);

// Clean-room Shuangpin session over a Pinyin lexicon:
// preset 0 = MeowpuutPaw, 1 = NationalStandard, 2 = ClassicO.
// Returns NULL on invalid preset, NULL handle, or Zhuyin lexicon.
MPNSession *mpn_shuangpin_session_create(const MPNLexicon *lexicon, int preset);
// Replaces a Shuangpin session's keymap from an "MPSP1:..." or "key=value" spec.
// Returns 1 on success, 0 on invalid spec or non-Shuangpin session.
int mpn_shuangpin_set_keymap(MPNSession *session, const char *spec);
// Toggles expanded Pinyin syllable preedit (expanded != 0) vs raw 2-key Shuangpin preedit.
void mpn_shuangpin_set_expanded_preedit(MPNSession *session, int expanded);
// Validates a Shuangpin keymap spec ("MPSP1:..." or "key=value"); returns 1 if valid, 0 otherwise.
int mpn_shuangpin_validate_keymap(const char *spec);
// Keycap corner hint (e.g. "zh/eng") for ASCII letter on a Shuangpin session; "" otherwise.
const char *mpn_shuangpin_key_hint(MPNSession *session, int32_t letter);

// Loads a Cangjie / Sucheng table from MIMO-CJ-1 binary or MEOWPUUT-CANGJIE-1 TSV.
MPNCangjieLexicon *mpn_cangjie_lexicon_create(const char *data, size_t size);
void mpn_cangjie_lexicon_destroy(MPNCangjieLexicon *lexicon);
// Creates a Cangjie (mode = 0), Traditional Fixed Sucheng (mode = 1), or Smart Context
// Sucheng (mode = 2) session backed by `table` and optional Pinyin `lexicon` (may be NULL).
MPNSession *mpn_cangjie_session_create(const MPNCangjieLexicon *table, const MPNLexicon *lexicon,
                                      int mode);
// Active decoding mode of a session (returns -1 for NULL).
typedef enum {
    MPN_MODE_PINYIN_26 = 0,
    MPN_MODE_ZHUYIN = 1,
    MPN_MODE_NINE_KEY = 2,
    MPN_MODE_SHUANGPIN = 3,
    MPN_MODE_CANGJIE = 4,
    MPN_MODE_SUCHENG_FIXED = 5,
    MPN_MODE_SUCHENG_SMART = 6
} MPNEngineMode;
int mpn_session_mode(const MPNSession *session);
// Switches Cangjie (0) / Fixed Sucheng (1) / SmartContext Sucheng (2) on a Cangjie session.
// Returns 1 on success, 0 on invalid mode, NULL handle, or non-Cangjie session.
int mpn_cangjie_set_mode(MPNSession *session, int mode);
// Runtime mode switches preserving simplified flag and segment context while clearing
// uncommitted composition state. Each returns 1 on success, 0 on failure.
int mpn_session_switch_phonetic(MPNSession *session);
int mpn_session_switch_nine_key(MPNSession *session);
int mpn_session_switch_shuangpin(MPNSession *session, int preset);
int mpn_session_switch_cangjie(MPNSession *session, const MPNCangjieLexicon *table, int mode);
// Formats primary Cangjie radical + ASCII code hint (e.g. "田戈口一 (wirm)") for the
// first UTF-8 character in `utf8_char` into `out_buf`. Returns bytes written (excluding NUL).
size_t mpn_cangjie_code_hint(const MPNCangjieLexicon *table, const char *utf8_char,
                             char *out_buf, size_t out_cap);
void mpn_session_destroy(MPNSession *session);

// Printable ASCII keys and the same X11 editing keys as the Rime adapter.
// A session is used on one thread. Copy returned strings before the next mutation.
// At the limit, the next valid key preserves the old preedit as a commit and
// begins a new composition; boundary tone marks complete the old reading.
size_t mpn_max_input_bytes(void);

// 1 when text holds a flag (any regional indicator U+1F1E6..U+1F1FF, a U+1F3F4
// tag-sequence flag, or U+1F38C), 0 when it does not, -1 for NULL or non-UTF-8 text.
// Needs no session: keyboards check installed theme text before the engine loads.
int mpn_text_has_flag(const char *text);
int mpn_key(MPNSession *session, int32_t key);
void mpn_set_simplified(MPNSession *session, int simplified);
// One letter key as the host laid it out: centre and size in points, turn in radians (clockwise).
typedef struct MPNKeyCentre { uint8_t letter; float x, y, w, h, rot; } MPNKeyCentre;
// Tells the typo search where the letter keys really are (`letter` is 'a'..'z'; each key's own turn and size
// shape how far a stray touch may reach). Call after each layout resolve. NULL, count 0, or too few letters
// for a letter keyboard restores the standard QWERTY neighbours. Takes effect from the next key.
void mpn_set_key_centres(MPNSession *session, const MPNKeyCentre *keys, size_t count);
void mpn_clear(MPNSession *session);
// Restore a Chinese prefix only while rebuilding the same partial composition.
// NULL/empty clears it. The getter points into the session until its mutation.
void mpn_set_segment_context(MPNSession *session, const char *text);
const char *mpn_segment_context(const MPNSession *session);
void mpn_commit(MPNSession *session);
int mpn_choose(MPNSession *session, size_t index);
const char *mpn_input(const MPNSession *session);
// The uncommitted input as the user would write it, for committing it raw:
// Zhuyin as Bopomofo with ˊ ˇ ˋ ˙ but no ˉ or separator (ㄋㄧˇㄏㄠˇ), Pinyin
// and nine-key as the keys typed. After a partial choose, only the rest.
const char *mpn_input_text(const MPNSession *session);
const char *mpn_preedit(const MPNSession *session);
const char *mpn_committed(const MPNSession *session);
void mpn_clear_commit(MPNSession *session);
size_t mpn_candidate_count(const MPNSession *session);
const char *mpn_candidate(const MPNSession *session, size_t index);
// Raw input bytes consumed when selecting this candidate; 0 for invalid input.
size_t mpn_candidate_consumed(const MPNSession *session, size_t index);
// Provenance describes how a candidate was generated, not its confidence.
// A fully spelled path is an exact reading, but may not be a plausible phrase.
typedef enum {
    MPN_CANDIDATE_UNKNOWN = 0,
    MPN_CANDIDATE_EXACT = 1,
    MPN_CANDIDATE_PATH = 2,
    MPN_CANDIDATE_PARTIAL = 3,
    MPN_CANDIDATE_CORRECTION = 4,
    MPN_CANDIDATE_JAPANESE = 5
} MPNCandidateKind;
typedef enum {
    MPN_SCORE_NONE = 0,
    MPN_SCORE_LEXICON = 1,
    MPN_SCORE_PATH = 2,
    MPN_SCORE_FALLBACK = 3,
    MPN_SCORE_FUZZY_INITIAL = 4
} MPNCandidateScoreKind;
typedef struct {
    uint32_t kind;
    uint32_t score_kind;
    uint64_t consumed_bytes;
    // First raw ASCII input byte retained after selection. This may be a
    // valid next word as well as an unfinished or unrecognised suffix.
    uint64_t remaining_offset_bytes;
    // Generation score before session-context reordering. Interpret only
    // within score_kind; it is not a probability or a calibrated confidence.
    double score;
} MPNCandidateInfo;
// Writes the fields fitting in info_size; returns 0 for invalid arguments.
// The info and string describe the same candidate until the next mutation.
int mpn_candidate_info(const MPNSession *session, size_t index, MPNCandidateInfo *info, size_t info_size);
size_t mpn_page(const MPNSession *session);
// Lexicon-ranked leading Pinyin syllables for the first unlocked digit span of a nine-key session.
size_t mpn_nine_key_syllable_count(const MPNSession *session);
const char *mpn_nine_key_syllable(const MPNSession *session, size_t index);

// Optional Japanese words for mixed pinyin/romaji. Registration and decoding
// are local to the session; a returned string remains valid until the next call.
// Weight 3500 denotes an ambiguous all-kanji pinyin alias: it participates in
// a mixed sentence only when another, higher-confidence Japanese word is present.
// Two-letter readings are rejected except the high-confidence reading "au";
// mixed decoding of that short reading also requires independent evidence.
int mpn_add_japanese_word(MPNSession *session, const char *reading, const char *text, int weight);
// Teaches a word the person chose `uses` times for `reading` (the keys as this
// session takes them: Pinyin letters or Zhuyin keys, without app prefixes), so a
// MeowNano Pinyin or Zhuyin session offers it wherever those syllables come up
// inside a longer input. Kept only when the reading parses into one full syllable
// per character with each character listed under it (2..8 characters, at most
// 2000 words). Returns 1 when kept; 0 for nine-key and non-MeowNano sessions.
// Takes effect from the next key. Pass each settled choice once per session.
int mpn_learn_word(MPNSession *session, const char *reading, const char *text, uint32_t uses);
// Forgets every word taught with mpn_learn_word.
void mpn_clear_learned_words(MPNSession *session);
const char *mpn_mixed_pinyin(MPNSession *session, const char *reading, int simplified);
// A complete leading segment and its ASCII reading length, leaving the suffix untouched.
const char *mpn_mixed_pinyin_prefix(MPNSession *session, const char *reading, int simplified, size_t *consumed);

// Next-word associations for already committed text (trailing Han characters
// are used; anything else yields 0). Output follows mpn_set_simplified. Returns
// the count (at most min(limit, 64)); strings stay valid until the next
// mpn_predict on this session.
size_t mpn_predict(MPNSession *session, const char *context, size_t limit);
const char *mpn_prediction(const MPNSession *session, size_t index);
// Exact full-spelling dictionary lookup against the session's mapped lexicon
// (mimo_base.bin). Strings stay valid until the next mpn_lookup_exact call.
size_t mpn_lookup_exact(MPNSession *session, const char *input, int simplified, size_t limit);
const char *mpn_exact_text(const MPNSession *session, size_t index);
int32_t mpn_exact_weight(const MPNSession *session, size_t index);

// 1 when text is or holds a word the keyboard never volunteers (FLAG_NO_SUGGEST,
// either script; not inside an everyday word that holds it): such a word is offered
// only for its full spelling. Also 1 when text holds a flag (any regional indicator
// U+1F1E6..U+1F1FF, a U+1F3F4 tag-sequence flag, or U+1F38C), which is never offered.
// Filter learned next words with it.
int mpn_text_no_suggest(const MPNSession *session, const char *text);

// Japanese lexicon image (mimo_jp.bin, format MIMO-JP-1) and its lookup. One romaji string or
// ASCII alias gives the words stored for exactly that input (mpn_japanese_lookup);
// mpn_japanese_lookup_ex adds inflected forms, completions and leading segments.
typedef struct MPNJapanese MPNJapanese;
typedef struct MPNJapaneseQuery MPNJapaneseQuery;

enum { MPN_JP_MODE_JAPANESE = 0, MPN_JP_MODE_PINYIN = 1 };
enum { MPN_JP_KIND_READING = 0, MPN_JP_KIND_VARIANT = 1, MPN_JP_KIND_ALIAS_KANA = 2,
       MPN_JP_KIND_ALIAS_KANJI = 3, MPN_JP_KIND_AUTHORED = 4 };
enum { MPN_JP_FLAG_PINYIN_OK = 1, MPN_JP_FLAG_REVIEWED = 2, MPN_JP_FLAG_FORM = 4 };
enum { MPN_JP_REVIEWED_POOL = 1 };
// Flag of a mpn_japanese_lookup_ex result, never stored in an image: the word continues the input.
#define MPN_JP_FLAG_COMPLETION 8u
// options of mpn_japanese_lookup_ex (bit set).
#define MPN_JP_OPTION_FORMS 1u        // inflected forms and particle/copula tails (MPN_JP_FLAG_FORM)
#define MPN_JP_OPTION_COMPLETIONS 2u  // words that continue a half-typed reading; Japanese mode only
#define MPN_JP_OPTION_SEGMENTS 4u     // words for a leading part of the input; Japanese mode only

typedef struct {
    uint32_t kind;
    uint32_t flags;
    int32_t  weight;
    uint32_t word;      // index of the word in the image; equal for the same word under two keys
    uint32_t consumed;  // input bytes the result converts: the input length, less for a segment
} MPNJapaneseInfo;      // 20 bytes; callers built against the 16-byte struct pass info_size 16

// Opens a MIMO-JP-1 image. size must be the length of the whole file.
// copy == 0: the bytes are used in place. They must stay mapped and unchanged until
// mpn_japanese_close has returned: unmap after closing, never before; do not close while a
// lookup on this handle is running; do not rewrite the file in place while it is mapped
// (write a new file and rename it). Nothing is read from the bytes after close; a query
// keeps its own copy of the strings it returns.
// copy != 0: the bytes are copied and may be released at once.
// Returns NULL for NULL, a short buffer, a wrong magic or version, a size other than the file_len
// field, or sections outside the buffer.
MPNJapanese *mpn_japanese_open(const void *data, size_t size, int copy);
void mpn_japanese_close(MPNJapanese *japanese);
size_t mpn_japanese_word_count(const MPNJapanese *japanese);
// First four bytes of the sha256 of the Chinese lexicon the image was compiled with.
uint32_t mpn_japanese_chinese_build(const MPNJapanese *japanese);

// Reviewed rows: one per reviewed reading, sorted by reading (at most 4096, at most 512 with
// MPN_JP_REVIEWED_POOL).
size_t mpn_japanese_reviewed_count(const MPNJapanese *japanese);
// Copies row `index` into the caller's buffers (NUL-terminated). Returns 0 and writes nothing
// when the index is out of range or a buffer is NULL or too small; 97 and 129 bytes are always
// enough. weight and flags may be NULL.
int mpn_japanese_reviewed_get(const MPNJapanese *japanese, size_t index,
                              char *reading, size_t reading_size, char *text, size_t text_size,
                              int32_t *weight, uint32_t *flags);
// Index of the reviewed row with exactly this reading, or -1.
int32_t mpn_japanese_reviewed_find(const MPNJapanese *japanese, const char *reading);
// Registers every MPN_JP_REVIEWED_POOL row with the session through the rule of
// mpn_add_japanese_word. Returns the number accepted.
size_t mpn_session_add_japanese_mixed(MPNSession *session, const MPNJapanese *japanese);

// A query holds the result of one lookup. Use one query on one thread. An MPNJapanese may be shared
// by any number of threads and queries.
MPNJapaneseQuery *mpn_japanese_query_create(void);
void mpn_japanese_query_destroy(MPNJapaneseQuery *query);
// Looks up the whole input (a-z, ' and -, at most 80 bytes; capitals are read as lower case).
// Returns the number of words (at most `limit`); 0 for other input or an unknown mode. Strings
// and info stay valid until the next lookup on this query.
size_t mpn_japanese_lookup(MPNJapaneseQuery *query, const MPNJapanese *japanese,
                           const char *input, int mode, size_t limit);
// mpn_japanese_lookup plus what `options` (MPN_JP_OPTION_*) asks for; options == 0 gives exactly
// what mpn_japanese_lookup gives.
// - FORMS: inflected forms of verbs and adjectives and words followed by up to two particles or
//   copula forms (食べました, 天気ですね), derived at lookup time; MPN_JP_FLAG_FORM, the kind and
//   word of the base posting, weight below it. Pinyin mode: Hepburn input, verbs and adjectives
//   with MPN_JP_FLAG_PINYIN_OK only, no particle or copula.
// - COMPLETIONS: words whose reading continues the input, which may end in half a syllable
//   ("arig"); MPN_JP_FLAG_COMPLETION, weight is the score.
// - SEGMENTS: when the whole input gives no word and no form: the words of the longest leading
//   part (two kana or more) that has some, then the first three of up to two shorter parts. The
//   input may end in half a syllable ("ikimasuk" gives 行きます for "ikimasu").
//   MPNJapaneseInfo.consumed tells how many input bytes each converts; commit the text and keep
//   the rest of the input composing.
// Order: whole-input words and forms as in mpn_japanese_lookup, the best one first; completions
// merged after it by score (word or form weight + 1500 against completion weight). Without a
// whole-input word or form: completions, then segments ("tabe" is 食べる on its way, not a word
// for "ta" with "be" left over).
size_t mpn_japanese_lookup_ex(MPNJapaneseQuery *query, const MPNJapanese *japanese,
                              const char *input, int mode, size_t limit, uint32_t options);
const char *mpn_japanese_text(const MPNJapaneseQuery *query, size_t index);
// Writes the fields fitting in info_size (16 bytes: without consumed); returns 0 for invalid
// arguments.
int mpn_japanese_info(const MPNJapaneseQuery *query, size_t index, MPNJapaneseInfo *info, size_t info_size);
// Hiragana and katakana of the whole input; "" when the input is not a complete romaji string.
const char *mpn_japanese_kana(const MPNJapaneseQuery *query);
const char *mpn_japanese_katakana(const MPNJapaneseQuery *query);

// Japanese next-word table (mimo_jp_next.bin, format MIMO-JN-1): what may follow the text that
// was just committed (ありがとう → ございます, 今日 → は). Opening and ownership as for
// mpn_japanese_open: with copy == 0 the bytes stay mapped and unchanged until
// mpn_japanese_next_close has returned. One MPNJapaneseNext may be shared between threads; use
// one MPNJapaneseNextQuery on one thread.
typedef struct MPNJapaneseNext MPNJapaneseNext;
typedef struct MPNJapaneseNextQuery MPNJapaneseNextQuery;
MPNJapaneseNext *mpn_japanese_next_open(const void *data, size_t size, int copy);
void mpn_japanese_next_close(MPNJapaneseNext *next);
size_t mpn_japanese_next_key_count(const MPNJapaneseNext *next);
MPNJapaneseNextQuery *mpn_japanese_next_query_create(void);
void mpn_japanese_next_query_destroy(MPNJapaneseNextQuery *query);
// Finds up to limit (at most 32) words that may follow context, best first, and returns their
// number. context is the committed pieces, oldest first, separated by U+001F ("ご飯\x1fを");
// only the last two are read: both together, then the last one, then the longest ending of
// the last one that the table lists as an ending (ました of 食べました). Replaces the previous
// result of the query.
size_t mpn_japanese_next_predict(MPNJapaneseNextQuery *query, const MPNJapaneseNext *next,
                                 const char *context, size_t limit);
// Word index of the last prediction ("" when out of range); valid until the next prediction.
const char *mpn_japanese_next_text(const MPNJapaneseNextQuery *query, size_t index);

// English lexicon (mimo_en.bin, format MIMO-EN-1).
// Attaching it to a pinyin lexicon adds English words beyond mimo-latin to pinyin and nine-key
// typing (after Chinese; never a blocked word). Ownership as for mpn_lexicon_attach_pairs; returns
// 1 when attached, 0 for another file, a Zhuyin lexicon, or a lexicon sessions already use.
int mpn_lexicon_attach_english(MPNLexicon *lexicon, const char *data, size_t size,
                               MPNReleaseFn release, void *context);

// The English keyboard: completions, corrections, next words and keypad (nine-key) words.
// copy == 0: the bytes are used in place and must stay mapped and unchanged until
// mpn_english_close has returned; copy != 0: they are copied. NULL for a damaged image.
typedef struct MPNEnglish MPNEnglish;
typedef struct MPNEnglishQuery MPNEnglishQuery;
enum { MPN_ENGLISH_SHIFT = 1, MPN_ENGLISH_CAPS_LOCK = 2 };
enum { MPN_ENGLISH_KIND_EXACT = 1, MPN_ENGLISH_KIND_COMPLETION = 2,
       MPN_ENGLISH_KIND_CORRECTION = 3, MPN_ENGLISH_KIND_PREDICTION = 4,
       MPN_ENGLISH_KIND_LETTERS = 5 };
MPNEnglish *mpn_english_open(const void *data, size_t size, int copy);
void mpn_english_close(MPNEnglish *english);
size_t mpn_english_word_count(const MPNEnglish *english);
// A query holds the result of one call; use it on one thread. An MPNEnglish may be shared.
MPNEnglishQuery *mpn_english_query_create(void);
void mpn_english_query_destroy(MPNEnglishQuery *query);
// `before` is the text before the word (or the cursor), read during the call only; NULL for none.
// It gives the word before (pair scores) and the sentence start. Casing: a typed capital first
// letter or MPN_ENGLISH_SHIFT capitalises (acronyms and words like iPhone keep their spelling),
// two or more typed capitals or MPN_ENGLISH_CAPS_LOCK give capitals; I, proper nouns and
// acronyms are always spelled as listed. Each returns the count (at most 8); strings stay valid
// until the next call on this query. Blocked words are never offered unless typed in full.
size_t mpn_english_complete(MPNEnglishQuery *query, const MPNEnglish *english,
                            const char *prefix, const char *before, uint32_t flags);
// Only for a word not in the lexicon (dont -> don't, teh -> the); 0 for a known word.
size_t mpn_english_correct(MPNEnglishQuery *query, const MPNEnglish *english,
                           const char *word, const char *before, uint32_t flags);
// After a space: the followers of the last word of `before`; sentence starters (capitalised)
// at the start or after . ! ?.
size_t mpn_english_predict(MPNEnglishQuery *query, const MPNEnglish *english,
                           const char *before, uint32_t flags);
// Keypad digits 2-9 (65 -> OK, 4663 -> good, home, gone): the words they spell, then up to three
// longer ones. Capitalised at a sentence start of `before`. When they spell no word that may be
// offered, the first result is the first letter of each key (MPN_ENGLISH_KIND_LETTERS: 7777 ->
// pppp), and a blocked word the keys spell comes after it, never first.
size_t mpn_english_nine_key(MPNEnglishQuery *query, const MPNEnglish *english,
                            const char *digits, const char *before, uint32_t flags);
// 1 when `word` (any casing) is a blocked word of the list: for filtering a platform's own
// spelling suggestions (UITextChecker), which must not offer it either. 0 otherwise.
int mpn_english_is_blocked(const MPNEnglish *english, const char *word);
const char *mpn_english_text(const MPNEnglishQuery *query, size_t index);
int mpn_english_kind(const MPNEnglishQuery *query, size_t index);

#ifdef MEOWPUUT_GLYPH
// ---- Desktop candidate window (mp_cand_*) ----------------------------------
// Cargo feature `glyph`. The state, the keys and the layout of the candidate
// window, one set of rules for macOS and Windows (crates/meowpuut-candidates).
// The platform gives the engine's candidates and a function that measures text,
// passes keys on, reads one layout back and paints it. One handle a window,
// used on one thread; NULL handles are ignored. Points from the body's top-left.
//
// Per key: mp_cand_set_row, mp_cand_layout, mp_cand_cell for each cell. After
// any call that may open the panel: if mp_cand_needs_all, mp_cand_set_all.
typedef struct MPCand MPCand;
// Width in points of `len` bytes of UTF-8, in the candidates' type in its
// heaviest weight (small 0) or the small type of numbers and tabs (small 1).
typedef float (*MPCandMeasure)(void *context, const char *text, size_t len, int32_t small);
enum { MP_CAND_JAPANESE = 1, MP_CAND_SYMBOL = 2, MP_CAND_TYPED = 4 };
typedef struct {
    const char *text;  // UTF-8
    size_t len;
    uint32_t flags;    // MP_CAND_JAPANESE (drawn with the paw) | MP_CAND_SYMBOL | MP_CAND_TYPED (the letters as typed)
    uint32_t consumed; // bytes of the reading it uses; 0: no tones are looked up
} MPCandItem;
typedef struct {
    uint32_t count;    // 5, 7 or 9
    int32_t vertical;  // the closed row runs down
    int32_t zhuyin;    // digits choose with Shift, '-' types
    int32_t plain;     // one row, no panel (a full-screen game)
    float picture;     // width of the picture, 0 for none
    float max_width;   // the widest this display allows (720 at most)
    float height, pad, number_gap, paw, lead, trail, bar;
} MPCandOptions;
typedef struct { float x, y, w, h; } MPCandRect; // w 0: not there
enum {
    MP_CAND_CHANGE_NONE = 0, MP_CAND_CHANGE_OPEN, MP_CAND_CHANGE_CLOSE, MP_CAND_CHANGE_SIFT,
    MP_CAND_CHANGE_SCROLL_DOWN, MP_CAND_CHANGE_SCROLL_UP, MP_CAND_CHANGE_SELECT
};
typedef struct {
    float width, height;
    int32_t open;
    uint32_t change;   // MP_CAND_CHANGE_*: which transition the painter may play
    uint32_t cells, tabs, total;
    float total_right;
    MPCandRect arrow, picture, track, thumb;
} MPCandLayout;
typedef struct {
    const char *text;  // valid until the next call on the handle; shortened when it did not fit
    size_t len;
    uint32_t item, number; // number 0: none
    int32_t selected;
    MPCandRect frame;
    float number_x, text_x, paw_x; // paw_x negative: none
} MPCandCell;
typedef struct {
    uint32_t kind;     // 0 to 3: 全部, 單字, 詞組, 表情; 4: a tone filter
    uint32_t tone;     // 1 to 4
    int32_t active;
    MPCandRect frame;
} MPCandTab;
#define MP_CAND_PASS (-2)
#define MP_CAND_REDRAW (-1)
MPCand *mp_cand_create(MPCandMeasure measure, void *context);
void mp_cand_free(MPCand *window);
void mp_cand_configure(MPCand *window, const MPCandOptions *options);
void mp_cand_set_row(MPCand *window, const MPCandItem *items, size_t count, int32_t more);
// The closed row's candidates first, in its order. `session` (may be NULL) is
// asked which tones each single character has for `reading`, the keys typed.
void mp_cand_set_all(MPCand *window, const MPCandItem *items, size_t count, MPNSession *session, int32_t simplified,
                     const char *reading, size_t reading_len);
int32_t mp_cand_needs_all(MPCand *window);
void mp_cand_reset(MPCand *window); // a word was chosen or the composition ended
// MP_CAND_PASS, MP_CAND_REDRAW, or the item to commit.
int32_t mp_cand_key(MPCand *window, uint32_t keysym, int32_t shift);
int32_t mp_cand_takes(MPCand *window, uint32_t keysym, int32_t shift); // 1 when mp_cand_key would take it; changes nothing
int32_t mp_cand_selected(MPCand *window);
void mp_cand_open(MPCand *window, int32_t open);
void mp_cand_sift(MPCand *window, uint32_t kind, uint32_t tone);
void mp_cand_scroll(MPCand *window, int32_t rows);
void mp_cand_layout(MPCand *window, MPCandLayout *out);
int32_t mp_cand_cell(MPCand *window, uint32_t index, MPCandCell *out);
int32_t mp_cand_tab(MPCand *window, uint32_t index, MPCandTab *out);
// The land over the words: one of the twelve places, w × h opaque BGRA
// pixels, one a point. A wider picture shows more of it, the middle staying. mp_cand_place: where this many characters have led.
typedef struct {
    uint32_t place;
    int32_t dark;
    float hour, time;
    uint32_t act;      // 0 rest, 1 a key, 2 a word chosen, 3 a delete, 4 asleep
    float age;         // seconds since the act began
    float walked;      // points the cats have walked
} MPCandPicture;
uint32_t mp_cand_place(int64_t characters);
void mp_cand_picture(const MPCandPicture *picture, uint32_t w, uint32_t h, uint32_t *out);
// The festival skin of a local day, worn over any other: 0 none, 1 Christmas
// (10 to 27 December), 2 the New Year flight home (28 December to 1 January).
// *of, when not NULL, gets the year the festival is named after (2027 for the
// night of 31 December 2026).
uint32_t mp_cand_festival(int32_t year, uint32_t month, uint32_t day, int32_t *of);

// A skin package (.mpskinb) on the candidate window. It is checked as on a phone
// each time it is opened. The client lays the pictures under its own words; the
// skin is told that a key was pressed, never which. Pixels are premultiplied
// BGRA bytes and stay valid until the next call on the skin. One thread; NULL
// handles are ignored.
typedef struct MPCandSkin MPCandSkin;
typedef struct {       // 0xRRGGBB
    uint32_t paper, paper2, ink, ink_secondary;
    uint32_t pill[2];  // top and bottom, for a skin that draws no pill
    uint32_t pill_text, accent;
    uint32_t contrast_pill; // under white text
} MPCandSkinColors;
typedef struct {
    int32_t dark;
    float hour;        // 0 to 24; the light of a skin may follow it
    uint32_t year, month, day;
    float scale;       // pixels a point
} MPCandSkinLook;
typedef struct {
    uint32_t width, height;
    const uint32_t *pixels;
    int32_t stretches; // 1: a plate drawn smaller than asked; stretch its middle column (kind 2: and row) to any size
} MPCandSkinPicture;
typedef struct {
    MPCandSkinPicture picture;
    float width, height; // points
    float right, top;  // from the row's right edge in to the picture's; from the row's top down to it (negative: above)
    float wait;        // ms until the next picture is due: 0 at once, -1 not before something happens
} MPCandSkinCats;
// client: "macos/<major>.<minor>" or "windows/<major>.<minor>". NULL: refused.
MPCandSkin *mp_cand_skin_open(const uint8_t *package, size_t len, const char *client);
void mp_cand_skin_free(MPCandSkin *skin);
const char *mp_cand_skin_name(MPCandSkin *skin, uint32_t language); // 0 繁中, 1 简中, 2 日, 3 English, 4 the id
void mp_cand_skin_colors(MPCandSkin *skin, int32_t dark, MPCandSkinColors *out);
// For a w × h point box; the picture goes MP_CAND_SKIN_BLEED points past it on
// every side. 1 drawn, 0 left to the client. kind 0: under one row of words; 1:
// under the selected word; 2: under many rows.
#define MP_CAND_SKIN_BLEED 12.0f
int32_t mp_cand_skin_plate(MPCandSkin *skin, uint32_t kind, float w, float h, const MPCandSkinLook *look, MPCandSkinPicture *out);
// act: 0 nothing, 1 a key, 2 a word chosen, 3 a delete. now: milliseconds, never back. 0: the skin has no cats.
int32_t mp_cand_skin_cats(MPCandSkin *skin, uint32_t act, float row, const MPCandSkinLook *look, double now, MPCandSkinCats *out);

// ---- Glyph strip (mp_glyph_strip_*) ----------------------------------------
// Cargo feature `glyph` of meowpuut-ffi (off by default): the PC builds (the
// macOS input method, the Windows TSF DLL) build with --features glyph and
// define MEOWPUUT_GLYPH; the phone libraries do neither.
//
// The 字景 candidate window of the PC (FINAL.md §3): a strip of the app's place,
// 72 pt tall, under the caret. The sun (by night the moon) stands behind the
// selected word and moves with it; the selected word is its reflection, a
// stepped vermilion block the word is cut out of; the two pixel cats walk the
// ridge in front of the sun, a step a key; 3 s after the last key a bird lands
// on the selected word. Expanded (↓) it grows down, the sun's path running to
// the chosen word. Safe drawing: the sky stays, the words are on plain paper
// and the selection is an ink block. MP_GLYPH_STRIP_GAME: one line on paper,
// nothing moves, only the cats' eyes.
//
// The words are the platform's: measure each candidate's number, its text and
// (for a Japanese word) the paw's room (MP_GLYPH_STRIP_PAW_W) in Cubic 11 at
// 12 px, in points, and pass them to mp_glyph_strip_set_cells; read back each
// cell (pens, baseline, colours, halo) with mp_glyph_strip_cell and set the
// words at 12 px × k over the pixels this draws (Rust draws the paw and the ⇧
// marks). The halo: the text again in halo_color at every offset (a, b) × k
// device pixels with 0 < a² + b² ≤ 10. Positions are whole points; k is
// argmin |12k − 14.5 × scale| (mp_glyph_strip_k_for: 100 % → 1, 125–200 % → 2,
// 250 % → 3), the same k for land, cats and frame.
//
// Three layers, bottom to top, then the platform's text: LAND (the picture,
// opaque), OVER (reflection block, light, arrow, frame), CATS (cats, bird).
// mp_glyph_strip_dirty says which changed; draw only those. A letter key
// changes CATS only (the cats' step, in the same frame); call
// mp_glyph_strip_land 0.6 of the time since the key before (60–160 ms) later
// and the LAND follows. For ← → Tab the land with the sun behind each word can
// be drawn ahead (render with frame = i, LAND only) into one long strip, one
// frame a word side by side: the key then only moves contentsRect (Mac) or
// slices that strip into the layered window's bitmap (Windows) and draws the
// small OVER and CATS layers. Measured (examples/render_strip.rs, release,
// 356 × 72 pt): LAND 0.4 ms at k 1 and k 2; OVER < 0.01 ms; CATS 0.02 ms.
//
// Clock: ticks are the caller's, twelve a second while mp_glyph_strip_busy
// (mp_glyph_strip_step); none at rest. The wall clock is handed in. A handle is
// used on one thread; every function tolerates NULL; no input crashes.
// Pixels: MP_GLYPH_STRIP_BGRA_PREMUL (bytes B G R A, premultiplied: a CGImage
// with premultipliedFirst | byteOrder32Little, a 32-bit DIB for
// UpdateLayeredWindow) or MP_GLYPH_STRIP_RGBA (straight). Colours are ARGB.
typedef struct MPGlyphStrip MPGlyphStrip;

#define MP_GLYPH_STRIP_OK 0
#define MP_GLYPH_STRIP_E_NULL (-1)
#define MP_GLYPH_STRIP_E_ARG (-2)
#define MP_GLYPH_STRIP_E_SIZE (-3)
#define MP_GLYPH_STRIP_E_PANIC (-5)

#define MP_GLYPH_STRIP_LAND 1u
#define MP_GLYPH_STRIP_OVER 2u
#define MP_GLYPH_STRIP_CATS 4u
#define MP_GLYPH_STRIP_ALL 7u

#define MP_GLYPH_STRIP_BGRA_PREMUL 0u
#define MP_GLYPH_STRIP_RGBA 1u

#define MP_GLYPH_STRIP_KEY_LETTER 0u
#define MP_GLYPH_STRIP_KEY_DELETE 1u
#define MP_GLYPH_STRIP_KEY_SPACE 2u
#define MP_GLYPH_STRIP_KEY_RETURN 3u
#define MP_GLYPH_STRIP_KEY_OTHER 4u

#define MP_GLYPH_STRIP_ZHUYIN 1u
#define MP_GLYPH_STRIP_GAME 2u

#define MP_GLYPH_STRIP_CELL_SELECTED 1u
#define MP_GLYPH_STRIP_CELL_PAW 2u

#define MP_GLYPH_STRIP_PAW_W 13

// One candidate as measured at 12 px, in points (fractions are rounded up).
typedef struct MPGlyphStripCellIn {
    double number_w;
    double text_w;
    double paw_w;  // MP_GLYPH_STRIP_PAW_W after a Japanese word, else 0
} MPGlyphStripCellIn;

// Where a candidate goes, in points from the strip's top-left (104 bytes).
typedef struct MPGlyphStripCell {
    double x, y, w;            // the cell; y is the middle of its line
    double number_x, text_x;   // pens
    double paw_x;              // the paw Rust draws, or -1
    double baseline;           // × k is a whole device pixel
    double hit_x, hit_y, hit_w, hit_h;  // where a click selects it
    uint32_t number_color, text_color, halo_color;  // ARGB; halo 0 = none
    uint32_t flags;            // MP_GLYPH_STRIP_CELL_*
} MPGlyphStripCell;

typedef struct MPGlyphStripSize {
    double width, height;      // points
    uint32_t k;
    uint32_t pixel_width, pixel_height;
    uint32_t dirty;            // MP_GLYPH_STRIP_LAND | _OVER | _CATS
} MPGlyphStripSize;

uint32_t mp_glyph_strip_k_for(double scale);
MPGlyphStrip *mp_glyph_strip_create(void);
void mp_glyph_strip_free(MPGlyphStrip *strip);
// dark, still (reduced motion), safe (more contrast / less transparency): 0 or 1;
// level 0 輕量 … 3 極致.
int mp_glyph_strip_set_theme(MPGlyphStrip *strip, int dark, int level, int still, int safe);
// The display's scale: sets k and returns it (≥ 1), or an error.
int mp_glyph_strip_set_scale(MPGlyphStrip *strip, double scale);
// A place index (0..11), or -1 to follow the distance (the app's place).
int mp_glyph_strip_set_place(MPGlyphStrip *strip, int32_t place);
// Distance units (8 per committed character). Platforms holding a character count use
// mp_glyph_strip_set_characters, which converts the same way the app and the phones do.
int mp_glyph_strip_set_distance(MPGlyphStrip *strip, int64_t distance);
int mp_glyph_strip_set_characters(MPGlyphStrip *strip, int64_t characters);
// hm = hh * 100 + mm (or -1); now_ms the wall clock.
int mp_glyph_strip_set_clock(MPGlyphStrip *strip, int32_t hm, int64_t now_ms);
// At most 64 are laid out; cells may be NULL only with count 0.
int mp_glyph_strip_set_cells(MPGlyphStrip *strip, const MPGlyphStripCellIn *cells, size_t count);
// flags: MP_GLYPH_STRIP_ZHUYIN | MP_GLYPH_STRIP_GAME; min_width ≤ 0: 240 pt.
int mp_glyph_strip_set_options(MPGlyphStrip *strip, uint32_t flags, double min_width);
int mp_glyph_strip_select(MPGlyphStrip *strip, size_t index);
int mp_glyph_strip_expand(MPGlyphStrip *strip, int expanded);
int mp_glyph_strip_key(MPGlyphStrip *strip, uint32_t key);
// The foot comes down: 1 when the land moved, 0 when not, or an error.
int mp_glyph_strip_land(MPGlyphStrip *strip);
// One tick: the dirty layers (0 for NULL).
uint32_t mp_glyph_strip_step(MPGlyphStrip *strip);
uint32_t mp_glyph_strip_dirty(MPGlyphStrip *strip);
int mp_glyph_strip_busy(const MPGlyphStrip *strip);
int mp_glyph_strip_size(MPGlyphStrip *strip, MPGlyphStripSize *out);
size_t mp_glyph_strip_cell_count(const MPGlyphStrip *strip);
int mp_glyph_strip_cell(const MPGlyphStrip *strip, size_t index, MPGlyphStripCell *out);
// Draws layers (frame -1: as selected; frame i ≥ 0: the land with the sun
// behind word i) over transparent pixels into the caller's buffer; writes the
// strip's pixel_width × pixel_height at its top-left. _E_SIZE if it is smaller.
// Marks the layers drawn (a frame ≥ 0 is not the land).
int mp_glyph_strip_render(MPGlyphStrip *strip, uint32_t layers, int32_t frame, uint32_t format,
                          uint8_t *pixels, size_t stride, uint32_t width, uint32_t height);
// As render, into a buffer the strip keeps (pixel_width × 4 bytes a row),
// valid until the next call on the strip; NULL and *len 0 on error.
const uint8_t *mp_glyph_strip_pixels(MPGlyphStrip *strip, uint32_t layers, int32_t frame,
                                     uint32_t format, size_t *len);

// The journey's place for a count of committed characters (8 distance units a
// character; negative counts as 0): a place index 0-11, as
// mp_glyph_strip_set_place takes; 255 if it cannot be worked out. For the
// ledger's batched flush (mp_pets_reach_place), never per key: it works the
// road out from its start.
uint32_t mp_glyph_place_of_characters(int64_t characters);
#endif // MEOWPUUT_GLYPH

#ifdef MEOWPUUT_LEXICON_ZSTD
// Android only (cargo feature `lexicon-zstd`): decodes the zstd frame at
// [offset, offset + length) of in_fd (read with pread) into out_fd from its
// current position. Neither descriptor is closed. Returns 1 on success, 0 on a
// bad argument, I/O error, corrupt frame, checksum mismatch or a window over 8 MiB.
int mp_lexicon_zstd_decode_fd(int in_fd, int64_t offset, int64_t length, int out_fd);
#endif // MEOWPUUT_LEXICON_ZSTD

#ifdef MEOWPUUT_SKIN
// ---------------------------------------------------------------------------
// Custom skins (cargo feature `skin` of meowpuut-ffi; plans/custom-skins.md).
// For the Android app and IME and the iOS containing app only: never link
// these into a keyboard extension (the iOS keyboard verifies installed skins
// with CryptoKit, crates/meowpuut-skin/SEAL.md).
//
// Two package kinds, both signed by a root-certified `skin` subkey:
//   .mpskin   recipient: encrypted for one request on one device; redeemed
//             with mps_skin_redeem (Android only: iOS has no redemption).
//   .mpskinb  bundled: plaintext, not device-bound, shipped inside an app
//             update; installed with mps_skin_install_bundled (iOS, Android).
// Feeding one kind to the other's entry point fails with MPS_E_KIND.
//
// Every int32_t function returns MPS_OK (0) or one of the MPS_E_* codes below
// (text: mps_skin_error). JSON results are NUL-terminated UTF-8 written into
// the caller's buffer; MPS_RESULT_CAP bytes are always enough. On an error the
// buffer receives {"detail":"…","error":<code>} when it fits. Nothing is
// installed when an error (MPS_E_BUFFER included) is returned.
//
// Trust follows the build: with the cargo feature `skin-test-keys` (Debug and
// Lab builds only) the published test root and `test-` kids are accepted;
// without it every `test-` kid is refused (MPS_E_TEST_KEY).
// mps_skin_accepts_test_keys() says which; a Release build must see 0.
//
// state_json is the device's monotonic state kept by the platform (Android:
// a Keystore AES-GCM encrypted private file); NULL or "" for a new device:
//   {"highest":{"<id>":<rev>},"revoked":{"kid":[],"serial":[],"skin":[]},"seq":<n>,"v":1}
// Store the "state" a call returns; never lower or drop entries.
//
// Secrets passed in (request_secrets) are copied and wiped inside; wipe the
// caller's own copies right after the call.
enum {
    MPS_OK = 0,
    MPS_E_TOO_LARGE = 1,          // an input is over its size limit
    MPS_E_MALFORMED = 2,          // container or seal structure broken
    MPS_E_HEADER = 3,             // header JSON invalid or not canonical
    MPS_E_CERTIFICATE = 4,        // subkey certificate invalid or from an unknown root
    MPS_E_KEY_USE = 5,            // subkey not certified for skins
    MPS_E_TEST_KEY = 6,           // a test- kid in a build without test keys
    MPS_E_REVOKED = 7,            // subkey, skin revision or serial revoked
    MPS_E_SIGNATURE = 8,          // header signature does not verify (strict)
    MPS_E_PAYLOAD = 9,            // ciphertext length or hash differs from the header
    MPS_E_NOT_FOR_THIS_DEVICE = 10, // issued for another request
    MPS_E_KEY_AGREEMENT = 11,     // small-order key
    MPS_E_DECRYPT = 12,           // the code does not match the package
    MPS_E_ARCHIVE = 13,           // MPAR archive or file name invalid
    MPS_E_MANIFEST = 14,          // manifest failed validation
    MPS_E_IMAGE = 15,             // an image failed validation
    MPS_E_SOUND = 16,             // a sound failed validation
    MPS_E_FILES = 17,             // rewritten files differ from the signed list
    MPS_E_DOWNGRADE = 18,         // older than the highest revision seen
    MPS_E_TOO_MANY_SKINS = 19,    // 64 skins installed already
    MPS_E_CLIENT = 20,            // not made for this platform or needs a newer client
    MPS_E_STATE = 21,             // state_json invalid
    MPS_E_STORAGE = 22,           // reading or writing the skins folder failed
    MPS_E_NOT_INSTALLED = 23,     // no such installed skin
    MPS_E_TAMPERED = 24,          // installed files differ from the seal
    MPS_E_BINDING = 25,           // installed skin belongs to another device
    MPS_E_ARGUMENT = 26,          // NULL, not UTF-8 or malformed argument
    MPS_E_BUFFER = 27,            // output buffer too small; nothing changed
    MPS_E_REVOCATION = 28,        // revocation file invalid or not root-signed
    MPS_E_INTERNAL = 29,
    MPS_E_REQUEST_ID = 30,
    MPS_E_RANDOM = 31,            // the system random source failed
    MPS_E_KIND = 32               // the package is of the other kind (bundled vs recipient)
};
#define MPS_RESULT_CAP (256 * 1024)

// Largest .mpskin or .mpskinb: check the file size (or bound the content:// read loop)
// before reading it, and refuse a larger file without reading it.
size_t  mps_skin_max_package_len(void);
// 1 in a Debug/Lab build (test keys accepted), 0 in a release build.
int32_t mps_skin_accepts_test_keys(void);
// 1 when this build trusts any skin signing root, 0 when no root is configured.
int32_t mps_skin_has_trusted_roots(void);

// A new X25519 request key pair, one per "ask the developer for a skin".
// Keep the secret wrapped by the Keystore; keep the public key for
// mps_skin_verify_installed. 32 bytes each.
int32_t mps_request_key_generate(uint8_t secret_out[32], uint8_t public_out[32]);
int32_t mps_request_public_key(const uint8_t secret[32], uint8_t public_out[32]);
// The redemption ID to send to the developer ("MPR2-XXXX-…", 74 characters).
// Returns its length, or 0 for a NULL key or a buffer under 75 bytes.
size_t  mps_redemption_id(const uint8_t public_key[32], char *out, size_t cap);

// Verifies, decrypts, validates, rewrites and installs a .mpskin into
// <skins_dir>/<id>/<rev>/ (atomic rename; idempotent for the same package).
// request_secrets: secret_count keys of 32 bytes (this device's open requests).
// client: "android/<major>.<minor>" (checked against the header's minClient).
// result_json: {"base","dir","id","kind":"recipient","names":{…},"rev",
//               "skin":"<id>@<rev>","state":{…new state…},"warnings":[…]}
int32_t mps_skin_redeem(const uint8_t *package, size_t package_len,
                        const uint8_t *request_secrets, size_t secret_count,
                        const char *state_json, const char *skins_dir, const char *client,
                        char *result_json, size_t cap);
// Verifies, validates, rewrites and installs a bundled .mpskinb read from the
// app bundle into <skins_dir>/<id>/<rev>/ (files + seal.bin, no binding.bin;
// atomic rename; idempotent: call it for every bundled package after each app
// update, and ignore MPS_E_DOWNGRADE when the device already has a newer rev).
// Same checks as mps_skin_redeem minus the request keys: certificate, kind,
// strict signature, revocations (kid, id@rev, serial), minClient, highest
// revision, payload hash, validator, rewrite == signed files.
// client: "ios/<major>.<minor>" or "android/<major>.<minor>".
// result_json: as mps_skin_redeem, with "kind":"bundled".
int32_t mps_skin_install_bundled(const uint8_t *package, size_t package_len,
                                 const char *state_json, const char *skins_dir, const char *client,
                                 char *result_json, size_t cap);
// Verify-on-load: call before reading any image or sound of the skin named by
// the customSkin setting ("<id>@<rev>", re-parsed here). Checks the seal,
// revocations, highest revision, every file's length and SHA-256, extra files
// and, for a recipient skin, binding.bin and the device binding (a bundled
// skin is not device-bound). request_publics: this device's request public
// keys (public_count × 32 bytes); NULL skips only the binding check, a
// non-NULL pointer with count 0 means the device has none (the check fails).
// result_json: {"base","dir","id","kind":"recipient"|"bundled","names":{…},"rev","skin"}
int32_t mps_skin_verify_installed(const char *skins_dir, const char *custom_skin,
                                  const char *state_json,
                                  const uint8_t *request_publics, size_t public_count,
                                  char *result_json, size_t cap);
// Every installed skin, each verified as above:
// {"skins":[{…as verify…,"ok":true} | {"error":<code>,"ok":false,"skin":"<id>@<rev>"}]}
int32_t mps_skin_list_installed(const char *skins_dir, const char *state_json,
                                const uint8_t *request_publics, size_t public_count,
                                char *result_json, size_t cap);
// Removes <skins_dir>/<id>/<rev>/. The state keeps the highest revision.
int32_t mps_skin_remove(const char *skins_dir, const char *custom_skin);
// Merges a root-signed .mprevoke (union, never removes): {"added":<n>,"state":{…}}.
int32_t mps_revocation_merge(const uint8_t *file, size_t len, const char *state_json,
                             char *out_json, size_t cap);
// Static English text of a code ("" for MPS_OK).
const char *mps_skin_error(int32_t code);

// ---------------------------------------------------------------------------
// Open UGC Theme Studio (Schema 2: .mptheme packages & MPT2-... share codes).
// Strictly isolated from signed developer skins (.mpskin / .mpskinb): any user
// can author, export, share, and import themes without a signing key. Every
// theme passes schema/range/layout-safety validation and PNG/WAV sanitization.
// ---------------------------------------------------------------------------

// Largest .mptheme package byte length the platform layer may read.
size_t  mps_theme_max_package_len(void);
// Generates a canonical starter Schema 2 theme.json for `id` and display `name`.
int32_t mps_theme_default_json(const char *id, const char *name, char *out_json, size_t cap);
// Validates a parameter-only theme.json: {"theme":{…},"warnings":[…]}.
int32_t mps_theme_validate_json(const char *theme_json, char *out_json, size_t cap);
// Encodes a parameter-only theme.json (zero binary assets) into an MPT2-... share code.
int32_t mps_theme_encode_code(const char *theme_json, char *out_code, size_t cap);
// Encodes a parameter-only theme.json into a zero-text, zero-media @meow 2.1 declarative script.
int32_t mps_theme_export_script(const char *theme_json, char *out_script, size_t cap);
// Decodes and validates an MPT2-... share code or @meow 2.1 script: {"theme":{…},"warnings":[…]}.
int32_t mps_theme_decode_code(const char *code, char *out_json, size_t cap);
// Unpacks, sanitizes, and atomically installs an .mptheme package into <themes_dir>/<id>/.
int32_t mps_theme_install_package(const uint8_t *package, size_t package_len,
                                  const char *themes_dir, char *result_json, size_t cap);
// Decodes and atomically installs an MPT2-... share code into <themes_dir>/<id>/.
int32_t mps_theme_install_code(const char *code, const char *themes_dir,
                               char *result_json, size_t cap);
// Sanitizes and atomically installs a staged folder (theme.json + optional PNG/WAV)
// into <themes_dir>/<id>/.
int32_t mps_theme_install_dir(const char *stage_dir, const char *themes_dir,
                              char *result_json, size_t cap);
// Exports a verified installed UGC theme as a shareable .mptheme package.
// Always writes the package length to *out_len_out; returns MPS_E_BUFFER if out is NULL
// or cap < *out_len_out.
int32_t mps_theme_export_installed(const char *themes_dir, const char *theme_id,
                                   uint8_t *out, size_t cap, size_t *out_len_out);
// Verifies <themes_dir>/<theme_id>/ against integrity.json and returns canonical metadata + theme.
int32_t mps_theme_verify_installed(const char *themes_dir, const char *theme_id,
                                   char *result_json, size_t cap);
// Lists all installed UGC themes under themes_dir: {"themes":[...]}.
int32_t mps_theme_list_installed(const char *themes_dir, char *result_json, size_t cap);
// Removes <themes_dir>/<theme_id>/.
int32_t mps_theme_remove(const char *themes_dir, const char *theme_id);
// Writes the official external-AI Theme Schema v2.1 design prompt template into out_text.
int32_t mps_theme_ai_prompt(char *out_text, size_t cap);
// Extracts, safety-checks, and installs an external-AI-generated JSON theme (handles ```json fences).
int32_t mps_theme_import_ai_text(const char *raw_text, const char *themes_dir,
                                 char *result_json, size_t cap);
// Validates and inspects an .mptheme package WITHOUT installing (for photo-safety confirmation).
int32_t mps_theme_inspect_package(const uint8_t *package, size_t package_len,
                                  char *result_json, size_t cap);
// Installs an .mptheme package while stripping any external surface.background photo.
int32_t mps_theme_install_package_no_bg(const uint8_t *package, size_t package_len,
                                        const char *themes_dir, char *result_json, size_t cap);

// --- Share safety (CONTENT_SAFETY.md §5.3, §7.1) ---------------------------
// Every mpl_share_* / mpl_blocklist_* function returns one MPL_SHARE_* code.
// Codes 1-6 have zh-TW texts for the MAIN APP only (mpl_share_title /
// mpl_share_description); extensions never draw them and silently fall back
// to the built-in safe theme. Never show English errors, HTTP codes or JSON.
#define MPL_SHARE_OK                  0
#define MPL_SHARE_POLICY_REFUSED      1  // share_policy_refused
#define MPL_SHARE_REVOKED             2  // share_revoked (HTTP 410)
#define MPL_SHARE_BLOCKED             3  // share_blocked / E-SAF-007
#define MPL_SHARE_QUARANTINED         4  // share_quarantined (HTTP 423)
#define MPL_SHARE_BAD_SIGNATURE       5  // bad_share_signature / E-PKG-003
#define MPL_SHARE_REPORT_OK           6  // report_ok
#define MPL_SHARE_BLOCKLIST_INVALID   7  // snapshot malformed or not signed
#define MPL_SHARE_BLOCKLIST_DOWNGRADE 8  // snapshot seq older than installed
#define MPL_SHARE_ARGUMENT            9  // NULL, wrong length, not UTF-8
// Keys are concatenated 33-byte records: key_id (1) || Ed25519 public key (32).
#define MPL_SHARE_KEY_RECORD 33

// Static NUL-terminated zh-TW strings; "" for codes never shown to users.
const char *mpl_share_title(int32_t status);
const char *mpl_share_description(int32_t status);
// Checks one work against the installed blocklist.bin, allocation-free
// (O(log N)). share_id (NUL-terminated "shr_" + 16 base32hex), content_hash
// and struct_hash (32 bytes) are each optional (NULL). An empty bin blocks
// nothing. Returns MPL_SHARE_OK, _BLOCKED, _BLOCKLIST_INVALID or _ARGUMENT.
int32_t mpl_blocklist_check(const uint8_t *bin, size_t len, const char *share_id,
                            const uint8_t *content_hash, const uint8_t *struct_hash);
// Main app, after GET /api/safety/blocklist: verifies the snapshot's Ed25519
// signature and that its seq is not older than current (empty when none).
// MPL_SHARE_OK: write incoming atomically as blocklist.bin (*seq_out = seq).
int32_t mpl_blocklist_apply(const uint8_t *current, size_t current_len,
                            const uint8_t *incoming, size_t incoming_len,
                            const uint8_t *keys, size_t keys_len, uint64_t *seq_out);
#endif // MEOWPUUT_SKIN

#ifdef MEOWPUUT_THEME_RENDER
// Cargo feature theme-render. Colours are opaque 0x00RRGGBB, or UINT32_MAX
// for an absent zone fill. Missing dark stops and fills use the light values.
typedef struct {
    uint32_t gradient_mode; // 0 none, 1 horizontal, 2 vertical, 3 diagonal, 4 radial
    uint32_t zone_rule;     // 0 none, 1 checkerboard, 2 splitHands, 3 homeRow,
                           // 4 vowels, 5 columnStripe, 6 outerFrame
    uint32_t hand_drawn;    // 0 none, 1 pencilDouble, 2 inkBleed, 3 stitchStamp
    uint32_t light_count;
    uint32_t dark_count;
    uint32_t light_stops[4];
    uint32_t dark_stops[4];
    uint32_t light_zone_fill;
    uint32_t dark_zone_fill;
    double gradient_strength; // -1 uses the theme default (0.65)
    double jitter_angle;
    double jitter_radius;
} MPThemeSpatialStyle;

typedef struct {
    const uint8_t *id;
    size_t id_len;
    double norm_x;
    double norm_y;
    uint32_t row;
    uint32_t col;
    uint32_t base_fill;
    uint32_t base_text;
    uint8_t is_character;
} MPThemeSpatialKey;

typedef struct {
    uint32_t fill;
    uint32_t text;
    double jitter_degrees;
    double radius_delta;
    uint32_t hand_drawn;
} MPThemeSpatialResult;

// Compute once per layout, resolved theme or appearance change. Pass NULL for
// style when there is no spatial block. Keys and out must each hold len entries
// and must not overlap. Returns 0 on success, -1 on invalid input (out untouched).
int32_t mp_theme_resolve_spatial(const MPThemeSpatialStyle *style, uint8_t dark,
                                const MPThemeSpatialKey *keys, size_t len,
                                MPThemeSpatialResult *out);
#endif // MEOWPUUT_THEME_RENDER

#ifdef MEOWPUUT_SCRIPT
// Main apps only (cargo feature script). Input lengths are UTF-8 bytes.
// Pass NULL/0 for absent params. The result is owned, UTF-8 and NUL-terminated.
// Import errors are JSON documents. NULL signals an ABI or internal failure.
// Call mpl_free_json once. Diagnostic ranges are one-based and end-exclusive.
// "shaders" lists each @meow 8.0 deckShader/capShader lowered to "msl", "agsl"
// and "glsl" (GLSL ES 3.00) for MDL1 SHADER_DEF (meowpuut_script::shade).
char *mpl_import_theme(const uint8_t *src, size_t len,
                       const uint8_t *params_json, size_t params_len);
char *mpl_rebind_theme_meow8(const uint8_t *theme_json, size_t json_len,
                             const uint8_t *base_src, size_t base_len);
// mpl_rebind_theme_meow8 with the theme's media written into the source (surface motionBg / spaceMark /
// leftEnd / rightEnd lines; theme.json decides which there are). media_json:
// {"<file>": {"sha256": "<64 hex>", "px": [w, h]}} for every file theme.json's assets name (the file's SHA-256,
// its pixel size; a motionBg's frame). Returns JSON: {"ok":true,"source":"...","redrawn":[{path,kind,why}]},
// {"ok":false,"media":{"path","why"}} (a file not given / malformed), or {"ok":false} (where
// mpl_rebind_theme_meow8 returns NULL). NULL: bad pointer/length or internal failure. Free with mpl_free_json.
char *mpl_rebind_theme_meow8_media(const uint8_t *theme_json, size_t json_len,
                                   const uint8_t *base_src, size_t base_len,
                                   const uint8_t *media_json, size_t media_len);
void mpl_free_json(char *result);
// Share codes (MEOWPUUT_SKIN codes above). MplShareInfo strings are
// NUL-terminated; struct_hash is zero when has_struct_hash is 0.
typedef struct {
    uint8_t key_id;
    uint8_t has_struct_hash;
    char share_id[21];
    uint64_t issued_at;
    uint8_t content_hash[32];
    uint8_t struct_hash[32];
    char host[256];
} MplShareInfo;
// Verifies a pasted MPTS1- code: structure, signature (keys), content and
// structure hashes, then the installed blocklist (NULL/0 when none). Returns
// MPL_SHARE_OK, _BLOCKED, _BAD_SIGNATURE, _BLOCKLIST_INVALID or _ARGUMENT.
// info (nullable) is filled once the signature verified; on MPL_SHARE_OK a
// non-null source_out receives the canonical source (free with mpl_free_json).
int32_t mpl_share_verify(const uint8_t *code, size_t code_len,
                         const uint8_t *keys, size_t keys_len,
                         const uint8_t *bin, size_t bin_len,
                         MplShareInfo *info, char **source_out);
// Share hashes of a local text-only script, for mpl_blocklist_check on an
// installed work. content_out: 32 bytes (required); struct_out: 32 bytes
// (nullable); *has_struct_out = 0 for palette-only or legacy scripts.
int32_t mpl_share_hashes(const uint8_t *src, size_t len, uint8_t *content_out,
                         uint8_t *struct_out, uint8_t *has_struct_out);
#endif // MEOWPUUT_SCRIPT

#if defined(MEOWPUUT_SCRIPT) || defined(MEOWPUUT_SCRIPT_VM) || defined(MEOWPUUT_KDL)
// ---------------------------------------------------------------------------
// Local images (G-09, LANGUAGE.md §9.5, CANVAS.md §8.11). The host decodes a
// picked file with its hardware decoder (long side <= 2048 px), hands sRGB
// straight-alpha RGBA8 to mpl_vm_image_encode once, stores the PNG it returns
// as assets/<hex sha256>.png, and afterwards binds only (w, h) per slot. Pixels
// never enter Core again and no call returns texel data.
// ---------------------------------------------------------------------------
typedef struct MPLVmImageRef {
    uint8_t kind;        // 0 img: (id = pixel id, see mpl_vm_image_encode), 1 builtin: (id = NUL-padded name)
    uint8_t reserved[3];
    uint8_t id[32];
} MPLVmImageRef;

typedef struct MPLVmImage {
    uint16_t w;          // {0, 0} = missing/skipped: grey placeholder, asset.width/height == 0
    uint16_t h;
} MPLVmImage;

// Encoder: RGBA8 (w*h*4 bytes, top-down rows) -> deflate-compressed PNG with only
// IHDR/IDAT/IEND (no metadata by construction); sha256_out = the img: id =
// SHA-256("MEWIMG1\0" || w:u16le || h:u16le || rgba8), over pixels only (the PNG
// bytes are not canonical). w or h of 0 or > 2048 -> -2 (MPL_VM_E_ARG). *out_len
// always receives the PNG length; -6 (MPL_VM_E_BUFFER, nothing copied) when cap is
// smaller, so cap = 0 sizes the buffer (the second call encodes again).
int32_t mpl_vm_image_encode(const uint8_t *rgba8, uint32_t w, uint32_t h,
                            uint8_t *png_out, size_t cap, size_t *out_len,
                            uint8_t sha256_out[32]);
#endif // MEOWPUUT_SCRIPT || MEOWPUUT_SCRIPT_VM || MEOWPUUT_KDL

#if defined(MEOWPUUT_SCRIPT) || defined(MEOWPUUT_SCRIPT_VM)
// ---------------------------------------------------------------------------
// Deterministic Mew `MBC1` register VM (cargo feature `script` or `script-vm`).
// Single-threaded handle; NULL pointers are rejected cleanly; panics never cross FFI.
// Threading: every function taking `MPLVm*` (const or not) runs on the thread that
// steps that VM. `mpl_vm_synth_pcm` and `mpl_vm_pad_at` take no VM and are
// thread-free; an `MPLVmRouter` belongs to one thread at a time; an `MPLVmMixer`
// belongs to the audio render thread.
// Caps: `caps_mask` bits outside the host profile are ignored (the grant is
// caps_mask & profile, applied by Core's verifier); hosts pass UINT32_MAX.
// ---------------------------------------------------------------------------
typedef struct MPLVm MPLVm;

enum {
    MPL_VM_OK = 0,
    MPL_VM_OUT_OF_FUEL = 1,
    MPL_VM_E_NULL = -1,
    MPL_VM_E_ARG = -2,
    MPL_VM_E_VERIFY = -3, // MBC1 (or MOF1 in mp_outfit_decode) failed to decode or verify
    MPL_VM_E_HOST_ABI = -4,
    MPL_VM_E_SAVE = -5,
    MPL_VM_E_BUFFER = -6,
    MPL_VM_E_TRAP = -7,
    MPL_VM_E_COMPILE_UNAVAILABLE = -8,
    MPL_VM_E_PANIC = -9,
    MPL_VM_E_COMPILE = -10, // @meow 8.0 source rejected by parse/check/bound/compile (see diagnostics JSON when available)
    MPL_VM_E_IMAGE_BUDGET = -11, // bound images need more than the host's image_bytes (app: E-AST-004 at import)
    MPL_VM_E_BAKE = -12,      // mpl_garment_bake: E-BAKE-001..005, see MPLGarment
    MPL_VM_E_BODIES = -13,    // mpl_garment_bake: body packs not MGB1 of the version the baker reads, or a cat missing
    MPL_VM_E_CANCELLED = -14  // mpl_garment_bake: the progress callback returned nonzero
};

// An MBC1 module is never larger; an output buffer of this size always fits.
#define MPL_VM_MBC_MAX_BYTES 65536u
// An MSB1 save blob is never larger (72 + 256 * 8 + 32, LANGUAGE.md §16.5a).
#define MPL_VM_MSB1_MAX_BYTES 2152u

typedef struct MPLVmLimits {
    uint32_t struct_size; // sizeof(MPLVmLimits)
    uint32_t fuel_start;  // 0 = host default (100000)
    uint32_t fuel_tick;   // 0 = host default (40000)
    uint32_t fuel_event;  // 0 = host default (8000)
    uint32_t fuel_view;   // 0 = host default (80000 on keyboard.canvas)
    uint32_t draw_ops;    // 0 = host default (1024 on keyboard.canvas)
    uint32_t area_units;  // 0 = host default (1024 on keyboard.canvas)
    uint32_t glyphs;      // 0 = host default (256 on keyboard.canvas)
    // Appended tail field. mpl_vm_create accepts both sizes: struct_size 32 (no features) or 36.
    uint32_t features;    // MPL_VM_FEATURE_* bits the host supports (G-6 lens will take bit 1)
} MPLVmLimits;
// MPLVmLimits.features bit 0: the host plays haptic.level bytes. Without it the VM never puts
// a bit-6 byte in MPLVmStepOut.haptic (a pre-G-8 host would read it as a tap).
#define MPL_VM_FEATURE_HAPTIC_LEVEL 1u

typedef struct MPLVmPadState {
    uint8_t down;
    uint8_t reserved[3];
    uint32_t held_ticks;
} MPLVmPadState;

typedef struct MPLVmTouchState {
    uint8_t down;
    uint8_t reserved[7];
    double x;
    double y;
} MPLVmTouchState;

typedef struct MPLVmTouchGestures {
    double delta_x[4]; // delta X of fingers 0..3 (quantized to 1 logical unit); finger 4 = MPLVmEnv.delta4
    double delta_y[4]; // delta Y of fingers 0..3 (quantized to 1 logical unit)
    double pinch;      // 0.25..4.0 (quantized to 1/64; 1.0 when < 2 fingers)
    double rotate;     // -pi..pi clockwise rad (quantized to pi/64; 0.0 when < 2 fingers)
    uint8_t swipe;     // 0 none, 1 left, 2 right, 3 up, 4 down
    uint8_t reserved[7];
} MPLVmTouchGestures;

typedef struct MPLVmEnv {
    uint32_t struct_size; // sizeof(MPLVmEnv)
    uint8_t scheme;       // 0 light, 1 dark
    uint8_t reduce_motion;
    uint8_t low_power;
    uint8_t locale;       // 0 zh, 1 en, 2 ja
    double box_w;
    double box_h;
    double rate;
    uint8_t clock_hour;
    uint8_t clock_minute;
    uint8_t date_month;
    uint8_t date_day;
    uint16_t date_year;
    uint16_t date_day_of_year;
    uint8_t date_weekday;
    uint8_t battery_charging;
    uint8_t pad_layout;   // 0 none, 1 one, 2 two, 3 keys
    uint8_t kit_font;     // 0..4
    double battery_level; // 0..1 (quantized to 5%)
    uint8_t session_state;
    uint8_t session_kind;
    uint16_t session_step;
    uint16_t session_steps;
    uint16_t session_minutes;
    double session_started_at;
    double session_ends_at;
    uint32_t kit_rgba[14]; // straight-alpha sRGB8 0xRRGGBBAA for KIT_TOKENS[0..14]
    double kit_radius;
    double kit_stroke;
    uint8_t sync_pads;     // 1 = overwrite pad state table with pads[]
    uint8_t sync_touches;  // 1 = overwrite touch state table with touches[]
    uint8_t sync_gestures; // 1 = overwrite multi-touch gesture snapshot with gestures
    uint8_t reserved[5];
    MPLVmPadState pads[26];
    MPLVmTouchState touches[4]; // fingers 0..3; finger 4 = touch4 in the tail below
    MPLVmTouchGestures gestures;
    // G-18: opt-in device motion (CANVAS.md §7.5, LANGUAGE.md §16.5).
    int8_t gravity_q[3];      // 1/16 g quantized gravity (-16..=16 per axis)
    uint8_t motion_on;        // 0 when user toggle off (vectors forced to 0)
    uint8_t motion_reserved[4];
    // CANVAS-LIMITS G-9: 5th finger and pressure. A host built before this tail passes
    // struct_size == MPL_VM_ENV_SIZE_V1 (offsetof(MPLVmEnv, touch4) == 560) and gets 4 fingers and
    // no pressure (touch.hasForce false, a held finger reads touch.force == 1); Core never reads
    // past the struct_size the host announces. Any other struct_size is MPL_VM_E_ARG.
    // Pressure is honoured on keyboard.canvas only (other hosts clear it), and the HOST decides
    // has_force, because both platforms report a plausible-looking pressure on screens with no
    // sensor: iOS: UITouch.maximumPossibleForce > 0 (traitCollection.forceTouchCapability ==
    // .available) and force / maximumPossibleForce; Apple Pencil counts. Android: MotionEvent
    // pressure is always present and on most touchscreens is faked from contact area, so leave
    // has_force = 0 unless the pointer is TOOL_TYPE_STYLUS or the device is on a verified-pressure
    // allow-list; never infer it from a non-constant AXIS_PRESSURE range. With has_force = 0 a held
    // finger reads touch.force == 1. JNI: mplVmSetEnv takes touchesXY of 15 doubles for finger 4
    // (12 still accepted); mplVmSetForce(handle, mplVmRouterForces(router)) sets pressure.
    MPLVmTouchState touch4;   // finger 4, overwritten when sync_touches (24 B, offset 560)
    double delta4[2];         // finger 4 frame delta x, y, when sync_gestures (quantized to 1 unit)
    uint8_t force_q[5];       // pressure of fingers 0..4 in 1/16 steps (0..16); read when has_force
    uint8_t has_force;        // 1 = the device reports real pressure (touch.hasForce); else 0
    uint8_t tail_reserved[2]; // must be zero
} MPLVmEnv;
#define MPL_VM_ENV_SIZE_V1 560u

typedef struct MPLVmEvent {
    uint32_t struct_size; // sizeof(MPLVmEvent)
    uint8_t kind;         // 0 start, 1 tick, 2 pause, 3 resume, 4 press, 5 release, 6 touch
    uint8_t phase;        // touch: 0 down, 1 move, 2 up, 3 cancel
    uint8_t touch_id;     // 0..3
    uint8_t pad_index;    // 0..25
    double x;
    double y;
} MPLVmEvent;

typedef struct MPLVmStepOut {
    uint32_t struct_size; // sizeof(MPLVmStepOut)
    uint8_t status;       // MPL_VM_OK (0) or MPL_VM_OUT_OF_FUEL (1)
    uint8_t save_dirty;   // 1 when persistent save slots changed
    uint8_t sfx_count;    // <= 8
    uint8_t haptic_count; // <= 8
    uint32_t fuel_used;
    uint32_t sfx[8];      // CANVAS.md §9.2: bits 30..31 kind (0 play, 1 note, 2 synth)
    // haptic[i]: bit 7 = 1 haptic.pattern (bits 0..5 fx_index); bit 7 = 0, bit 6 = 0 haptic.tap
    // (bits 0..1 = 0 light, 1 medium, 2 heavy); bit 7 = 0, bit 6 = 1 haptic.level (G-8, only with
    // MPL_VM_FEATURE_HAPTIC_LEVEL): bits 0..3 strength (/15), bits 4..5 sharpness (/3); strength 0
    // = stop. While a level is non-zero the VM re-sends it every ceil(rate * 0.1) ticks; the host
    // zeroes it 200 ms (wall clock) after the last byte, when keyboard haptics are off, when another
    // app records or is in a call, and under Reduce Motion. sfx[i] kind 2 bits 16..19 = G-7 seed.
    uint8_t haptic[8];
    // Tick to step next (LANGUAGE.md 6.7): next tick for a program that runs
    // every frame, else the earliest armed timer, else 0 (wake on input only).
    uint64_t wake_at_tick;
} MPLVmStepOut;

typedef struct MPLVmCart {
    uint32_t struct_size; // sizeof(MPLVmCart)
    uint8_t pad_layout;   // cart.pads: 0 none, 1 one, 2 two, 3 keys (MBC1 input: 1)
    uint8_t rate;         // cart.rate Hz (MBC1 input: 30)
    uint8_t pads_outline; // 1 when the pads draw an outline layer (MBC1 input: 0)
    uint8_t needs;        // MPL_CART_NEEDS_MOTION | MPL_CART_HAS_SAVE (was reserved, always 0)
} MPLVmCart;

// MPLVmCart.needs bits: show 「使用傾斜」 only for motion carts; call MSB1 only for carts with a save.
#define MPL_CART_NEEDS_MOTION 1u // the cart declares `motion` (and the host profile grants it)
#define MPL_CART_HAS_SAVE 2u     // the module has a `save` block

// caps_mask (here and in mpl_vm_create_from_source / mpl_vm_compile_source): bits outside
// the host profile are ignored; hosts pass UINT32_MAX.
MPLVm  *mpl_vm_create(const uint8_t *input, size_t len, uint32_t host,
                      uint32_t caps_mask, uint64_t seed,
                      const MPLVmLimits *limits, int32_t *err_out);
void    mpl_vm_destroy(MPLVm *vm);
// The program's cart values; the VM env is seeded from them at create.
int32_t mpl_vm_cart(const MPLVm *vm, MPLVmCart *out);
int32_t mpl_vm_load_save(MPLVm *vm, const uint8_t *blob, size_t len);
int32_t mpl_vm_read_save(MPLVm *vm, uint8_t *out, size_t cap, size_t *out_len);
// Structured MSB1 save (LANGUAGE.md §16.5, §16.5a; <= 2152 bytes, key is 32 bytes).
// mpl_vm_load returns MPL_VM_E_SAVE (E-SAV-002) and resets save slots to declared
// initial values on any MAC, schema, cart hash, or value-domain failure.
int32_t mpl_vm_save(MPLVm *vm, const uint8_t *key, uint8_t *out, size_t cap, size_t *out_len);
int32_t mpl_vm_load(MPLVm *vm, const uint8_t *key, const uint8_t *in, size_t len);
// mpl_vm_load for a built-in program: a save of any earlier version with the same `save` block is taken too.
// Never for a program the user brought.
int32_t mpl_vm_load_update(MPLVm *vm, const uint8_t *key, const uint8_t *in, size_t len);
// MPL_VM_E_ARG for any out-of-range field (never clamped): scheme > 1,
// locale > 2, clock, date month/day/weekday/day_of_year, session_state >= 6,
// session_kind > 3, session_steps outside 1..=8, session_step > session_steps,
// session_minutes outside 1..=480, kit_font > 4, pad_layout > 3, rate/box/battery,
// or gravity_q outside -16..=16.
int32_t mpl_vm_set_env(MPLVm *vm, const MPLVmEnv *env);
int32_t mpl_vm_step(MPLVm *vm, const MPLVmEvent *events, size_t count, MPLVmStepOut *out);
// *out_len (when non-NULL) is the MDL1 length on MPL_VM_OK and on MPL_VM_E_BUFFER
// (mdl_out NULL or cap too small: grow to *out_len and call again); 0 otherwise.
// MPL_VM_OUT_OF_FUEL: mdl_out is untouched; keep showing the previous frame.
int32_t mpl_vm_render_view(MPLVm *vm, uint32_t view_id,
                           uint8_t *mdl_out, size_t cap, size_t *out_len);
// Skips up to n idle ticks the host slept through (never onto wake_at_tick);
// returns the ticks skipped (0 for a program that runs every frame, or NULL).
uint64_t mpl_vm_skip_ticks(MPLVm *vm, uint64_t n);
// Local images: the module's image references in slot order (*n always set;
// MPL_VM_E_BUFFER when cap is smaller). mpl_vm_set_images binds slots[i] to
// slot i; n must equal that count. A side of 0 (not both) or > 2048 ->
// MPL_VM_E_ARG; sum of w*h*4 over image_bytes -> MPL_VM_E_IMAGE_BUDGET. The
// binding survives mpl_vm_set_env; the replayer samples the host texture of
// IMAGE_DEF's slot.
int32_t mpl_vm_image_refs(const MPLVm *vm, MPLVmImageRef *out, size_t cap, size_t *n);
int32_t mpl_vm_set_images(MPLVm *vm, const MPLVmImage *slots, size_t n);

// --- fx by VM handle (G-15/G-16): copy on the VM thread, synthesise anywhere. ---
#define MPL_VM_HAPTIC_MAX_SEGS 16u

typedef struct MPLVmSynthPatch { // POD mirror of an fx_table SynthPatch record (CANVAS.md §9.2)
    uint8_t wave;                // 0 sine, 1 triangle, 2 square, 3 saw, 4 noise
    uint8_t reserved[7];
    double freq;
    double to;
    double attack;
    double decay;
    double sustain;
    double hold;
    double release;
    double gain;
    double cutoff;
    double vibrato_depth;
    double vibrato_rate;
} MPLVmSynthPatch;

typedef struct MPLVmHapticSeg { // one haptic.pattern segment (CANVAS.md §9.2)
    float at_s;      // 0..2, non-decreasing
    float dur_s;     // 0 for a tap, 0.01..0.5 for a buzz
    float strength;  // 0..1
    float sharp;     // 0..1
    uint8_t kind;    // 0 tap, 1 buzz
    uint8_t reserved[3];
} MPLVmHapticSeg;

// VM thread only. MPL_VM_E_ARG when fx_table[fx_index] is not a synth record.
int32_t mpl_vm_fx_synth(const MPLVm *vm, uint32_t fx_index, MPLVmSynthPatch *out);
// G-7 synth v2 (tag 2 records: filter, q, noise layer). The two functions above and mpl_fx_pcm stay
// as they were for tag 0 and return MPL_VM_E_ARG for a tag 2 record.
typedef struct MPLVmSynthPatch2 {
    uint32_t struct_size; // sizeof(MPLVmSynthPatch2); set before every call
    uint8_t wave;         // 0 sine, 1 triangle, 2 square, 3 saw, 4 noise
    uint8_t filter;       // 0 low, 1 band, 2 high (1, 2 need q >= 0.5)
    uint8_t reserved[2];
    double freq, to, attack, decay, sustain, hold, release, gain, cutoff;
    double vibrato_depth, vibrato_rate;
    double q;             // 0 = legacy one-pole low-pass, else 0.5..12 (state-variable filter at cutoff)
    double noise;         // noise-layer volume 0..1
    double noise_center;  // 100..12000 Hz
    double noise_q;       // 0.5..12
    double noise_decay;   // 0.002..1 s
} MPLVmSynthPatch2;
// VM thread only. Any synth record (tag 0 or 2); out->struct_size must be set on entry.
int32_t mpl_vm_fx_synth2(const MPLVm *vm, uint32_t fx_index, MPLVmSynthPatch2 *out);
// Any thread. seed 0..15 (else MPL_VM_E_ARG) picks the LFSR start phase; seed 0 is the pre-G-7
// sound. A patch with wave != noise and noise == 0 ignores the seed: key a PCM cache on the seed
// only when wave == noise || noise > 0 (the VM sends seed 0 for the rest).
int32_t mpl_vm_synth_pcm2(const MPLVmSynthPatch2 *patch, int32_t semitone, uint32_t seed,
                          int16_t *out, size_t cap_samples, size_t *out_samples);
// Any thread. Same contract and bytes as mpl_fx_pcm: *out_samples = samples needed (also
// on MPL_VM_E_BUFFER); a patch outside the fx_table ranges is MPL_VM_E_ARG.
int32_t mpl_vm_synth_pcm(const MPLVmSynthPatch *patch, int32_t semitone,
                         int16_t *out, size_t cap_samples, size_t *out_samples);
// VM thread only. MPL_VM_E_ARG when fx_table[fx_index] is not a haptic record; *n = segment
// count (also on MPL_VM_E_BUFFER; cap MPL_VM_HAPTIC_MAX_SEGS always fits).
int32_t mpl_vm_fx_haptic(const MPLVm *vm, uint32_t fx_index, MPLVmHapticSeg *out,
                         size_t cap, size_t *n);

// --- Program sprites (L§9.4, C§8.3; MBC1 ext_table sprite table). ---
// A cart's own pixel art: <= 32 sprites of <= 32x32, <= 15 colours, each a kit colour
// (resolved with the current kit) or a fixed colour (CANVAS-LIMITS G-3).
#define MPL_VM_SPRITE_MAX_SIDE 32u
#define MPL_VM_SPRITE_MAX_BYTES (32u * 32u * 4u)
// VM thread only. Writes sprite idx as straight-alpha sRGB RGBA8, row-major, resolved with
// the VM's current kit (MPLVmEnv.kit_rgba); transparent cells are 0,0,0,0. *w / *h = size
// (also on MPL_VM_E_BUFFER when rgba_out is NULL or cap < w * h * 4; 0 with MPL_VM_E_ARG for
// an index past the table — a module without sprites has none). Hosts upload each sprite once
// per kit (nearest sampling) and re-upload after mpl_vm_set_env changes the kit; the
// MDL1 SPRITE op and the `sprite` particle shape name these indices. Keyboard-theme sprites
// keep their own path. MPL_VM_SPRITE_MAX_BYTES always fits.
int32_t mpl_vm_sprite(const MPLVm *vm, uint32_t idx, uint8_t *rgba_out, size_t cap,
                      uint16_t *w, uint16_t *h);

// The source of the cart's shader idx (the shader_id of its SHADE and SHADE_RECT ops) for target
// (0 MSL, 1 AGSL, 2 GLSL ES 3.00), read once when the program starts. *len = UTF-8 length; not
// NUL-terminated, lives as long as vm. NULL when there is no such shader, or when vm was made from
// bare MBC1. Load these for the built-in carts only: the flicker limiter cannot see what a shader
// paints, so an imported cart's shader must not reach the screen.
const uint8_t *mpl_vm_shader(const MPLVm *vm, uint32_t idx, uint32_t target, size_t *len);

// --- Touch routing in Core (CANVAS.md §7.1, §7.3): hosts feed raw pointers, step the drained events. ---
#define MPL_VM_ROUTER_MAX_EVENTS 8u
typedef struct MPLVmRouter MPLVmRouter;
// pad_layout 0 none, 1 one, 2 two, 3 keys; NULL for anything else.
MPLVmRouter *mpl_vm_router_create(uint8_t pad_layout);
void    mpl_vm_router_destroy(MPLVmRouter *r);
// Canvas units (quantised to 1 by Core). Returns the touch slot 0..4, or -1 when 5 are down.
int32_t mpl_vm_router_down(MPLVmRouter *r, uint64_t id, float x, float y);
void    mpl_vm_router_move(MPLVmRouter *r, uint64_t id, float x, float y);
void    mpl_vm_router_up(MPLVmRouter *r, uint64_t id, float x, float y);
void    mpl_vm_router_cancel(MPLVmRouter *r, uint64_t id);
void    mpl_vm_router_cancel_all(MPLVmRouter *r);
// Coordinate grid of this router: 1 (keyboard.canvas, no typing signal to protect) or 4 (every other
// host; the default). Call before the first down. Returns MPL_VM_OK / MPL_VM_E_ARG / MPL_VM_E_NULL.
// The VM itself quantises with the grid of its host profile, so set 1 only for keyboard.canvas.
int32_t mpl_vm_router_set_unit(MPLVmRouter *r, uint8_t unit);
// Pressure of pointer `id`, 0..1 (quantised to 1/16 by Core). The first call marks the device as
// pressure-capable (touch.hasForce). Pressure is latched state, not an event: read it back with
// mpl_vm_router_forces and copy it into MPLVmEnv.force_q / has_force before the frame's step.
void    mpl_vm_router_force(MPLVmRouter *r, uint64_t id, float force);
// Writes the 5 slots' pressure (1/16 steps, 0 for lifted pointers) to out_q; returns has_force.
uint8_t mpl_vm_router_forces(const MPLVmRouter *r, uint8_t out_q[5]);
// <= 8 events in mpl_vm_step order; deferred down/up/cancel/press/release carry over, only
// surplus moves drop. cap < MPL_VM_ROUTER_MAX_EVENTS drains nothing and returns 0.
size_t  mpl_vm_router_drain(MPLVmRouter *r, MPLVmEvent *out, size_t cap);
// Pad index under (x, y) after the router's quantisation, or -1 (no pad / unknown layout).
int32_t mpl_vm_pad_at(uint8_t pad_layout, float x, float y);

// --- Audio mixer (CANVAS.md §9.3, G-16): Core's one 8-voice mixer, 48 kHz mono s16. ---
// Limiter: voices sum with -12 dBFS headroom (a gain-1 full-scale voice peaks at -12 dBFS), an
// instant-attack / 50 ms-release peak limiter holds the sum <= -12 dBFS, then x volume, truncated
// to s16: |sample| <= 8230 x volume.
// Thread rule: one thread (the audio render thread) owns a mixer; the host queues starts to it.
#define MPL_VM_MIXER_VOICES 8u
typedef struct MPLVmMixer MPLVmMixer;
typedef struct MPLVmMixVoice {
    uint64_t id;          // host id, reported back in ended_ids
    const int16_t *pcm;   // 48 kHz mono s16 (mpl_vm_synth_pcm); readable and unchanged until id is reported ended
    size_t len;           // samples; 0 ends at once and steals nothing (pcm may be NULL)
    float gain;           // 0..1
} MPLVmMixVoice;
MPLVmMixer *mpl_vm_mixer_create(void);
// The PCM of voices still sounding is the host's again after this returns. NULL is a no-op.
void    mpl_vm_mixer_destroy(MPLVmMixer *m);
// Starts starts[0..n_starts] at the first frame of this buffer in order (a start beyond 8
// sounding voices steals the oldest), then mixes `frames` frames into out. Real-time safe: no
// allocation, lock or syscall; O(frames x 8). ended_ids[0..*n_ended] = ids whose PCM the mixer
// no longer reads: stolen or empty starts (start order), then voices that finished in this
// buffer (start order). ended_cap < n_starts + MPL_VM_MIXER_VOICES is MPL_VM_E_BUFFER with
// *n_ended = that need; a gain or volume outside 0..1 (or NaN) is MPL_VM_E_ARG; NULL pcm with
// len > 0 is MPL_VM_E_NULL. On any error nothing changes.
int32_t mpl_vm_mixer_render(MPLVmMixer *m, const MPLVmMixVoice *starts, size_t n_starts,
                            float volume, int16_t *out, size_t frames,
                            uint64_t *ended_ids, size_t ended_cap, size_t *n_ended);

// Mew outfits (OUTFITS §1.4). mp_outfit_decode verifies an MOF1 record (hash,
// every field, the counts) into one flat struct for the room's GDExtension;
// fabric text stays in the caller's bytes. MPL_VM_E_VERIFY: not a valid record;
// MPL_VM_E_ARG: wrong struct_size.
#define MP_OUTFIT_SWAY 1u   // MPOutfitLayer.flags
#define MP_OUTFIT_PRINT 2u
#define MP_OUTFIT_EDGE 1u   // MPOutfitFabric.flags
#define MP_OUTFIT_RELIEF 2u

typedef struct MPOutfitLayer {
    uint8_t slot;             // 0 head, 1 neck, 2 body, 3 tail, 4 outer, 5 feet
    uint8_t base_kind;        // 0 GARMENTS.toml row (garment_id), 1 baked (gar_sha256)
    uint16_t garment_id;
    uint16_t weights[6];      // blend-shape weights in param order, 0..1 as 0..65535
    uint8_t gar_sha256[32];
    uint8_t region_count;
    uint8_t region_fabric[6]; // per region, an index into MPOutfit.fabrics
    uint8_t flags;            // MP_OUTFIT_SWAY | MP_OUTFIT_PRINT
    uint16_t sway;            // 0..1 as 0..65535 (with MP_OUTFIT_SWAY)
    uint8_t print_region;     // with MP_OUTFIT_PRINT: index into the regions
    uint8_t reserved;
    uint16_t print_scale;     // cm x 100
    int16_t print_offset[2];  // cm x 100
    int16_t print_rotate;     // degrees x 10
    uint8_t print_sha256[32]; // img: content hash
} MPOutfitLayer;              // 100 bytes

typedef struct MPOutfitFabric {
    uint8_t response;         // 0 matte, 1 satin, 2 knit, 3 felt, 4 leather, 5 vinyl, 6 lace
    uint8_t flags;            // MP_OUTFIT_EDGE | MP_OUTFIT_RELIEF
    uint16_t shade;           // dark step = lit step x shade; 0..1 as 0..65535
    uint8_t edge[4];          // RGBA8 (with MP_OUTFIT_EDGE)
    uint16_t depth;           // relief depth in micrometres
    uint16_t reserved;
    uint32_t godot_offset;    // Godot shader text: a byte range of the MOF1 input,
    uint32_t godot_len;       // UTF-8, not NUL-terminated (0 when none was emitted)
    uint8_t godot_sha256[32]; // the room's shader cache key
} MPOutfitFabric;             // 52 bytes

typedef struct MPOutfit {
    uint32_t struct_size;     // sizeof(MPOutfit)
    uint16_t version;         // garment table version compiled against
    uint16_t set;             // wardrobe set 128..191, 0 none
    uint8_t cats;             // 0 Mimimo, 1 Momo, 2 both
    uint8_t name_len;
    uint8_t layer_count;
    uint8_t fabric_count;
    uint8_t name[64];         // UTF-8, not NUL-terminated
    MPOutfitLayer layers[6];  // by slot id
    MPOutfitFabric fabrics[4];
    uint8_t id[32];           // SHA-256 of the record (outfits/<id>.mof1)
} MPOutfit;                   // 916 bytes

int32_t mp_outfit_decode(const uint8_t *mof1, size_t len, MPOutfit *out);

#ifdef MEOWPUUT_SCRIPT
// Containing app only: synthesize deterministic 48 kHz mono s16 PCM for
// ext_table.fx_table[fx_index] of raw MBC1 bytes (CANVAS.md §9.2).
int32_t mpl_fx_pcm(const uint8_t *mbc, size_t len, uint32_t fx_index, int32_t semitone,
                   int16_t *out, size_t cap_samples, size_t *out_samples);
// mpl_fx_pcm for tag 0 and tag 2 records, with the G-7 seed 0..15 (see mpl_vm_synth_pcm2).
int32_t mpl_fx_pcm2(const uint8_t *mbc, size_t len, uint32_t fx_index, int32_t semitone,
                    uint32_t seed, int16_t *out, size_t cap_samples, size_t *out_samples);
// Containing app only (cargo feature `script`): check + compile @meow 8.0 source.
// `host` is the HostId index (as in mpl_vm_create). *out_len receives the module
// length (also on MPL_VM_E_BUFFER). A non-null diag_json_out receives
// {"ok","diagnostics":[...]} in the mpl_import_theme diagnostic shape (warnings
// on success; NULL for non-UTF-8 input, MPL_VM_E_ARG); free it with mpl_free_json.
int32_t mpl_vm_compile_source(const uint8_t *src, size_t len, uint32_t host,
                              uint32_t caps_mask, uint8_t *out, size_t cap,
                              size_t *out_len, char **diag_json_out);
// keyboard.canvas source -> check -> MBC1 -> VM. *err_out is MPL_VM_E_COMPILE
// when the source does not check or compile.
MPLVm *mpl_vm_create_from_source(const uint8_t *src, size_t len, uint32_t caps_mask,
                                 uint64_t seed, const MPLVmLimits *limits,
                                 int32_t *err_out, char **diag_json_out);
// pet.outfit source -> MOF1 record (OUTFITS §1.4). gars: the device's baked
// garments as concatenated MGI1 records (NULL/0 for none). *out_len and
// diag_json_out as in mpl_vm_compile_source. MPL_VM_E_ARG: source not UTF-8
// or gars not MGI1.
int32_t mpl_outfit_compile(const uint8_t *src, size_t len, const uint8_t *gars,
                           size_t gars_len, uint8_t *out, size_t cap,
                           size_t *out_len, char **diag_json_out);

// pet.pattern source + the cats' MGB1 body packs -> MGA1 garment (OUTFITS §2).
// Release every MPLGarment with mpl_garment_free, whatever the status.
typedef struct MPLGarment {
    uint8_t *mga1;      // MPL_VM_OK: the asset (garments/<id>.mga1); else NULL
    size_t mga1_len;
    uint8_t *mgi1;      // MPL_VM_OK: the MGI1 record kept beside it (mpl_outfit_compile gars)
    size_t mgi1_len;
    uint8_t id[32];     // MPL_VM_OK: gar:<id>, SHA-256 of mga1 before its last 32 bytes (= id)
    uint32_t bake_code; // MPL_VM_E_BAKE: n of E-BAKE-00n (1 seam .. 5 budget); else 0
    uint32_t cat;       // MPL_VM_E_BAKE: the cat it fails on, 0 米米莫, 1 莫莫
    char *title;        // MPL_VM_E_BAKE: short label the apps show (UTF-8, NUL-terminated); else NULL
    char *message;      // MPL_VM_E_BAKE, MPL_VM_E_BODIES: what is wrong; else NULL
    char *hint;         // MPL_VM_E_BAKE: what to change (AI repair loop); else NULL
} MPLGarment;
// bodies[i] / body_lens[i]: one MGB1 pack per cat (body_count entries).
// threads: the bake's own pool size, 0 = the process-wide pool; the bits never
// depend on it. progress (nullable) gets 0..1 with ctx on the calling thread
// (never concurrently) and returns nonzero to cancel (MPL_VM_E_CANCELLED).
// diag_json_out as in mpl_vm_compile_source (MPL_VM_E_COMPILE: the source does
// not evaluate). MPL_VM_E_ARG: source not UTF-8. Blocks until the bake ends.
int32_t mpl_garment_bake(const uint8_t *src, size_t len,
                         const uint8_t *const *bodies, const size_t *body_lens,
                         size_t body_count, uint32_t threads,
                         int32_t (*progress)(void *ctx, float fraction), void *ctx,
                         MPLGarment *out, char **diag_json_out);
// Frees what mpl_garment_bake wrote into *garment and zeroes it (NULL ignored).
void mpl_garment_free(MPLGarment *garment);
#endif // MEOWPUUT_SCRIPT
#endif // MEOWPUUT_SCRIPT || MEOWPUUT_SCRIPT_VM

#ifdef MEOWPUUT_KDL
// Cargo feature `kdl`: shared Mew MDL1 draw-list builder, validator, per-frame
// animation math, damage tracker, pixel/reference glyph atlases, and reference
// rasterizer (test/poster baker). Usable in both apps and keyboard extensions.

#define MKD_MDL_VERSION 1u
#define MKD_MDL_VERSION_MAX 4u // highest MDL1 version a replayer must accept (v4: POSE and RIG, Core VERSION_V4; v5 is rejected)
#define MKD_MAX_TOUCHES 4u
#define MKD_MAX_RECENT_HITS 8u
#define MKD_MAX_DAMAGE_RECTS 8u

// Built-in first-party @meow 8.0 skin IDs:
// "current", "classic", "pixel", "centenary", "glyph".
typedef struct {
    const uint8_t *id;
    size_t id_len;
    const uint8_t *label;
    size_t label_len;
    const uint8_t *hint;
    size_t hint_len;
    float x;
    float y;
    float w;
    float h;
    float corner_radius;
    uint16_t row;
    uint16_t col;
    uint8_t role;       // 0 character, 1 utility, 2 accent, 3 space
    uint8_t icon_id;    // 0 none, else 0x80..0x89 keyboard icon
    uint8_t flags;      // bit 0: has_menu_dot, bit 1: dimmed
    uint8_t label_pt;   // legend size in points; 0 = Core's per-role size (was reserved, always 0)
    const uint8_t *pinyin_hint;  // the Pinyin reading under a Zhuyin letter (or a Cangjie / Shuangpin reading), UTF-8, drawn
    size_t pinyin_hint_len;      // at the cap's foot and breathing; NULL/0 none. `hint` stays the swipe-tone mark / digits
} MKDKeyMetric;

typedef struct {
    const uint8_t *text;
    size_t text_len;
    float x;
    float y;
    float w;
    float h;
    uint8_t selected;
    uint8_t secondary;   // nonzero: status text (input mode) in the secondary ink (was reserved, always 0)
    uint8_t label_pt;    // text size in points, the host's candidate text size; 0 = Core's own (was reserved, always 0)
    uint8_t reserved;
} MKDCandidateItem;

// A key's turn on a solved page (I1b/A1b; MLY1's angle, z and legend mode).
typedef struct {
    float angle;        // radians, clockwise, about the key's centre
    uint16_t z;         // drawn in ascending z (slot order within a z)
    uint8_t flags;      // bit 0: the legend turns with the cap (`legend: follow`); otherwise it stays upright
    uint8_t reserved;   // 0
} MKDKeyTurn;

typedef struct {
    float view_w;
    float view_h;
    float scale;
    float bar_x;
    float bar_y;
    float bar_w;
    float bar_h;
    uint16_t grid_rows;
    uint16_t grid_cols;
    uint8_t dark;            // 0 light, 1 dark
    uint8_t high_contrast;   // 0 normal, 1 increase contrast
    uint8_t reduce_motion;   // 0 normal, 1 reduce motion
    uint8_t opaque;          // 0 translucent, 1 reduce transparency
    uint8_t palette_index;   // 0 rose, 1 ocean, 2 sage, 3 lavender, 4 amber, 5 graphite
    uint8_t glass_shape_override; // 0 theme default, 1 capsule, 2 wave, 3 cloud
    uint8_t effects_tier;    // 0 lightweight, 1 standard, 2 ultra
    uint8_t glyph_scene;     // 0 auto/mountain, 1..12 explicit shipped scene
    const MKDKeyMetric *keys;
    size_t key_count;
    const MKDCandidateItem *candidates;
    size_t candidate_count;
    uint16_t popup_key;      // key index whose press balloon shows; 0xFFFF none (rebuild on touch down/up)
    uint8_t chevron_enabled; // 1 the bar's chevron can act (full ink), 0 dimmed (iOS CandidateRegionView.chevron `enabled`)
    uint8_t glyph_horizon;   // 字景 horizon in points for places framed on the skyline (Android 26A035: rows[0] - 27/2 - 1); 0 = Core's own (formerly reserved, always 0)
    float clock_ms;          // ambient / 字景 arrival clock in ms (0 = deterministic t=0 arrival frame; layout-compatible with former reserved[6])
    int64_t glyph_distance;  // 字景 journey distance in engine units (GlyphBackdrop.journeyDistance()): place + within-leg scroll phase
    const MKDKeyTurn *key_turns;    // NULL, or key_count turns of a solved page (I1b): keys drawn turned about their centre, in z order
    const float *candidate_turns;   // NULL, or candidate_count angles (radians clockwise) of cells on a solved bar's track
    float chevron_x;         // centre of the host's expand key (its hit target, CandidateRegionLayout.chevron; it moves with a
    float chevron_y;         // solved glass): the bar's chevron is drawn there. Both finite, else the build fails (-1)
    uint8_t pinyin_breathes; // 1 the host's own keys breathe the Zhuyin Pinyin readings (iOS), so Core's do; 0 the host draws
                             // them still (Android), so Core does, with no ambient animation. Else the build fails (-1)
} MKDLayoutState;

typedef struct {
    uint16_t key_index;
    uint16_t active;   // 0 inactive, 1 active/releasing
    float down_ms;
    float up_ms;       // < 0 while held
} MKDTouchSlot;

typedef struct {
    float norm_x;
    float norm_y;
    float age_ms;      // < 0 unused
    uint16_t key_index;
    uint16_t reserved;
} MKDHitEvent;

typedef struct {
    float clock_ms;
    float energy;
    float wpm;
    uint32_t combo;
    uint32_t tap_count;
    float return_age_ms; // < 0 inactive
    float space_age_ms;  // < 0 inactive
    MKDTouchSlot touches[MKD_MAX_TOUCHES];
    MKDHitEvent recent_hits[MKD_MAX_RECENT_HITS];
} MKDFrameState;

typedef struct {
    float dx;
    float dy;
    float scale_x;
    float scale_y;
    float rotation_rad;
    float alpha_mul;
    uint32_t fill_color; // resolved sRGB8 0xRRGGBBAA (0 if unchanged)
    float press_t;       // 0..1
} MKDEvalTransform;

typedef struct {
    float x;
    float y;
    float w;
    float h;
} MKDRect;

typedef struct {
    uint16_t u_px;
    uint16_t v_px;
    uint8_t w_px;
    uint8_t h_px;
    int8_t x_offset;
    int8_t y_offset;
    uint8_t advance_px;
    uint8_t found;
} MKDPixelGlyph;

typedef struct {
    uint8_t *data;
    size_t len;
    size_t cap;
} MKDBuffer;

// Validates any untrusted MDL1 byte buffer against all 7 normative rules.
// Returns 0 when valid, negative error code on rejection.
int32_t mkd_validate(const uint8_t *mdl, size_t len);

// Builds an MDL1 draw list from a first-party built-in skin name ("current",
// "classic", "pixel", "centenary", "glyph") or @meow 8.0 source text.
// Optional params_json (NULL/0 when empty) overrides @meow 8.0 params (same JSON
// shape as mpl_import_theme). @meow <=6.0 sources: mpl_import_theme, then
// mkd_build_from_theme_json.
// Return codes for every mkd_* int32_t call: 0 ok; -1 bad argument/UTF-8/layout;
// -2 Mew front end rejected the script; -3 unknown built-in; -5 theme.json not a
// JSON object; -6 internal failure; -7 output capacity too small; -8 a theme line
// the keyboard builder cannot draw (unknown key/value, missing colour); -9 bound
// images over the image_bytes budget; -10..-26 MDL1
// validator rule (BadHeader, BadMagic, UnsupportedVersion, LengthMismatch,
// ExceedsHostLimit, BadOpAlignment, BadFlags, BadPayloadSize, InvalidUtf8,
// StackOverflow, StackUnderflow, UnbalancedStack, ClipDepthOverflow,
// ScopedOpOutsidePush, DuplicateA11y, OpCountMismatch, UnknownOpcode: an opcode
// the list's declared version does not define rejects the whole list, MDL1.md §3.5).
int32_t mkd_build_from_meow(const uint8_t *meow_src, size_t src_len,
                            const uint8_t *params_json, size_t params_len,
                            const MKDLayoutState *layout,
                            MKDBuffer *out_mdl);

// Local images of a keyboard.theme (or built-in id): references in slot order
// (*n always set; -7 when cap is smaller; -2 when the source does not check).
int32_t mkd_image_refs(const uint8_t *src, size_t len,
                       MPLVmImageRef *out, size_t cap, size_t *n);
// mkd_build_from_meow with images[i] bound to slot i ({0, 0} = missing: grey
// placeholder). n must equal the theme's image count (-1 otherwise); -9 when
// sum of w*h*4 exceeds the keyboard.theme image_bytes budget.
int32_t mkd_build_from_meow_images(const uint8_t *meow_src, size_t src_len,
                                   const uint8_t *params_json, size_t params_len,
                                   const MPLVmImage *images, size_t n,
                                   const MKDLayoutState *layout,
                                   MKDBuffer *out_mdl);

// Builds an MDL1 draw list for one of the 5 built-in first-party @meow 8.0 skins.
int32_t mkd_build_builtin(const uint8_t *skin_id, size_t skin_id_len,
                          const MKDLayoutState *layout,
                          MKDBuffer *out_mdl);

// Compatibility adapter: builds an MDL1 draw list from a @meow <=6.0 theme.json.
int32_t mkd_build_from_theme_json(const uint8_t *theme_json, size_t json_len,
                                  const MKDLayoutState *layout,
                                  MKDBuffer *out_mdl);

// Evaluates one ANIM_KEY (0x50 payload, 68 bytes) at `frame` with zero allocation.
int32_t mkd_eval_anim_key(const uint8_t *anim_key_payload, size_t payload_len,
                          uint8_t op_flags, const MKDFrameState *frame,
                          MKDEvalTransform *out_xform);

// Evaluates one ANIM_AMBIENT (0x51 payload, 28 bytes) at `frame`.
int32_t mkd_eval_anim_ambient(const uint8_t *anim_ambient_payload, size_t payload_len,
                              const MKDFrameState *frame,
                              MKDEvalTransform *out_xform);

// Computes dirty regions (0..MKD_MAX_DAMAGE_RECTS) between two MDL1 lists and frame states.
// Returns count of dirty rects (>= 0), or -1 on invalid input.
int32_t mkd_compute_damage(const uint8_t *prev_mdl, size_t prev_len,
                           const MKDFrameState *prev_frame,
                           const uint8_t *curr_mdl, size_t curr_len,
                           const MKDFrameState *curr_frame,
                           MKDRect *out_rects, size_t rect_cap);

// 字景 typing: one event for the world the last mkd_build_* drew, shown by the next build. kind 0 letter,
// 1 delete, 2 space, 3 return, 4 other key, 5 committed text, 6 米米莫 cheers / 7 莫莫 cheers (the language key's
// strip changed the way of typing; no text, flags 0); flags bit0 composing, bit1 Japanese, bit2 secret
// (send no text: len 0), bit3 a candidate was chosen (only then the word rises). x/y: the key's centre in keyboard
// points. -1 for kind/flags outside that or invalid UTF-8. Dropped between mkd_glyph_hide and mkd_glyph_show.
int32_t mkd_glyph_event(uint8_t kind, float x, float y, uint8_t flags,
                        const uint8_t *utf8, size_t len, uint32_t graphemes);
// Clock the list returned by the last mkd_build_* on the calling thread needs: rebuild with a new clock_ms this
// many times a second (字景 12, 20 while a key ring runs; a Mew theme view 30); 0 = static, rebuild only on input
// change. ANIM_* ops run on the host's display clock and are not counted. Read it right after the build, same thread.
uint16_t mkd_built_clock_hz(void);
// 字景 show lifecycle. show: the keyboard appears (clock_ms may restart; the world goes on, arriving again only
// after 2 s away). hide: it went away, whatever skin it wore (typed text forgotten, queued events dropped; the
// worlds built since the last hide stay, the rest are freed; a second hide while hidden does nothing). release:
// free every world (memory pressure, or the skin is no longer 字景).
void mkd_glyph_show(void);
void mkd_glyph_hide(void);
void mkd_glyph_release(void);
// Free every baked Mew theme (at most 4, up to ~2 MiB each with views), the decoded THM model (1) and its view bakes
// (at most 4), and every 字景 world: the keyboard went away, memory pressure, the IME destroyed. The next build
// bakes or decodes again and draws the same. The view-miss report queue (mkd_thm_take_view_misses) stays.
void mkd_release_bakes(void);
// 字景's sun or moon in the frame the last mkd_build_* drew, in keyboard points.
typedef struct {
    float x;
    float y;
    float r;
    float horizon;
} MKDGlyphEclipse;
// Cut the host's own type (candidates, idle quick marks and mode label, chevron) out of the disc as Core cuts the
// keys' legends: a pixel of the type whose centre is within r of (x, y) and above horizon (y < horizon) is drawn in
// the paper, without its halo. 1 = written, 0 = no disc (draw as usual), -1 = NULL out. Read after each 字景 build.
int32_t mkd_glyph_eclipse(MKDGlyphEclipse *out);
// The two cats the list the last mkd_build_* on the calling thread returned draws, out[0] 米米莫, out[1] 莫莫: the frames
// its CAT ops draw, in keyboard points from the view's top left (the space of MKDLayoutState and MLY1). A host's pet
// targets and accessibility frames read these, never cats it seats again. Read right after a build whose input changed
// (page, cells, theme, tone), same thread; nothing in them moves with the clock, so never per frame.
typedef struct {
    uint8_t seat;        // 0 not drawn, 1 perched on the glass, 2 edge seating, 3 the layout's own seat, 4 a free seat
    uint8_t reserved[3]; // 0
    float rot;           // radians clockwise: frame turned about its centre (a layout seat with rot), else 0
    MKDRect frame;       // the canvas the CAT op draws
    MKDRect shown;       // what shows, upright: opaque part cut where the glass covers it (a perched cat down to the
                         // glass's edge under it; its paws take no tap); a turned seat's turned frame
} MKDBuiltCat;           // 40 bytes
// Returns how many cats are drawn (0..2), -1 for NULL out. out points to two MKDBuiltCat.
int32_t mkd_built_cats(MKDBuiltCat *out);
// The host's platter shows above the keyboard and rounds the corners there (iOS: a band of its grey over a third-party
// keyboard): every later mkd_build_* squares the deck's top corners and fades the deck's top pt points into the
// platter; the bar, the keys and the cats keep their full strength. 0 (default) = off. 0 = set, -1 = pt outside
// 0...40 or NaN (unchanged). Set it once, before the first build.
int32_t mkd_set_platter_fade(float pt);
// The local time every later mkd_build_* draws a theme that reads the clock or the date at: the minute of the day
// (0...1439) and the date. Such a theme changes at most once a minute: set the moment and build again then. Before the
// first call it is noon on 2026-01-01. 0 = set, -1 = no such time or date (unchanged).
int32_t mkd_set_moment(uint16_t minute, uint16_t year, uint8_t month, uint8_t day);

// A keyboard laid out in whole cells by a pack's own numbers (mew.cells of its manifest, UTF-8 JSON). ask, in points:
// width, height, scale, idiom (0 upright, 1 on its side, 2 tablet), left and right inset, columns, nine (0 or 1),
// rows n, keys n; each row's way to lie (0 centred, 1 filled, 2 its ends at the ends); each key's row and kind
// (0 character, 1 space, 2 return, 3 utility, 4 only on a tablet). out: cell, top of the keys' part, the page of words'
// columns and rows; the rects x y w h of the bar, the page's panel, its first word and its four side keys; 2 zeros; for
// each key its frame and the part of the keys' area that is its own. Returns the floats written (34 + 8 a key), -1 for a
// spec or request that is not sound (lay your own keys then), -7 when out is too short.
int32_t mkd_cells_lay(const uint8_t *spec, size_t spec_len, const float *ask, size_t ask_len, float *out, size_t out_cap);
// How many cells a word of candidates takes where the theme sets its type on cells (keycap { legend: cells ... }).
int32_t mkd_cells_word(const uint8_t *text, size_t len);

// The movements of a version-4 list (POSE, RIG; MDL1.md 3.10). One scene for each surface, one thread at a time. The
// host tells what was touched and reads one matrix and alpha for each POSE, in list order.
typedef struct MKDScene MKDScene;
#define MKD_POSE_FLOATS 7u    // a b c d tx ty alpha
#define MKD_SCENE_DOWN 0u
#define MKD_SCENE_MOVE 1u
#define MKD_SCENE_UP 2u
#define MKD_SCENE_CANCEL 3u   // every finger is gone without a key being typed
#define MKD_SCENE_DELETE 4u   // something was deleted (each repeat is one)
#define MKD_SCENE_PICK 5u     // a word was chosen
#define MKD_SCENE_LINE 6u     // a line was ended
#define MKD_SCENE_REST 7u     // for a picture: the words are in place, not on their way in
MKDScene *mkd_scene_new(void);
void mkd_scene_free(MKDScene *scene);
// The (valid) list drawn from now on; what is pressed goes on where the new list still has it. Number of poses, or < 0.
int32_t mkd_scene_load(MKDScene *scene, const uint8_t *mdl, size_t len, double now_ms);
// kind MKD_SCENE_*; key and x (points) count for down, move and up.
int32_t mkd_scene_tell(MKDScene *scene, uint8_t kind, uint16_t key, float x, double now_ms);
// cap in poses; out takes MKD_POSE_FLOATS for each. *wait_ms: 0 = draw the next frame too, -1 = nothing moves until
// something is told, else how long the poses stay as they are. Number of poses, -7 = cap too small.
int32_t mkd_scene_frame(MKDScene *scene, double now_ms, float *out, size_t cap, float *wait_ms);
// What the deck shader of a list with a FIELD op reads besides (LANGUAGE.md 10.2 "live"; MDL1.md 3.9): mew_hits and
// mew_hitKeys (8 float4 each), then mew_stir (float2). 1 = written, 0 = the list has no FIELD.
#define MKD_LIVE_FLOATS 66u
int32_t mkd_scene_live(const MKDScene *scene, double now_ms, float out[MKD_LIVE_FLOATS]);
// Its picture (mew_field): *w * *h * 4 bytes, RGBA, top row first, 1 px a pt; linear filter, clamped. *revision changes
// with the picture. NULL = no FIELD. The bytes live until the next mkd_scene_load.
const uint8_t *mkd_scene_field(const MKDScene *scene, uint32_t *w, uint32_t *h, uint32_t *revision);
// Deterministic text width in logical points (matches all three replayers).
float mkd_text_width(const uint8_t *utf8, size_t len, float size_pt);
// Per-scalar advances (same table; '\n' = 0) for TEXT_BOX replay at size_px. weight 0..3.
// *n = scalar count (also on -7 capacity); -1 for NULL n, invalid UTF-8, size <= 0 or weight > 3.
int32_t mkd_text_advances(const uint8_t *utf8, size_t len, float size_px, uint8_t weight,
                          float *out, size_t cap, size_t *n);

// Writes the shared 256x256 R8 pixel-font atlas (MPGT Cubic 11 + Fusion Pixel 12)
// into `out_r8` (must hold >= 65536 bytes) and looks up UV/metrics by codepoint.
int32_t mkd_pixel_atlas_r8(uint8_t *out_r8, size_t cap);
int32_t mkd_lookup_pixel_glyph(uint32_t codepoint, MKDPixelGlyph *out_glyph);

// Reference CPU rasterizer (tests, posters, widget/activity fallback bitmaps ONLY;
// never used for live device keyboard rendering). Outputs RGBA8 (width*height*4).
int32_t mkd_rasterize_rgba(const uint8_t *mdl, size_t mdl_len,
                           const MKDFrameState *frame, float scale,
                           uint32_t *out_w, uint32_t *out_h,
                           MKDBuffer *out_rgba);

void mkd_free_buffer(MKDBuffer *buf);

#ifdef MEOWPUUT_MEW_V2_DRAFT
// Mew v2 ABI draft, frozen in C0 (docs/mew/LAYOUT.md, THM.md, MDL1.md §13). Declarations only: no symbol below
// is exported yet (C2 / C3 implement them). Apps must not define MEOWPUUT_MEW_V2_DRAFT until C2 lands.
// Every offset is pinned by tests/mew_v2_abi.c (_Static_assert, LP64). Little-endian byte formats.

#define MKD_ABI_VERSION 2u
#define MKD_MDL_VERSION_V3 3u
#define MKD_MDL_VERSION_V4 4u

#define MKD_E_STALE_ID (-30)     // layout_id / cells_id evicted from Core's LRU: resolve again
#define MKD_E_THM_FORMAT (-31)   // THM1 magic, size, directory or content hash wrong
#define MKD_E_THM_VERSION (-32)  // a required THM1 section is not version N or N-1: use the static snapshot
#define MKD_E_STRUCT_SIZE (-33)  // struct_size of an input struct is not one Core knows
#define MKD_E_LAYOUT_INPUT (-34) // MLI1 / MLC1 request malformed

typedef struct MKDThm MKDThm; // an opened THM1; immutable; the bytes passed to mkd_thm_open must outlive it

// ---- MLI1 (host -> Core), LAYOUT.md §3.1 ----
typedef struct {
    uint8_t magic[4];          // "MLI1"
    uint16_t version;          // 1
    uint16_t header_size;      // 56
    uint32_t byte_len;
    uint16_t slot_count;       // 1..128
    uint16_t slot_size;        // 12
    float view_w;
    float avail_h;
    float scale;
    float text_scale;
    float height_pref;
    float safe_left;
    float safe_right;
    float safe_bottom;
    uint16_t page_id;          // LAYOUT.md §2.4
    uint8_t idiom;             // 0 phone, 1 landscape, 2 widePhone, 3 pad, 4 float
    uint8_t deck_plan;         // 0 default, 1 split, 2 merged
    uint8_t rows;
    uint8_t base_rows;
    uint8_t reference_columns;
    uint8_t flags;             // bit0 sensitive field, bit1 米米莫 shown, bit2 莫莫 shown;
                               // studio only (extension writes 0): bit3 force declarative fallback, bit4 force grid+line
} MKDMli1Header;

typedef struct {
    uint8_t row;
    uint8_t col;
    uint8_t role;              // 0 character, 1 utility, 2 accent, 3 space
    uint8_t class_id;          // 0 plain, 1 space, 2 return, 3 delete, 4 shift, 5 lang, 6 page, 7 emoji, 8 punct
    uint8_t flags;             // bit0 required, bit1 enabled, bit2 has_menu
    uint8_t reserved[3];
    float units;
} MKDMli1Slot;

// ---- MLY1 (Core -> host), LAYOUT.md §3.2 ----
typedef struct {
    float cx, cy, w, h, angle;
    float hit_l, hit_t, hit_r, hit_b; // key-local, unrotated, relative to the centre
    uint8_t shape;             // ShapeKind 0..7
    uint8_t flags;             // bit0 present, bit1 enabled
    uint16_t style;            // 0xFFFF = theme default
} MKDMly1Box;

typedef struct {
    float cx, cy, size, angle; // MDL1 CAT canvas
    uint8_t anchor;            // 0 bar, 1 key, 2 cell, 3 free
    uint8_t flags;             // bit0 shown, bit1 flipX, bit2 shrunk to 70%
    uint16_t anchor_index;
} MKDMly1Cat;

typedef struct {
    uint8_t magic[4];          // "MLY1"
    uint16_t version;          // 1
    uint16_t header_size;      // 408
    uint32_t byte_len;
    uint16_t key_count;
    uint16_t key_size;         // 76
    uint64_t layout_id;
    uint8_t hit_mode;          // 0 tile, 1 poly
    uint8_t flags;             // bit0 declarative fallback, bit1 grid+line fallback, bit2 cats tucked, bit3 height shrunk
    uint8_t row_count;
    uint8_t reserved;
    float wanted_h;
    float min_h;
    float deck[4];
    float bar[4];
    float glass_band[4];
    float touchable[4];
    float row_centers[8];
    MKDMly1Box chevron;
    MKDMly1Box idle[4];        // 0 mark, 1 status, 2 undo, 3 toggle
    MKDMly1Cat cats[2];        // 0 米米莫, 1 莫莫
    uint32_t off_polys;
    uint32_t poly_count;
    uint32_t off_verts;
    uint32_t vert_count;
    uint32_t off_buckets;      // 32 x MKDMly1Bucket (8 columns x 4 rows over `touchable`)
    uint32_t off_bucket_keys;  // uint16_t key indices
    uint32_t bucket_key_count;
    uint32_t off_styles;
    uint32_t style_count;
} MKDMly1Header;

typedef struct {
    float cx, cy, w, h, angle;
    float hit_l, hit_t, hit_r, hit_b;
    float aabb_x, aabb_y, aabb_w, aabb_h;
    float balloon_x, balloon_y;
    float shape_param;
    uint8_t shape;             // ShapeKind 0..7; 0x80 custom path
    uint8_t pop_dir;           // 0 up, 1 down, 2 left, 3 right
    uint8_t legend_mode;       // 0 upright, 1 follow
    uint8_t flags;             // bit0 enabled, bit1 required, bit2 balloon follow, bit3 partly under a higher-z key (W-LAY-016)
    uint16_t style;
    uint16_t slot;
    uint16_t poly;             // 0xFFFF = hit rectangle
    uint16_t z;
} MKDMly1Key;

typedef struct { uint16_t first_vertex; uint16_t vertex_count; } MKDMly1Poly; // also MLC1
typedef struct { uint16_t start; uint16_t count; } MKDMly1Bucket;
typedef struct { uint16_t fill_tok; uint16_t ink_tok; uint16_t legend_q8; uint16_t style_flags; } MKDMly1Style;

// ---- MLC1, LAYOUT.md §3.3 ----
typedef struct {
    uint8_t magic[4];          // "MLC1"
    uint16_t version;          // 1
    uint16_t header_size;      // 24
    uint32_t byte_len;
    uint16_t cell_count;       // 0..512
    uint16_t cell_size;        // 8
    uint8_t kind;              // 0 request
    uint8_t surface;           // 0 strip, 1 expanded panel
    uint16_t reserved0;
    float text_scale;          // the candidates' text scale 0.5..3.0; 0 follows MLI1.text_scale (the keys')
} MKDMlc1Request;

typedef struct {
    uint8_t kind;              // 0 cand, 1 pred, 2 mark, 3 undo, 4 status, 5 slip, 6 calc
    uint8_t flags;             // bit0 selected, bit1 japanese, bit2 continuation, bit3 emoji, bit4 pinned
    uint16_t reserved;
    float natural_em;          // measured width / measured font size
} MKDMlc1CellIn;

typedef struct {
    uint8_t magic[4];          // "MLC1"
    uint16_t version;          // 1
    uint16_t header_size;      // 80
    uint32_t byte_len;
    uint16_t cell_count;
    uint16_t cell_size;        // 48
    uint8_t kind;              // 1 result
    uint8_t track_kind;        // 0 line, 1 arc, 2 column, 3 float, 4 path
    uint8_t scroll_axis;       // 0 none, 1 x, 2 y, 3 s
    uint8_t flags;             // bit0 wrap 2, bit1 declarative fallback, bit2 line fallback
    float content_w;
    float content_h;
    float track_len;
    uint64_t cells_id;
    uint64_t layout_id;
    uint32_t off_segments;
    uint32_t seg_count;
    uint32_t off_polys;
    uint32_t poly_count;
    uint32_t off_verts;
    uint32_t vert_count;
    uint32_t off_styles;
    uint32_t style_count;
} MKDMlc1Header;

typedef struct {
    float cx, cy, w, h, angle; // bar coordinates at scroll 0
    float s0, s1;
    float text_max_w;
    float label_pt;
    float hit_out;
    uint8_t shape;
    uint8_t flags;             // bit0 pinned, bit1 selected
    uint16_t style;
    uint16_t poly;
    uint16_t src;
} MKDMlc1Cell;

typedef struct { float p[8]; float s_end; } MKDMlc1Segment; // cubic p0..p3, cumulative arc length

typedef struct { float cx, cy, w, h, angle; } MKDLayoutBox; // keyboard view coordinates

// ---- THM1, THM.md ----
typedef struct {
    uint8_t magic[4];          // "THM1"
    uint16_t format_version;   // 1
    uint16_t header_size;      // 56
    uint32_t byte_len;
    uint16_t section_count;
    uint16_t dir_entry_size;   // 16
    uint8_t content_hash[32];  // SHA-256 of [header_size, byte_len)
    uint32_t flags;            // bit0 built-in, bit1 has static snapshot
    uint32_t reserved;
} MKDThmHeader;

typedef struct {
    uint8_t tag[4];
    uint16_t version;
    uint16_t flags;            // bit0 required
    uint32_t offset;
    uint32_t len;
} MKDThmSection;

typedef struct {
    uint32_t struct_size;      // 32
    uint8_t motion;            // 0 event, 1 live
    uint8_t rate_hz;           // 0 panel rate, 30, 60
    uint16_t field_clock_hz;   // 字景 rebuild clock; 0 none
    uint16_t height_q8[8];
    uint32_t env_axes;
    uint32_t reserved;
} MKDThmHint;

typedef struct {
    uint32_t struct_size;      // 16
    uint8_t sound_count;
    uint8_t haptic_count;
    uint8_t cue_count;
    uint8_t flags;
    uint32_t off_sounds;
    uint32_t off_haptics;
} MKDThmFeel;

typedef struct {
    uint8_t event;             // MDL1 Trigger
    uint8_t role;              // 0..3, 0xFF any
    uint8_t sound;             // 0xFF none
    uint8_t haptic;            // 0xFF none
    uint8_t volume;
    uint8_t pitch;             // 0 fixed, 1 host pentatonic
    uint16_t reserved;
} MKDThmCue;

typedef struct { uint16_t asset; uint16_t reserved; float gain; } MKDThmSound;

typedef struct {
    uint32_t struct_size;      // 8
    uint16_t count;
    uint16_t entry_size;       // 44
} MKDThmAssets;

typedef struct {
    uint8_t kind;              // 0 image, 1 sound, 2 font, 3 motionBg
    uint8_t slot;
    uint16_t flags;
    uint32_t byte_len;
    uint16_t w_px;
    uint16_t h_px;
    uint8_t sha256[32];
} MKDThmAsset;

typedef struct {
    uint32_t struct_size;      // 24
    uint16_t page_count;
    uint16_t page_px;          // 512
    uint32_t glyph_count;
    uint8_t format;            // 0 R8 SDF
    uint8_t sdf_range_px;
    uint16_t em_px;
    uint32_t off_glyphs;
    uint32_t off_pages;
} MKDThmFont;

typedef struct {
    uint32_t cp;
    uint16_t page;
    uint16_t u_px;
    uint16_t v_px;
    uint8_t w_px;
    uint8_t h_px;
    int8_t x_off;
    int8_t y_off;
    uint16_t advance_q4;
    uint32_t reserved;
} MKDThmGlyph;

typedef struct {
    uint32_t struct_size;      // 12
    uint8_t fn_count;
    uint8_t dialect_count;     // 3
    uint16_t reserved;
    uint32_t off_entries;
} MKDThmShaders;

typedef struct {
    uint16_t shader_id;
    uint8_t dialect;           // 0 MSL, 1 AGSL, 2 GLSL ES 3.00
    uint8_t kind;              // 16
    uint32_t offset;
    uint32_t len;
} MKDThmShaderEntry;

typedef struct { uint32_t struct_size; uint32_t json_len; } MKDThmDiag;

// ---- Build and frame state, MDL1.md §13 ----
typedef struct {
    uint8_t daypart;           // 0 unknown, 1 dawn, 2 day, 3 dusk, 4 night
    uint8_t season;            // 0 unknown, 1 spring .. 4 winter
    uint8_t weather;           // 0 unknown, 1 clear, 2 cloudy, 3 rain, 4 snow, 5 storm, 6 fog, 7 wind
    uint8_t temp;              // 0 unknown, 1 cold, 2 mild, 3 hot
    uint8_t battery;           // 0 unknown, 1 <=20%, 2 <=50%, 3 <=80%, 4 >80%
    uint8_t power;             // bit0 charging, bit1 low power mode
    uint8_t festival;          // 0 none, else KeyboardFestival index + 1
    uint8_t mode;              // 0 letters, 1 zhuyin, 2 keypad, 3 symbols, 4 numpad
    uint8_t field_kind;        // 0 default, 1 search, 2 email, 3 url, 4 number
    uint8_t known;             // bit0 power, bit1 mode, bit2 field_kind were supplied (0 = unknown); bits 3-7 must be 0
                               // and are ignored by Core. Other axes: 0 = unknown on their own.
    uint8_t reserved[2];
} MKDEnv;
#define MKD_ENV_KNOWN_POWER 0x01u
#define MKD_ENV_KNOWN_MODE  0x02u
#define MKD_ENV_KNOWN_FIELD 0x04u

typedef struct {
    const uint8_t *text;
    size_t text_len;
    const uint8_t *hint;
    size_t hint_len;
    uint8_t icon_id;
    uint8_t flags;             // bit0 menu dot, bit1 dimmed
    uint8_t label_pt;
    uint8_t reserved0;
    uint32_t reserved1;
} MKDKeyFace;

typedef struct { const uint8_t *text; size_t text_len; } MKDCellText;

typedef struct {
    uint32_t struct_size;      // 96
    uint32_t flags;            // bit0 dark, bit1 high contrast, bit2 reduce motion, bit3 reduce transparency,
                               // bit4 sensitive field, bit5 chevron enabled
    uint64_t layout_id;
    uint64_t cells_id;         // 0 = idle row
    MKDEnv env;
    float scroll;
    float clock_ms;            // 字景 only; else 0
    uint16_t popup_key;        // 0xFFFF none
    uint8_t palette_index;
    uint8_t effects_tier;
    uint8_t glass_shape_override;
    uint8_t glyph_scene;
    uint8_t replay_max_version; // studio preview only, else 0: draw what a replayer capped at this MDL1 version shows
    uint8_t studio_flags;      // studio preview only, else 0: bit0 no full access
    uint32_t reserved1;
    int64_t glyph_distance;
    const MKDKeyFace *faces;
    size_t face_count;
    const MKDCellText *cell_texts;
    size_t cell_text_count;
} MKDBuildInput;

typedef struct {
    uint32_t struct_size;      // 248
    float clock_ms;
    float energy;
    float wpm;
    uint32_t combo;
    uint32_t tap_count;
    float return_age_ms;       // ages: < 0 = not since the keyboard appeared
    float space_age_ms;
    float key_age_ms;
    float letter_age_ms;
    float delete_age_ms;
    float pick_age_ms;
    float mode_age_ms;
    float appear_age_ms;
    float dismiss_age_ms;      // < 0 = not dismissing
    MKDEnv env;                // equals the MKDBuildInput.env of the list being replayed
    MKDTouchSlot touches[MKD_MAX_TOUCHES];
    MKDHitEvent recent_hits[MKD_MAX_RECENT_HITS];
} MKDFrameState2;

typedef struct {
    uint32_t struct_size;      // 40
    float dx;
    float dy;
    float scale_x;
    float scale_y;
    float rotation_rad;
    float alpha_mul;
    uint32_t fill_color;
    float press_t;
    float hue_shift_rad;
} MKDEvalTransform2;

// ---- THM1 entry points: plan C2 implements them in src/kdl/thm.rs (JNI: src/kdl_jni/thm.rs) ----
uint32_t mkd_abi_version(void); // == MKD_ABI_VERSION; both apps assert at start-up

// Main app only. diag_json (NUL-terminated, free with mpl_free_json) is set when the source does not compile.
int32_t mkd_thm_compile(const uint8_t *meow_src, size_t src_len,
                        const uint8_t *params_json, size_t params_len,
                        MKDBuffer *out_thm, uint8_t **diag_json, size_t *diag_len);
int32_t mkd_thm_verify(const uint8_t *thm, size_t len);
// mkd_thm_compile for a theme set in its own type: `face` is the font file (face_index picks a face of a collection),
// cut to the keyboard's characters into the THM's FONT section. flags: bit0 key legends, bit1 candidate words.
// extra_cps: further codepoints to cut. *out_missing (may be NULL): the codepoints the font lacks, as little-endian
// uint32_t; a run holding one is drawn in the system's type. Free both buffers with mkd_free_buffer.
int32_t mkd_thm_compile_font(const uint8_t *meow_src, size_t src_len,
                             const uint8_t *params_json, size_t params_len,
                             const uint8_t *face, size_t face_len, uint32_t face_index, uint32_t flags,
                             const uint32_t *extra_cps, size_t extra_len,
                             MKDBuffer *out_thm, MKDBuffer *out_missing,
                             uint8_t **diag_json, size_t *diag_len);
typedef struct {
    uint8_t sha256[32];
    uint32_t byte_len;
} MKDThmSoundAsset;
typedef struct {
    uint8_t sha256[32];
    const uint8_t *bytes;
    size_t len;
} MKDThmMotionAsset;
// A flag the host raises from any thread to stop the compiles given it (MKDThmCompileOptions.cancel).
typedef struct MKDCancelToken MKDCancelToken;
MKDCancelToken *mkd_cancel_token_new(void);
// Any thread, any number of times (NULL ignored): each compile given the token stops at its next check.
void mkd_cancel_token_cancel(const MKDCancelToken *t);
// NULL is fine; a compile still running with the token keeps its own reference to the flag.
void mkd_cancel_token_free(MKDCancelToken *t);
typedef struct {
    uint32_t struct_size;      // sizeof(MKDThmCompileOptions), or MKD_THM_COMPILE_OPTIONS_SIZE_V1 (no cancel/deadline)
    uint32_t flags;            // 0
    const MKDThmSoundAsset *sounds;
    size_t sound_count;
    const MKDThmMotionAsset *motion_bgs;
    size_t motion_bg_count;
    const MKDCancelToken *cancel; // NULL, or a token whose cancel stops the compile
    uint32_t deadline_ms;         // wall-clock limit from the compile's start, or MKD_THM_NO_DEADLINE
} MKDThmCompileOptions;
// deadline_ms for a compile that runs to its verdict unless `cancel` is raised. Core sets no wall-clock limit of its
// own on any compile: only an interactive preview sets one. An install build must not be refused for running slowly
// on a slow or busy device; the flash gate's work budget (E-BUD-001) bounds it anyway.
#define MKD_THM_NO_DEADLINE 0u
// The struct before `cancel` and `deadline_ms`: still accepted, with no token and no deadline.
#define MKD_THM_COMPILE_OPTIONS_SIZE_V1 offsetof(MKDThmCompileOptions, cancel)
// mkd_thm_compile with optional sound sizes, motionBg files (for the flicker gate and rest still PNGs), and optional
// font subsetting (`face == NULL && face_len == 0` compiles without a custom font). When `out_stills` is non-NULL,
// receives `[u32 LE count]` followed by `{ [32B sha256][u32 LE png_len][png_bytes] }`. Free `out_thm`, `out_missing`,
// and `out_stills` with mkd_free_buffer. A compile stopped by `cancel` or `deadline_ms` returns -8 (a theme line) with
// E-BUD-002 in diag_json: not judged, never a pass. mkd_thm_compile, mkd_thm_compile_font and `opts == NULL` have no
// wall-clock limit.
int32_t mkd_thm_compile_with_options(const uint8_t *meow_src, size_t src_len,
                                     const uint8_t *params_json, size_t params_len,
                                     const MKDThmCompileOptions *opts,
                                     const uint8_t *face, size_t face_len, uint32_t face_index, uint32_t flags,
                                     const uint32_t *extra_cps, size_t extra_len,
                                     MKDBuffer *out_thm, MKDBuffer *out_missing, MKDBuffer *out_stills,
                                     uint8_t **diag_json, size_t *diag_len);

// Extension. Borrows `thm` (the host's mmap) for the handle's lifetime; *err = 0 or MKD_E_THM_*.
MKDThm *mkd_thm_open(const uint8_t *thm, size_t len, int32_t *err);
void mkd_thm_close(MKDThm *h);
// A host-visible section (HINT, FEEL, ASST, FONT, SHDR, DIAG), validated by mkd_thm_open. 0, or -1 when absent.
int32_t mkd_thm_section(const MKDThm *h, const uint8_t tag[4],
                        const uint8_t **out, size_t *out_len, uint16_t *out_version);
// The static snapshot (an MDL1 list, version <= 2: the theme's colours on the default grid), light or dark, from the
// SNAP section. Needs no handle: after MKD_E_THM_VERSION the host calls it on the same bytes. *out points into them.
// 0; -1 when the THM carries none (use the built-in default); MKD_E_THM_FORMAT when the file is damaged.
int32_t mkd_thm_snapshot(const uint8_t *thm, size_t len, uint8_t dark, const uint8_t **out, size_t *out_len);
// Boxes (view_w, view_h in pt) a built THM had no precompiled views for, oldest first, each once; empties the list
// (at most 16). out_wh takes 2 * cap floats; *out_count boxes were written. The main app passes them to its next
// compile as extra boxes.
int32_t mkd_thm_take_view_misses(float *out_wh, size_t cap, size_t *out_count);

// ---- Operational safety, plan O1 (docs/mew/OPS.md): stateless, the host stores the deny file and the ledger ----
// 0 when `text` is a whole, well-formed deny file (`mew-deny 1`); -1 otherwise (keep the previous file).
// `out_serial` (nullable) receives the file's serial: replace the stored file only by a strictly larger one.
int32_t mkd_deny_check(const uint8_t *text, size_t len, uint32_t *out_serial);
// Tier: out_tier 0 live, 1 still, 2 default. out_reason 0 ok, 1 THM unreadable, 2 blocked, 3 crash loop,
// 4 list invalid, 5 op class disabled. At tier 1, out_still/out_still_len point into the THM bytes.
// `live` empty = the build failed. `unconfirmed` = mkd_crash_begin's out_prior (0 also for a live recovery trial of a degraded theme).
int32_t mkd_safety_choose(const uint8_t *deny, size_t deny_len, const uint8_t *thm, size_t thm_len,
                          const uint8_t *live, size_t live_len, uint8_t dark, uint8_t unconfirmed,
                          uint8_t *out_tier, uint8_t *out_reason, const uint8_t **out_still, size_t *out_still_len);
// Crash ledger (<= 265 bytes, host-persisted). begin before loading a theme, confirm(tier drawn) after the first
// touch or a clean dismissal; live clears the count, still/default only undo their own begin. out_ledger must hold 265 bytes.
int32_t mkd_crash_begin(const uint8_t *ledger, size_t ledger_len, const uint8_t *thm, size_t thm_len,
                        uint8_t *out_ledger, size_t *out_len, uint8_t *out_prior);
int32_t mkd_crash_confirm(const uint8_t *ledger, size_t ledger_len, const uint8_t *thm, size_t thm_len,
                          uint8_t *out_ledger, size_t *out_len, uint8_t tier);

// ---- Layout entry points: plan C3 implements them in src/kdl/layout.rs (JNI: src/kdl_jni/layout.rs) ----
int32_t mkd_layout_resolve(MKDThm *h, const uint8_t *mli, size_t mli_len, MKDBuffer *out_mly);
int32_t mkd_layout_cells(MKDThm *h, uint64_t layout_id, const uint8_t *mlc, size_t mlc_len,
                         MKDBuffer *out_mlc);
// Which parts the theme's layout {} rules move over a host grid: bit0 keys, bit1 bar, bit2 candidate cells, bit3
// cats/idle items. 0 = none: the host keeps its own layout and need never resolve (I1b/A1b). Top-level slot= rules
// (the old Studio's), pitch, span and height move nothing there and do not count (LAYOUT.md §14.3).
int32_t mkd_thm_layout_parts(MKDThm *h, uint32_t *out);
// MLI1 flags bit7: a host grid table follows the slots (32 B head: f32 deck[4], glass[4]; 32 B per slot:
// f32 frame[4], hit[4], keyboard view points). A grid page is then solved over the host's own keys (LAYOUT.md §14);
// a page that falls back (sensitive field, untrusted theme) is the host's grid unchanged.
// target 0 keys, 1 cells, 2 chevron/idle items. *out_index = -1 when nothing is hit.
int32_t mkd_layout_hit(MKDThm *h, uint64_t layout_id, uint64_t cells_id, uint8_t target,
                       float scroll, float x, float y, int32_t *out_index);
int32_t mkd_layout_cell_at(MKDThm *h, uint64_t cells_id, uint16_t index, float scroll,
                           MKDLayoutBox *out);

// ---- Build from a THM1 handle: plan C2, in src/kdl/thm.rs; reads the ids the C3 entry points hand out ----
int32_t mkd_build_thm(MKDThm *h, const MKDBuildInput *in, MKDBuffer *out_mdl);

// ---- MPM1 part map (main app and site only; never in the replay stream), MDL1.md §13.5 ----
typedef struct {
    uint8_t magic[4];          // "MPM1"
    uint16_t version;          // 1
    uint16_t header_size;      // 24
    uint32_t byte_len;
    uint16_t entry_count;
    uint16_t entry_size;       // 16
    uint32_t op_count;         // == the MDL1 header's op_count
    uint32_t reserved;
} MKDMpm1Header;

typedef struct {
    uint32_t op_first;
    uint32_t op_count;
    uint8_t kind;              // 0 key, 1 cell, 2 chevron, 3 idle, 4 cat, 5 deck, 6 bar, 7 balloon, 8 menu,
                               // 9 author layer, 10 emitter, 11 transition
    uint8_t layer;             // cost layer 0..6
    uint16_t index;            // slot / cell / idle / cat / declaration ordinal
    uint16_t z;
    uint8_t role;              // keys only, else 0xFF
    uint8_t class_id;          // keys only, else 0xFF
} MKDMpm1Entry;

// Main app and site only: the mkd_build_thm list plus its MPM1 part map.
int32_t mkd_build_thm_studio(MKDThm *h, const MKDBuildInput *in, MKDBuffer *out_mdl, MKDBuffer *out_parts);

int32_t mkd_eval_anim_key2(const uint8_t *anim_key_payload, size_t payload_len, uint8_t op_flags,
                           const MKDFrameState2 *frame, MKDEvalTransform2 *out_xform);
int32_t mkd_eval_anim_ambient2(const uint8_t *anim_ambient_payload, size_t payload_len,
                               const MKDFrameState2 *frame, MKDEvalTransform2 *out_xform);
int32_t mkd_compute_damage2(const uint8_t *prev_mdl, size_t prev_len, const MKDFrameState2 *prev_frame,
                            const uint8_t *curr_mdl, size_t curr_len, const MKDFrameState2 *curr_frame,
                            MKDRect *out_rects, size_t rect_cap);
int32_t mkd_rasterize_rgba2(const uint8_t *mdl, size_t mdl_len, const MKDFrameState2 *frame, float scale,
                            uint32_t *out_w, uint32_t *out_h, MKDBuffer *out_rgba);
#endif // MEOWPUUT_MEW_V2_DRAFT
#endif // MEOWPUUT_KDL

#if defined(MEOWPUUT_STUDIO) && defined(MEOWPUUT_KDL)
// ---- The visual studio's JSON surface (main app only; S0 CORE_API; docs/mew/STUDIO-FFI.md) ----
// One JSON request in, one JSON answer in an MKDBuffer (free it with mkd_free_buffer). The code says whether the
// request was taken; a refused one still writes a document that says why. Requests are
// {"op": "apply"|"parts"|"parts_at"|"source_map"|"diagnose"|"changed"|"schema"|"layout_check"|"replay", ...};
// on a draft also "set_source", "undo", "redo", "source". A draft handle is not thread-safe.
#define MKD_E_STUDIO_REQUEST (-40) // malformed request, unknown op, missing field
#define MKD_E_STUDIO_EDIT (-41)    // an edit was refused: nothing changed, the document says why
#define MKD_E_STUDIO_OPEN (-43)    // the draft's source does not check: {"diagnostics": [...]}

typedef struct MKDStudio MKDStudio; // an open draft: source, import, undo and redo

int32_t mkd_studio_request(const uint8_t *json, size_t len, MKDBuffer *out);
MKDStudio *mkd_studio_open(const uint8_t *src, size_t len, MKDBuffer *out_diag, int32_t *err);
int32_t mkd_studio_session_request(MKDStudio *h, const uint8_t *json, size_t len, MKDBuffer *out);
void mkd_studio_close(MKDStudio *h);
#endif // MEOWPUUT_STUDIO && MEOWPUUT_KDL

#if defined(MEOWPUUT_SCRIPT) && defined(MEOWPUUT_KDL)
// Canonical posters, the interaction preview and the output gate (LANGUAGE.md 8.5, 7 step 13).
// App only: the keyboard replays the stored .mdl and never links mpl_poster_*.
enum {
    MPL_POSTER_E_GATE = -11, // E-SAF-003 text gate hit; diagnostics JSON says why, no list
};
enum {
    MPL_POSTER_CANONICAL = 0, // on start, cart.poster ticks, view
    MPL_POSTER_PREVIEW = 1,   // + 90 ticks of synthetic input; MPL_VM_E_ARG on hosts without pads/touch
};
// Seed FNV-1a64(canonical source), canonical env (default kit, light, zh, 2026-01-01 10:00):
// the same MDL1 bytes on every device. *out_len is the list length (also on MPL_VM_E_BUFFER).
// *diag_json (NUL-terminated, *diag_len bytes; free with mpl_free_json) is set for
// MPL_VM_E_COMPILE and MPL_POSTER_E_GATE, else NULL.
int32_t mpl_poster_bake(const uint8_t *src, size_t len, uint32_t host, uint8_t which,
                        uint8_t *mdl_out, size_t cap, size_t *out_len,
                        uint8_t **diag_json, size_t *diag_len);
// The canonical poster in the user's kit and appearance (env->scheme, kit_rgba, kit_radius,
// kit_stroke, kit_font; all else canonical): the menu thumbnail, not equal across devices.
int32_t mpl_poster_bake_user(const uint8_t *src, size_t len, uint32_t host, const MPLVmEnv *env,
                             uint8_t *mdl_out, size_t cap, size_t *out_len,
                             uint8_t **diag_json, size_t *diag_len);
// E-SAF-004 on straight RGBA8 (w*h*4 bytes): the app's one GPU render of the poster/preview,
// read back once at import. 1 = three QR finder patterns found, 0 = none, <0 = MPL_VM_E_*.
int32_t mpl_poster_qr_scan(const uint8_t *rgba8, uint32_t w, uint32_t h);
// Motion poster (CANVAS-LIMITS G-11; cart.posterLoop, keyboard.canvas). Step 1: the poster state,
// then posterLoop seconds of the looped LANGUAGE.md 8.5 synthetic input, view on every tick, one
// frame every max(1, round(rate / 15)) ticks. env NULL = canonical look, else the user's (as
// mpl_poster_bake_user). On MPL_VM_OK *lists_out holds *frame_count frames, each
// [u32 LE display ms][u32 LE length][MDL1 list] (text gate passed; frame 0 is the static
// poster's list); render each at *px_w x *px_h with the app's replayer and hand the pixels to
// mpl_poster_motion_pack. No posterLoop: *frame_count = 0, empty buffer. Free *lists_out with
// mkd_free_buffer; diagnostics as mpl_poster_bake.
int32_t mpl_poster_motion_lists(const uint8_t *src, size_t len, uint32_t host, const MPLVmEnv *env,
                                MKDBuffer *lists_out, uint32_t *frame_count, uint32_t *px_w, uint32_t *px_h,
                                uint8_t **diag_json, size_t *diag_len);
enum {
    MPL_POSTER_MOTION_ANIMATED = 0,       // *webp_out holds the animated WebP
    MPL_POSTER_MOTION_TOO_MANY_FRAMES = 1, // > 90 frames
    MPL_POSTER_MOTION_FLASHES = 2,         // > 3 flashes in a second (looped, mean or a quarter of the frame)
    MPL_POSTER_MOTION_STILL = 3,           // nothing moves
    MPL_POSTER_MOTION_TOO_LARGE = 4,       // > 2 MiB
};
// Step 2: frame_count frames of straight RGBA8 (w*h*4 bytes each, back to back, w and h <= 480),
// shown durations_ms[i] each, looped. QR gate on every frame (MPL_POSTER_E_GATE + diagnostics,
// E-SAF-004), then the flash check and the 90-frame / 2 MiB caps. MPL_VM_OK with *static_reason
// MPL_POSTER_MOTION_ANIMATED and a lossless animated WebP in *webp_out, or another reason and an
// empty buffer: keep the static poster (not an error). Free *webp_out with mkd_free_buffer.
int32_t mpl_poster_motion_pack(const uint8_t *rgba_frames, uint32_t frame_count, uint32_t w, uint32_t h,
                               const uint32_t *durations_ms, MKDBuffer *webp_out, uint8_t *static_reason,
                               uint8_t **diag_json, size_t *diag_len);
#endif // MEOWPUUT_SCRIPT && MEOWPUUT_KDL

#ifdef __cplusplus
}
#endif

#endif
