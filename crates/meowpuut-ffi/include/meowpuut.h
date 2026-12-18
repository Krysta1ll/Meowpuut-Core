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
void mpn_session_destroy(MPNSession *session);

// Printable ASCII keys and the same X11 editing keys as the Rime adapter.
// A session is used on one thread. Copy returned strings before the next mutation.
// At the limit, the next valid key preserves the old preedit as a commit and
// begins a new composition; boundary tone marks complete the old reading.
size_t mpn_max_input_bytes(void);
int mpn_key(MPNSession *session, int32_t key);
void mpn_set_simplified(MPNSession *session, int simplified);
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
// only for its full spelling. Filter learned next words with it.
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

// ---------------------------------------------------------------------------
// Pets: the two cats' moments, levels and paw book (crates/meowpuut-pets).
//
// Deterministic: the engine reads no clock, randomness or file. The client
// passes a monotonic clock (systemUptime / elapsedRealtime in ms), the local
// day index (days since 1970-01-01 in the device time zone; 0 = unknown) and
// the local minute of the day, plus a seed of its choice. A day index that
// goes backwards counts as the same day; a monotonic time that goes backwards
// is clamped and blocks spontaneous moments. Any doubt plans nothing.
//
// Call mp_pets_decide only from: keyboard shown (MP_PETS_APPEAR), the commit
// callback (MP_PETS_COMMIT, arg = graphemes), the single idle timer
// (MP_PETS_IDLE), a touch on a cat or its seat (MP_PETS_TAP/HOLD/SEAT/DROP,
// arg = cat) and keyboard hidden (MP_PETS_DISAPPEAR). Never on the key path.
//
// Limits: spontaneous moments (peekaboo) need a token (bucket of 2, +1 every
// 120 s), at most 1 per session (APPEAR..DISAPPEAR) and 3 per local day, and
// never while composing, within 600 ms of a key, while a cat is lifted, while
// dismissing, with VoiceOver/Switch Control/TalkBack, with lightweight effects
// or in quiet/off mode. The greeting is once per local day. A purr earns a
// play at most once per cat per 8 s and 12 times per cat a day; 2 duets a day.
// Plays are counted but never change the level (the 0.8 level rule is kept).
//
// Persistence: mp_pets_to_bytes gives MP_PETS_STATE_BYTES (2884) bytes: fixed
// length, little endian, versioned, checksummed, no text. Flush under a file
// lock: disk = mp_pets_from_bytes(file); mp_pets_take_delta(live, d);
// mp_pets_apply_delta(disk, d); mp_pets_to_bytes(live) -> mp_pets_merge(disk);
// write mp_pets_to_bytes(disk) to a temporary file and rename it over the
// file; mp_pets_merge(live, those bytes). Merge is commutative, associative and
// idempotent; deltas add, so two processes' increments are both kept.
//
// The day's place (format version 2; the length and every offset are those of
// version 1): a PC input method calls mp_pets_reach_place on its batched flush,
// before mp_pets_take_delta, with mp_glyph_place_of_characters of the
// committed characters. Each day keeps 4 bits: the place furthest along the
// road (unknown < the sea < the common places by index < 月 < 月球; see
// crates/meowpuut-pets/src/book.rs). A state where no day has a place is
// written as version 1, byte for byte as before, so the phones (which record
// no place) keep writing and reading version 1. Days recorded before version 2
// read as MP_PETS_PLACE_UNKNOWN from mp_pets_mark_places.
//
// Golden vectors for client tests: Tests/pets-moments.json.
// A handle is used on one thread. NULL handles and pointers are tolerated.
typedef struct MPPets MPPets;

#define MP_PETS_STATE_BYTES 2884
#define MP_PETS_DELTA_BYTES 84

enum { MP_PETS_MIMIMO = 1, MP_PETS_MOMO = 2 };
enum { MP_PETS_APPEAR = 1, MP_PETS_COMMIT = 2, MP_PETS_IDLE = 3, MP_PETS_TAP = 4,
       MP_PETS_HOLD = 5, MP_PETS_SEAT = 6, MP_PETS_DROP = 7, MP_PETS_DISAPPEAR = 8 };
// MPPetsAmbience.flags. GLASS_SEAT: the cats sit behind the glass bar with the
// cut-out mask (sinking works); otherwise peekaboo is a fade. EDGES: edge
// seating (resting poses apply). REDUCE_TRANSPARENCY also covers Increase Contrast.
enum { MP_PETS_COMPOSING = 1, MP_PETS_LIFTED = 2, MP_PETS_DISMISSING = 4, MP_PETS_ASSISTIVE = 8,
       MP_PETS_LIGHTWEIGHT = 16, MP_PETS_REDUCE_MOTION = 32, MP_PETS_REDUCE_TRANSPARENCY = 64,
       MP_PETS_GLASS_SEAT = 128, MP_PETS_EDGES = 256, MP_PETS_FESTIVAL = 512 };
// Quiet: only what the user starts, plus greeting and doze. Off: no plans
// (events still count). An unknown mode acts as off.
enum { MP_PETS_MODE_FULL = 0, MP_PETS_MODE_QUIET = 1, MP_PETS_MODE_OFF = 2 };
// MPPetsPlan.moment.
//   HELLO 0.9 s: Momo waves, Mimimo reaches a beat later.
//   PURR up to 4 s: Mimimo sleep / Momo happy (until momo_sleep exists), breathing 2.6 s.
//   PEEKABOO: sink (0.28 s; fade 0.25 s), surface after delay_ms or on SEAT.
//   FOUND 0.35 s happy. DOZE: a state until a key or touch (0.3 s stretch).
//   DUET 0.6 s: Momo jump with Mimimo happy. FLOW: rim glow 0 -> 0.12 over 3 s.
// Any moment yields within 0.18 s of a key press (client side).
enum { MP_PETS_HELLO = 1, MP_PETS_PURR = 2, MP_PETS_PEEKABOO = 3, MP_PETS_FOUND = 4,
       MP_PETS_DOZE = 5, MP_PETS_DUET = 6, MP_PETS_FLOW = 7 };
enum { MP_PETS_STYLE_MOTION = 0, MP_PETS_STYLE_FADE = 1 };
enum { MP_PETS_RIPPLE_NONE = 0, MP_PETS_RIPPLE_SOFT = 1, MP_PETS_RIPPLE_LINE = 2 };
// COMPLETED also covers the user ending it (finger lifted from a purr).
// INTERRUPTED: typing, a drag or the keyboard leaving. CANCELLED: never shown.
enum { MP_PETS_COMPLETED = 0, MP_PETS_INTERRUPTED = 1, MP_PETS_CANCELLED = 2 };
enum { MP_PETS_OK = 0, MP_PETS_FRESH = 1, MP_PETS_CORRUPT = 2, MP_PETS_UNKNOWN_VERSION = 3 };
enum { MP_PETS_REST_KEEP = 0, MP_PETS_REST_EDGE_REST = 1, MP_PETS_REST_EDGE_PEEK = 2,
       MP_PETS_REST_EDGE_LOUNGE = 3, MP_PETS_REST_SLEEP = 4 };
#define MP_PETS_NEVER UINT32_MAX
// mp_pets_mark_places: a day whose place is not known (recorded before places were kept).
#define MP_PETS_PLACE_UNKNOWN 255

typedef struct {
    uint64_t mono_ms;
    uint32_t day;
    uint32_t minute;
} MPPetsClock;          // 16 bytes

typedef struct {
    uint32_t flags;     // MP_PETS_COMPOSING ...
    uint32_t quiet_ms;  // since the last key press; UINT32_MAX when none
    uint32_t mode;      // MP_PETS_MODE_*
    uint32_t cats;      // cats on screen, MP_PETS_MIMIMO | MP_PETS_MOMO
} MPPetsAmbience;       // 16 bytes

typedef struct {
    uint32_t token;     // for mp_pets_resolve; never 0
    uint8_t moment;     // MP_PETS_HELLO ...
    uint8_t who;        // cat bits
    uint8_t style;      // MP_PETS_STYLE_*
    uint8_t ripple;     // MP_PETS_RIPPLE_*
    uint32_t duration_ms;
    uint32_t delay_ms;  // peekaboo: surface by itself after this long
} MPPetsPlan;           // 16 bytes

typedef struct {
    uint32_t day;       // local day index
    uint8_t size;       // committed words band 0-4
    uint8_t who;        // cat bits
    uint8_t part;       // 1 << part: 0 dawn, 1 day, 2 evening, 3 night, 4 late night
    uint8_t reserved;
} MPPetsMark;           // 8 bytes

typedef struct {
    uint32_t level;     // 0-100
    uint32_t graphemes_to_next;
    uint32_t contacts_to_next;
    uint32_t reserved;
    uint64_t pets;
    uint64_t falls;
    uint64_t plays;     // rewarded moments; not part of the level
} MPPetsProgress;       // 40 bytes

// Always returns a handle: NULL, empty, damaged or unknown-version data start
// fresh; *status (may be NULL) is MP_PETS_OK, _FRESH, _CORRUPT or _UNKNOWN_VERSION.
MPPets *mp_pets_from_bytes(const uint8_t *data, size_t size, int *status);
void mp_pets_free(MPPets *pets);
// Returns 1 and writes *plan, or 0 for no plan (also for invalid arguments).
int mp_pets_decide(MPPets *pets, uint32_t trigger, uint32_t arg, const MPPetsAmbience *ambience,
                   const MPPetsClock *clock, uint64_t seed, MPPetsPlan *plan);
// Returns the cat bits that earned a play; 0 for unknown or stale tokens.
uint32_t mp_pets_resolve(MPPets *pets, uint32_t token, uint32_t outcome, const MPPetsClock *clock);
// Delay for the single idle timer (0: fire now), or MP_PETS_NEVER.
uint32_t mp_pets_idle_delay_ms(const MPPets *pets, const MPPetsAmbience *ambience, const MPPetsClock *clock);
// Resting pose on appearance (MP_PETS_REST_*): edge seating only, not during festivals.
uint32_t mp_pets_rest_pose(uint32_t pet, const MPPetsAmbience *ambience, uint32_t minute);
// Writes MP_PETS_STATE_BYTES when capacity allows; returns MP_PETS_STATE_BYTES (0 for NULL).
size_t mp_pets_to_bytes(const MPPets *pets, uint8_t *out, size_t capacity);
// Moves the unflushed increments into out and clears them, only when capacity
// allows; returns MP_PETS_DELTA_BYTES (0 for NULL).
size_t mp_pets_take_delta(MPPets *pets, uint8_t *out, size_t capacity);
// 1 when applied/merged; 0 (state unchanged) for invalid bytes.
int mp_pets_apply_delta(MPPets *pets, const uint8_t *data, size_t size);
int mp_pets_merge(MPPets *pets, const uint8_t *data, size_t size);
// Old per-platform counters (iOS petAffinity.v1, Android committed_graphemes/pets_*/falls_*),
// merged with max so importing twice changes nothing.
int mp_pets_import_legacy(MPPets *pets, uint64_t committed_graphemes, uint64_t mimimo_pets,
                          uint64_t mimimo_falls, uint64_t momo_pets, uint64_t momo_falls);
// Clears the records and raises the epoch; flush afterwards instead of only deleting the file.
void mp_pets_clear(MPPets *pets);
// Writes the fields fitting in info_size; 0 for invalid arguments.
int mp_pets_progress(const MPPets *pets, uint32_t pet, MPPetsProgress *info, size_t info_size);
// Copies up to capacity marks, oldest day first; returns the number of marks (at most 400).
size_t mp_pets_marks(const MPPets *pets, MPPetsMark *out, size_t capacity);
// The journey had got to place (a place index 0-14, mp_glyph_place_of_characters)
// on the clock's local day. On the batched flush only. 1, or 0 with nothing
// recorded for NULL, a place past 14 or an unknown day.
int mp_pets_reach_place(MPPets *pets, const MPPetsClock *clock, uint32_t place);
// The place of up to capacity marks, in mp_pets_marks order: a place index 0-14
// or MP_PETS_PLACE_UNKNOWN. Returns the number of marks (at most 400).
size_t mp_pets_mark_places(const MPPets *pets, uint8_t *out, size_t capacity);

// ---------------------------------------------------------------------------
// Desk pets: the IME pulse, the desk-pet core and the Steam achievements
// (crates/meowpuut-pets desk.rs, pulse.rs, achievements.rs). For the macOS
// shell (Swift), the Windows shell (C++), both input methods and the companion
// app. Not for the iOS keyboard or Android.
//
// ---- Pulse (mp_pulse_*) --------------------------------------------------
// The only thing the input method tells the desk-pet process on the key path:
// 36 fixed bytes (little endian, magic 9C B0, FNV-1a checksum) with running
// counters (keys, commits, graphemes), the screen, and the composition origin
// quantized to an 8 pt grid plus two bits that pick one of four fixed-size
// candidate keep-out boxes. Never text, never the exact caret, never the
// candidate window's size. The IME only encodes (mp_pulse_origin_measure to
// quantize, then mp_pulse_encode, seq +1 per write); the pet process passes the
// received bytes to mp_desk_step, or decodes them with mp_pulse_decode. A torn
// read of the Windows shared slot fails the checksum: MP_PULSE_E_CORRUPT, wait
// for the next pulse. The functions keep no state and are thread-safe.
//
// ---- Desk (mp_desk_*) ----------------------------------------------------
// The deterministic world and behaviour core of the pet process: where each
// cat is, which pose it wears and when it next needs looking at. The shell
// measures the world, forwards input and draws; it crosses this boundary once
// per update with mp_desk_step: the world, the pulses and the events since the
// last step go in; both cats' poses, the schedule and the events taken come out.
//
// Units: desktop points, y down (the union of the screens; the menu bar and
// the Dock are inside it). Angles in degrees, clockwise. Time is MPPetsClock:
// monotonic ms (systemUptime / QueryUnbiasedInterruptTime; never wall time),
// the local day index (days since 1970-01-01) and the local minute of the day.
// The core reads no clock, randomness or file; a seed makes it reproducible. A
// monotonic time that goes backwards is clamped.
//
// Threading: one MPDesk handle is used on one thread (the shell's main thread);
// every function tolerates NULL. All memory is caller-owned: arrays are read
// only during the call and nothing the core returns points into its memory.
// Only mp_desk_create allocates (the opaque handle).
//
// The shell's loop: after each wake call mp_desk_step; draw every display frame
// while MP_DESK_OUT_FRAMES is set, else arm one timer for wake_at_ms (when
// MP_DESK_OUT_HAS_WAKE) and none otherwise; sample the pointer at the tier's
// rate (OFF: not at all, DROWSY: 500 ms, AWAKE: 100 ms), reporting it as
// MP_DESK_EV_POINTER. Never call faster than the schedule asks.
//
// Input events (MPDeskEvent; cat = MP_PETS_MIMIMO or MP_PETS_MOMO):
//   POINTER   x y, arg = button down      PRESS/DRAG  cat x y   RELEASE cat
//   PET cat   SEAT_TAP x y   NOTICE cat, x = cursor x (rested 250 ms on a cat)
//   CARD cat (double click)  OUT cat, arg 1 = come out, 0 = go home
//   HIDDEN arg 1/0 (full screen, a game, put away)  IDLE arg = system idle ms
// Order within one step: world, pulses, events, update.
//
// Limits per step: MP_DESK_MAX_GROUNDS 256, MP_DESK_MAX_SIDES 64,
// MP_DESK_MAX_PULSES 64, MP_DESK_MAX_EVENTS 256; a larger count is
// MP_DESK_E_ARG and nothing changes. The core also drops non-finite numbers.
//
// Versioning: struct_size (input) and out_size (output) say how big the
// caller's structs are; smaller than this version's is MP_DESK_E_SIZE and
// nothing changes, larger is accepted (unknown tail bytes are left alone).
// The sizes below are for 64-bit targets (pointers are 8 bytes).
//
// Golden vectors for shell tests: Tests/pets-desk.json (replayed by the core's
// own tests); mp_desk_enum_name gives the core's name() of each enum value.
typedef struct MPDesk MPDesk;

#define MP_PULSE_BYTES 36
#define MP_DESK_INPUT_BYTES 160
#define MP_DESK_OUTPUT_BYTES 168
#define MP_DESK_MAX_GROUNDS 256
#define MP_DESK_MAX_SIDES 64
#define MP_DESK_MAX_PULSES 64
#define MP_DESK_MAX_EVENTS 256

// Pulse flags, MPPulse.flags.
enum { MP_PULSE_COMPOSING = 1, MP_PULSE_ORIGIN = 2, MP_PULSE_EXPANDED = 4, MP_PULSE_ABOVE = 8 };
// Pulse status. ARG: NULL pointer or short buffer. CORRUPT: wrong length, magic
// or checksum. VERSION: a format version this build does not know.
enum { MP_PULSE_OK = 0, MP_PULSE_E_ARG = -1, MP_PULSE_E_CORRUPT = -2, MP_PULSE_E_VERSION = -3 };
// Desk status. NULL: NULL handle or required pointer. SIZE: struct_size/out_size
// too small. ARG: invalid enum, count over its limit or NULL array with a count.
// DATA: damaged state bytes (adopt). PANIC: an internal failure was contained;
// free the handle and create a new one.
enum { MP_DESK_OK = 0, MP_DESK_E_NULL = -1, MP_DESK_E_SIZE = -2, MP_DESK_E_ARG = -3,
       MP_DESK_E_DATA = -4, MP_DESK_E_PANIC = -5 };

// MPDeskSettings.
enum { MP_DESK_MODE_FULL = 0, MP_DESK_MODE_QUIET = 1, MP_DESK_MODE_OFF = 2 };
enum { MP_DESK_REDUCE_MOTION = 1 };
// TYPING_SPLIT (the default, "walk with typing" on): on the first key Momo moves
// onto the candidate glass (drawn by the IME) and Mimimo walks along the top
// edge of the window you type in; if she cannot get there she joins the glass.
// TYPING_GLASS: both on the glass. Cats on the glass drop back to the desk
// beneath the candidate window 8 s after the last key.
enum { MP_DESK_TYPING_SPLIT = 0, MP_DESK_TYPING_GLASS = 1 };
// MPDeskSettings.art, per cat: what the skin can draw. Without WALK the cats hop
// from place to place (locomotion[] = HOP). The clay cats as they ship are
// SLEEP|PEEK|SIDE (4+32+64 = 100), the pixel cats LOAF|SLEEP|BACK|WALK|PEEK (61).
enum { MP_DESK_ART_LOAF = 1, MP_DESK_ART_GROOM = 2, MP_DESK_ART_SLEEP = 4, MP_DESK_ART_BACK = 8,
       MP_DESK_ART_WALK = 16, MP_DESK_ART_PEEK = 32, MP_DESK_ART_SIDE = 64 };
// World. A ground is a horizontal segment a cat can stand on: the bottom of a
// screen (FLOOR), the Dock or taskbar (SHELF), a window's top edge (EDGE), the
// cats' home in the companion app (HOME). Grounds on one line that touch form
// one walkable span. Cats keep their ground by id across measurements, ride
// along when its owner's ox moves and fall when it is gone. BEHIND: a cat can hide
// behind it. PEEK_ONLY: under the window you are using. owner is a window id the
// shell chooses (0: none), never a title or an app name.
enum { MP_DESK_GROUND_FLOOR = 0, MP_DESK_GROUND_SHELF = 1, MP_DESK_GROUND_EDGE = 2, MP_DESK_GROUND_HOME = 3 };
enum { MP_DESK_GROUND_BEHIND = 1, MP_DESK_GROUND_PEEK_ONLY = 2 };
// MPDeskInput.flags. Send the world only when it changed; the cats keep the last one.
enum { MP_DESK_WORLD_SET = 1 };
// MPDeskEvent.kind.
enum { MP_DESK_EV_POINTER = 1, MP_DESK_EV_PRESS = 2, MP_DESK_EV_DRAG = 3, MP_DESK_EV_RELEASE = 4,
       MP_DESK_EV_PET = 5, MP_DESK_EV_SEAT_TAP = 6, MP_DESK_EV_NOTICE = 7, MP_DESK_EV_CARD = 8,
       MP_DESK_EV_OUT = 9, MP_DESK_EV_HIDDEN = 10, MP_DESK_EV_IDLE = 11 };
// MPDeskEventOut.kind: what the shell records or counts (none carries text).
//   PETTED cat (counts toward the level, at most once per cat per 2 s); PURR cat;
//   FOUND cat; DUET; DROP cat, arg 1 = landed on a window's top edge; MOMENT
//   (a spontaneous moment spent the daily allowance); HELLO (the day's greeting);
//   STEP (one step with your typing); HOME/GLASS/ROOF/RODE cat.
// Feed PETTED/DROP/PURR/FOUND/DUET to the ledger (mp_pets_*) as the rules there say.
enum { MP_DESK_OUT_PETTED = 1, MP_DESK_OUT_PURR = 2, MP_DESK_OUT_FOUND = 3, MP_DESK_OUT_DUET = 4,
       MP_DESK_OUT_DROP = 5, MP_DESK_OUT_MOMENT = 6, MP_DESK_OUT_HELLO = 7, MP_DESK_OUT_STEP = 8,
       MP_DESK_OUT_HOME = 9, MP_DESK_OUT_GLASS = 10, MP_DESK_OUT_ROOF = 11, MP_DESK_OUT_RODE = 12 };
// MPDeskCat.flags.
enum { MP_DESK_CAT_ASLEEP = 1, MP_DESK_CAT_FRESH_STEP = 2, MP_DESK_CAT_FADING = 4 };
// MPDeskOutput.tier / flags / user_state / locomotion[].
enum { MP_DESK_TIER_OFF = 0, MP_DESK_TIER_DROWSY = 1, MP_DESK_TIER_AWAKE = 2 };
enum { MP_DESK_OUT_FRAMES = 1, MP_DESK_OUT_HAS_WAKE = 2, MP_DESK_OUT_IS_HIDDEN = 4 };
enum { MP_DESK_USER_TYPING = 0, MP_DESK_USER_POINTING = 1, MP_DESK_USER_PRESENT = 2, MP_DESK_USER_AWAY = 3 };
enum { MP_DESK_LOCO_WALK = 0, MP_DESK_LOCO_HOP = 1 };
// mp_desk_enum_name groups.
enum { MP_DESK_GROUP_ACT = 0, MP_DESK_GROUP_BODY = 1, MP_DESK_GROUP_POSE = 2,
       MP_DESK_GROUP_FACE = 3, MP_DESK_GROUP_SEAT = 4, MP_DESK_GROUP_REACT = 5 };
//
// Cat state, MPDeskCat. BODY: HOME = in the candidate window (not on the desk),
// GLASS = on the candidate glass while you type (drawn by the IME, pose NONE);
// both mean "draw nothing on the desktop". x/y is the point between the paws.
// POSE is what to draw; the shell maps it to its art (clay, pixel, festival).
// SEAT: BEHIND = only the head and paws over the edge show; SIDE = holding a
// window's side. REACT: why it is reacting (0 none). scale_y >= 0.94, tilt in
// degrees: hints for the clay cats. 'phase' alternates the walk frame.
// MPDeskCat.act (names match desk.rs name(); react 0 = none).
enum { MP_DESK_ACT_SIT = 0, MP_DESK_ACT_LOAF = 1, MP_DESK_ACT_GROOM = 2,
       MP_DESK_ACT_NAP = 3, MP_DESK_ACT_VIEW = 4, MP_DESK_ACT_DAZE = 5,
       MP_DESK_ACT_STROLL = 6, MP_DESK_ACT_HOP = 7, MP_DESK_ACT_PEEK = 8,
       MP_DESK_ACT_VISIT = 9, MP_DESK_ACT_HOME = 10, MP_DESK_ACT_SIDE = 11,
       MP_DESK_ACT_BOOP = 12, MP_DESK_ACT_PEEKABOO = 13, MP_DESK_ACT_TYPING = 14,
       MP_DESK_ACT_YIELD = 15, MP_DESK_ACT_FALL = 16, MP_DESK_ACT_HELD = 17,
       MP_DESK_ACT_THROWN = 18, MP_DESK_ACT_LAND = 19, MP_DESK_ACT_ENTER = 20,
       MP_DESK_ACT_EXIT = 21, MP_DESK_ACT_SLEEP = 22, MP_DESK_ACT_GLASS = 23 };
// MPDeskCat.body (names match desk.rs name(); react 0 = none).
enum { MP_DESK_BODY_HOME = 0, MP_DESK_BODY_GLASS = 1, MP_DESK_BODY_GROUND = 2,
       MP_DESK_BODY_AIR = 3, MP_DESK_BODY_HELD = 4 };
// MPDeskCat.pose (names match desk.rs name(); react 0 = none).
enum { MP_DESK_POSE_NONE = 0, MP_DESK_POSE_SIT = 1, MP_DESK_POSE_LOAF = 2,
       MP_DESK_POSE_GROOM = 3, MP_DESK_POSE_SLEEP = 4, MP_DESK_POSE_BACK = 5,
       MP_DESK_POSE_LOOK = 6, MP_DESK_POSE_WALK = 7, MP_DESK_POSE_TROT = 8,
       MP_DESK_POSE_PEEK = 9, MP_DESK_POSE_REST = 10, MP_DESK_POSE_LOUNGE = 11,
       MP_DESK_POSE_SIDE = 12, MP_DESK_POSE_JUMP = 13, MP_DESK_POSE_AIR = 14,
       MP_DESK_POSE_HAPPY = 15, MP_DESK_POSE_STRETCH = 16, MP_DESK_POSE_WAVE = 17,
       MP_DESK_POSE_PRESS = 18, MP_DESK_POSE_HELD = 19, MP_DESK_POSE_PREP = 20,
       MP_DESK_POSE_LAND = 21 };
// MPDeskCat.face (names match desk.rs name(); react 0 = none).
enum { MP_DESK_FACE_NEUTRAL = 0, MP_DESK_FACE_UP = 1, MP_DESK_FACE_FOCUS = 2,
       MP_DESK_FACE_WIDE = 3, MP_DESK_FACE_LOVE = 4, MP_DESK_FACE_DIZZY = 5,
       MP_DESK_FACE_LEFT = 6 };
// MPDeskCat.seat (names match desk.rs name(); react 0 = none).
enum { MP_DESK_SEAT_TOP = 0, MP_DESK_SEAT_BEHIND = 1, MP_DESK_SEAT_SIDE = 2 };
// MPDeskCat.react (names match desk.rs name(); react 0 = none).
enum { MP_DESK_REACT_NONE = 0, MP_DESK_REACT_COMMIT = 1, MP_DESK_REACT_TAP = 2,
       MP_DESK_REACT_PURR = 3, MP_DESK_REACT_FOUND = 4, MP_DESK_REACT_DUET = 5,
       MP_DESK_REACT_HELLO = 6, MP_DESK_REACT_STRETCH = 7, MP_DESK_REACT_CARD = 8,
       MP_DESK_REACT_BOOP = 9 };

typedef struct {
    uint32_t seq, keys, commits, graphemes, display;  // running counters, see above
    uint32_t flags;     // MP_PULSE_COMPOSING ...
    int16_t origin_x;   // composition origin in 8 pt quanta (floor); valid with MP_PULSE_ORIGIN
    int16_t origin_y;
    uint8_t line;       // line height in quanta, rounded up
    uint8_t reserved[3];
} MPPulse;              // 32 bytes

typedef struct {
    int16_t x, y;
    uint8_t line;
    uint8_t reserved[3];
} MPPulseOrigin;        // 8 bytes

typedef struct {
    uint32_t mode;      // MP_DESK_MODE_*
    uint32_t flags;     // MP_DESK_REDUCE_MOTION; unknown bits ignored
    uint32_t typing;    // MP_DESK_TYPING_*
    uint8_t art[2];     // MP_DESK_ART_* bits, Mimimo then Momo
    uint8_t reserved[2];
    struct { double w, h; } size[2];  // body boxes in points, clamped to 8-512 (default 34x52, 35x52)
} MPDeskSettings;       // 48 bytes

typedef struct {
    uint32_t id;        // stable across measurements
    uint32_t kind;      // MP_DESK_GROUND_*
    double x0, x1;      // x0 <= x1, points
    double y;
    double ox;          // the owner window's x origin
    uint32_t owner;     // window id, 0: none
    uint32_t flags;     // MP_DESK_GROUND_BEHIND | MP_DESK_GROUND_PEEK_ONLY
} MPDeskGround;         // 48 bytes

typedef struct {
    int32_t dir;        // -1: the left side (Mimimo holds it), 1: the right side (Momo)
    uint32_t ground;    // the ground it stands on while holding it
    double stand_x;
} MPDeskSide;           // 16 bytes

typedef struct {
    double out_x, out_y;  // where cats appear when they come out (the menu bar item / tray icon)
    double out_vy;        // their initial vertical speed, pt/s
    double home_x;        // where cats walk to when called home
} MPDeskDoors;          // 32 bytes

typedef struct {
    double x0, x1, top, bottom;  // the union of the screens; thrown cats bounce off it
} MPDeskWalls;          // 32 bytes

typedef struct {
    uint8_t bytes[MP_PULSE_BYTES];  // as the IME wrote them
    uint32_t caret_owner;           // window holding the composition origin, 0: unknown
} MPDeskPulse;          // 40 bytes

typedef struct {
    uint32_t kind;      // MP_DESK_EV_*
    uint32_t cat;       // MP_PETS_MIMIMO or MP_PETS_MOMO where the kind names a cat
    uint32_t arg;
    uint32_t reserved;  // 0
    double x, y;        // points
} MPDeskEvent;          // 32 bytes

typedef struct {
    uint32_t kind;      // MP_DESK_OUT_*
    uint32_t cat;       // MP_PETS_MIMIMO / MP_PETS_MOMO, 0: none
    uint32_t arg;
    uint32_t reserved;
} MPDeskEventOut;       // 16 bytes

typedef struct {
    size_t struct_size;               // sizeof(MPDeskInput); at least MP_DESK_INPUT_BYTES
    uint32_t flags;                   // MP_DESK_WORLD_SET
    uint32_t reserved;
    const MPDeskGround *grounds;      // with WORLD_SET (NULL allowed when the count is 0)
    size_t ground_count;
    const MPDeskSide *sides;          // with WORLD_SET
    size_t side_count;
    MPDeskDoors doors;                // with WORLD_SET
    MPDeskWalls walls;                // with WORLD_SET
    const MPDeskPulse *pulses;        // received since the last step, oldest first
    size_t pulse_count;
    const MPDeskEvent *events;        // since the last step, in order
    size_t event_count;
    MPDeskEventOut *events_out;       // where the core writes the events it took (NULL: dropped)
    size_t events_out_capacity;       // entries
} MPDeskInput;          // 160 bytes

typedef struct {
    uint8_t body, pose, face, seat, act;  // MP_DESK_BODY_* ... see the enums above
    uint8_t react;                        // 0: none, else MP_DESK_REACT_*
    int8_t facing;                        // 1: right, -1: left
    uint8_t phase;                        // walk frame parity
    uint32_t flags;                       // MP_DESK_CAT_*
    uint32_t ground;                      // the ground it stands on, 0: none
    double x, y;                          // between the paws, points
    double sink;                          // 0-1, how far it sank behind its edge
    double scale_x, scale_y, tilt;        // clay hints
} MPDeskCat;            // 64 bytes

typedef struct {
    MPDeskCat cats[2];      // 0: Mimimo, 1: Momo
    uint64_t wake_at_ms;    // monotonic ms of the next discrete change, with MP_DESK_OUT_HAS_WAKE
    uint32_t tier;          // MP_DESK_TIER_*
    uint32_t flags;         // MP_DESK_OUT_*
    uint32_t user_state;    // MP_DESK_USER_*, from timing only
    uint8_t locomotion[2];  // MP_DESK_LOCO_* per cat
    uint8_t reserved[2];
    uint32_t event_count;   // entries written to events_out
    uint32_t events_dropped;   // taken events that did not fit
    uint32_t pulses_rejected;  // pulses that failed to decode and were skipped
    uint32_t reserved2;
} MPDeskOutput;         // 168 bytes

// Quantizes the IME's measurement (points): x and y floor to 8 pt, line height
// rounds up. 1 and writes *out; 0 for a non-finite value or NULL.
int mp_pulse_origin_measure(double x, double y, double line_height, MPPulseOrigin *out);
// Writes MP_PULSE_BYTES and returns it; 0 (nothing written) for NULL or capacity < MP_PULSE_BYTES.
// Origin fields are used only with MP_PULSE_ORIGIN.
size_t mp_pulse_encode(const MPPulse *pulse, uint8_t *out, size_t capacity);
// MP_PULSE_OK (and *out written), or an MP_PULSE_E_* code (*out untouched).
// Exactly MP_PULSE_BYTES are accepted.
int mp_pulse_decode(const uint8_t *data, size_t size, MPPulse *out);

// Both cats start at home in the candidate window; bring them out with
// MP_DESK_EV_OUT. settings NULL: the defaults (clay cats, everything on, seat
// TYPING_SPLIT). NULL for an invalid setting (unknown mode or typing).
MPDesk *mp_desk_create(const MPDeskSettings *settings, uint32_t seed);
void mp_desk_free(MPDesk *desk);
// Mode, Reduce Motion, seat, art, size; takes effect from the next step.
// MP_DESK_OK, _E_NULL or _E_ARG (nothing changed).
int mp_desk_set_settings(MPDesk *desk, const MPPetsClock *clock, const MPDeskSettings *settings);
// Adopts today's shared limits (spontaneous moments, duets, greeting) from the
// ledger: data is the pet state, MP_PETS_STATE_BYTES as mp_pets_to_bytes wrote it.
// Call after loading and after each merge. MP_DESK_OK, _E_NULL or _E_DATA.
int mp_desk_adopt(MPDesk *desk, const uint8_t *data, size_t size);
// One update, see the contract above. input may be NULL (just run). Validates
// first: on any error the desk is unchanged and *out is untouched. A pulse that
// does not decode is skipped and counted in pulses_rejected, not an error.
int mp_desk_step(MPDesk *desk, const MPPetsClock *clock, const MPDeskInput *input,
                 MPDeskOutput *out, size_t out_size);
// The core's name() for an enum value (static UTF-8), NULL when out of range;
// react 0 is "none".
const char *mp_desk_enum_name(uint32_t group, uint32_t value);

// ---- Achievements (mp_achievements_*) --------------------------------------
// FINAL.md section 6.2 as data plus a pure check. The companion app evaluates
// once when it opens, with the merged pet state, the progress counters it keeps
// (every field only grows, persist them next to the ledger) and the API names it
// already knows are unlocked, then sends the entries marked STEAM to Steamworks
// in one batch; the others stay on the device. Only counts, days, places,
// festivals and cat events: no streaks, dates, time limits, speed or content.
// Table strings are static NUL-terminated UTF-8, valid for the life of the
// process; the table never changes at run time, so an index is stable within a
// build (use the API name to persist).
#define MP_ACH_MAX_ALREADY 1024
enum { MP_ACH_HIDDEN = 1, MP_ACH_STEAM = 2, MP_ACH_ENABLED = 4 };  // MPAchievement.flags

typedef struct {
    const char *api;        // stable Steamworks API name
    const char *zh_hant, *zh_hans;      // names
    const char *desc_hant, *desc_hans;  // descriptions
    uint32_t flags;         // MP_ACH_*: hidden until unlocked, send to Steam, can unlock
    uint32_t reserved;
} MPAchievement;        // 48 bytes

typedef struct {
    uint64_t steps;         // steps walked beside the user
    uint32_t places;        // bit i = the journey reached the place with 字景 scene index i (0-11)
    uint32_t festivals;     // distinct festivals met
    uint32_t lifetime_days; // days with typing (the 400-day book is used if larger)
    uint32_t max_day_graphemes;
    uint32_t outings, purrs, rides, caught, found, roof, nose, moved;
    uint32_t cuddles, outfits, scroll_shares;
    uint32_t reserved;
} MPAchievementProgress;  // 72 bytes

size_t mp_achievements_count(void);
// Writes the fields fitting in info_size; 1, or 0 (nothing written) for an
// out-of-range index, NULL out or info_size 0.
int mp_achievements_get(size_t index, MPAchievement *out, size_t info_size);
// Table indices newly unlocked by this state, in table order. already: API
// names known to be unlocked (NULL entries skipped, at most MP_ACH_MAX_ALREADY
// read); progress NULL = all zero. Writes up to capacity indices and returns how
// many were unlocked in all (capacity 0 sizes the buffer). Disabled entries never
// unlock; NULL state returns 0. Calling again with the names extended returns nothing new.
size_t mp_achievements_evaluate(const MPPets *state, const MPAchievementProgress *progress,
                                const char *const *already, size_t already_count,
                                uint32_t *out_indices, size_t capacity);

// Cross-platform zero-PII CRDT sync envelope (3,072 bytes; PC <-> iOS <-> Android).
enum { MP_SYNC_BYTES = 3072 };
size_t mp_sync_bytes(void);
size_t mp_sync_merge(const uint8_t *a, size_t a_len, const uint8_t *b, size_t b_len,
                     uint8_t *out, size_t out_capacity);
int mp_sync_unlocked_bits(const uint8_t *envelope, size_t envelope_len, uint8_t out_bits[16]);

// ---- Activity (mp_activity_*) ---------------------------------------------
// Steam version only, FINAL.md section 11 (時間花在哪裡與好友狀態). Every switch
// is off by default; the IME never calls any of this.
//
// The desk-pet process holds one MPActivity: the time ledger (400 local days x
// 10 categories x active minutes, plus the day parts) and the tracker. With
// 「記錄」 on it steps on every foreground change, on every change of the
// switches (pause, 「記錄」, full screen), when it sees input again after
// wake_after_ms was 0, and again after wake_after_ms otherwise, passing the
// foreground app's bundle id or exe name and display
// name, the system idle seconds and the switches. The identifier is looked up
// in the app table and dropped; the display name is kept in memory only, for
// mp_activity_current. The ledger stores days, category indices, minutes and
// day-part bits: no app names, identifiers, titles, addresses, songs or times.
//
// Counting: a gap between inputs shorter than the idle threshold (3 min; 10 min
// in MEDIA or while FULLSCREEN) is active; time is credited up to the last input the idle seconds
// reveal, in whole minutes, to the local day and part of the step. Nothing
// counts without MP_ACTIVITY_RECORDING, while PAUSED, for a hidden app or with
// no app. A monotonic clock that goes backwards, or steps further apart than the
// threshold, starts a new run (nothing is counted twice); a day that goes
// backwards is the same day.
//
// Storage: mp_activity_to_bytes is always MP_ACTIVITY_STATE_BYTES (12,824),
// versioned little-endian with a checksum; damaged or unknown data loads as a
// fresh ledger. Flush like the pet ledger: lock the file, read it,
// mp_activity_apply_delta the delta from mp_activity_take_delta, mp_activity_merge
// this handle's bytes, write a temporary file, rename, then mp_activity_merge the
// result back. Merge is commutative, associative and idempotent; clear raises
// the epoch so older copies cannot bring days back; "keep N days" moves a floor
// that merges cannot undo.
//
// Friends (companion app): mp_activity_presence turns an MPActivityCurrent and
// the switches into MP_ACTIVITY_PRESENCE_CLEAR (ClearRichPresence) or four
// pairs for SetRichPresence: steam_display (a token of
// crates/meowpuut-activity/steam/rich_presence.vdf, uploaded under Steamworks
// Community > Rich Presence), kind (category code, "focus" or "idle"), app
// and track. Set all four every time: an empty value deletes a key set earlier.
// Steam's reserved key "status" (shown raw in "view game info") is never set.
// Full screen and games show only focus; paused, hidden apps and idle show idle.
// app and track are cleaned (control, bidi and invisible characters removed,
// whitespace collapsed) and cut so the line fits 20 CJK characters in every
// language, and to 255 bytes.
typedef struct MPActivity MPActivity;

#define MP_ACTIVITY_STATE_BYTES 12824
#define MP_ACTIVITY_DELTA_BYTES 140
#define MP_ACTIVITY_DAYS 400
#define MP_ACTIVITY_CATEGORIES 10
#define MP_ACTIVITY_MAX_RULES 256
#define MP_ACTIVITY_TEXT_BYTES 256
#define MP_ACTIVITY_KEY_BYTES 16
// MPActivityInput on 64-bit targets (smaller on 32-bit ones; pass sizeof).
#define MP_ACTIVITY_INPUT_BYTES 48
#define MP_ACTIVITY_STEP_OUT_BYTES 16
#define MP_ACTIVITY_CURRENT_BYTES 272
#define MP_ACTIVITY_PRESENCE_BYTES 1096

// Categories (stored values; mp_activity_category_code gives the ASCII codes
// write, code, design, web, chat, media, game, learn, office, other).
enum { MP_ACTIVITY_CAT_WRITE = 0, MP_ACTIVITY_CAT_CODE = 1, MP_ACTIVITY_CAT_DESIGN = 2,
       MP_ACTIVITY_CAT_WEB = 3, MP_ACTIVITY_CAT_CHAT = 4, MP_ACTIVITY_CAT_MEDIA = 5,
       MP_ACTIVITY_CAT_GAME = 6, MP_ACTIVITY_CAT_LEARN = 7, MP_ACTIVITY_CAT_OFFICE = 8,
       MP_ACTIVITY_CAT_OTHER = 9 };
// Rule target / classify result "not recorded"; category field when there is none.
enum { MP_ACTIVITY_HIDDEN = 254, MP_ACTIVITY_NO_CATEGORY = 255 };
// Status. OK/FRESH/CORRUPT/UNKNOWN_VERSION: mp_activity_from_bytes (*status).
// NULL: NULL handle or required pointer. SIZE: struct_size/out_size too small.
// ARG: invalid value, count over its limit, NULL array with a count, or text
// that is not UTF-8. PANIC: an internal failure was contained; free the handle
// and load it again. On any error nothing is changed and *out is untouched.
enum { MP_ACTIVITY_OK = 0, MP_ACTIVITY_FRESH = 1, MP_ACTIVITY_CORRUPT = 2,
       MP_ACTIVITY_UNKNOWN_VERSION = 3, MP_ACTIVITY_E_NULL = -1, MP_ACTIVITY_E_SIZE = -2,
       MP_ACTIVITY_E_ARG = -3, MP_ACTIVITY_E_PANIC = -5 };
// MPActivityInput.flags (unknown bits ignored); FULLSCREEN also in MPActivityCurrent.flags.
enum { MP_ACTIVITY_RECORDING = 1, MP_ACTIVITY_FULLSCREEN = 2, MP_ACTIVITY_PAUSED = 4 };
// MPActivityStepOut.state / MPActivityCurrent.state.
enum { MP_ACTIVITY_NOW_OFF = 0, MP_ACTIVITY_NOW_PAUSED = 1, MP_ACTIVITY_NOW_IDLE = 2,
       MP_ACTIVITY_NOW_HIDDEN = 3, MP_ACTIVITY_NOW_ACTIVE = 4 };
// MPActivityShare.flags and .until ("1 hour": MONO with the time it was turned
// on + 3600000; "today": DAY with the local day).
enum { MP_ACTIVITY_SHARE = 1, MP_ACTIVITY_SHOW_APP = 2, MP_ACTIVITY_SHOW_TRACK = 4 };
enum { MP_ACTIVITY_UNTIL_TURNED_OFF = 0, MP_ACTIVITY_UNTIL_MONO = 1, MP_ACTIVITY_UNTIL_DAY = 2 };
// MPActivityPresence.action.
enum { MP_ACTIVITY_PRESENCE_CLEAR = 0, MP_ACTIVITY_PRESENCE_SET = 1 };

typedef struct {
    const char *id;     // bundle id or exe name, NUL-terminated UTF-8, any case
    uint32_t target;    // MP_ACTIVITY_CAT_* or MP_ACTIVITY_HIDDEN
    uint32_t reserved;  // 0
} MPActivityRule;       // 16 bytes on 64-bit

typedef struct {
    size_t struct_size;     // sizeof(MPActivityInput); at least MP_ACTIVITY_INPUT_BYTES
    MPPetsClock clock;      // now
    const char *app_id;     // foreground bundle id or exe name (a Windows path is accepted);
                            // NULL or "": none. Read during the call only.
    const char *app_name;   // its display name, NULL: none
    uint32_t idle_seconds;  // since the last keyboard or pointer input, measured now
    uint32_t flags;         // MP_ACTIVITY_RECORDING | _FULLSCREEN | _PAUSED
} MPActivityInput;      // 48 bytes on 64-bit

typedef struct {
    uint32_t state;          // MP_ACTIVITY_NOW_*
    uint32_t category;       // MP_ACTIVITY_CAT_* when ACTIVE, else MP_ACTIVITY_NO_CATEGORY
    uint32_t minutes;        // whole minutes this step added to the ledger
    uint32_t wake_after_ms;  // step again after this long; 0: no timer needed
} MPActivityStepOut;    // 16 bytes

typedef struct {
    uint32_t state;      // MP_ACTIVITY_NOW_*
    uint32_t category;   // MP_ACTIVITY_CAT_* when ACTIVE, else MP_ACTIVITY_NO_CATEGORY
    uint32_t flags;      // MP_ACTIVITY_FULLSCREEN
    uint32_t reserved;   // 0
    char app[MP_ACTIVITY_TEXT_BYTES];  // display name, NUL-terminated UTF-8; "" unless ACTIVE
} MPActivityCurrent;    // 272 bytes, no pointers (can cross the IPC as is)

typedef struct {
    uint32_t flags;          // MP_ACTIVITY_SHARE | _SHOW_APP | _SHOW_TRACK
    uint32_t until;          // MP_ACTIVITY_UNTIL_*
    uint64_t until_value;    // monotonic ms (exclusive) or local day
    const char *track;       // song now playing, NUL-terminated UTF-8, NULL: none; read during the call only
} MPActivityShare;      // 24 bytes on 64-bit

typedef struct {
    uint32_t action;         // MP_ACTIVITY_PRESENCE_*
    uint32_t pair_count;     // 4 with SET, 0 with CLEAR
    char keys[4][MP_ACTIVITY_KEY_BYTES];     // "steam_display", "kind", "app", "track"
    char values[4][MP_ACTIVITY_TEXT_BYTES];  // NUL-terminated UTF-8; "" deletes the key
} MPActivityPresence;   // 1096 bytes

typedef struct {
    uint32_t day;                              // local day index
    uint16_t minutes[MP_ACTIVITY_CATEGORIES];  // active minutes by MP_ACTIVITY_CAT_*
    uint8_t parts[MP_ACTIVITY_CATEGORIES];     // day parts by category, 1 << part (see MPPetsMark)
    uint8_t reserved[2];
} MPActivityDay;        // 36 bytes

// Always returns a handle (fresh for NULL, empty, damaged or unknown-version
// data; *status says which). Recording starts off.
MPActivity *mp_activity_from_bytes(const uint8_t *data, size_t size, int *status);
void mp_activity_free(MPActivity *activity);
// Writes MP_ACTIVITY_STATE_BYTES when capacity is enough; returns that size (0 for NULL).
size_t mp_activity_to_bytes(const MPActivity *activity, uint8_t *out, size_t capacity);
// Moves the minutes added since the last call into out (MP_ACTIVITY_DELTA_BYTES)
// when capacity is enough; returns that size (0 for NULL).
size_t mp_activity_take_delta(MPActivity *activity, uint8_t *out, size_t capacity);
// 1, or 0 when the bytes are not a valid delta / ledger.
int mp_activity_apply_delta(MPActivity *activity, const uint8_t *data, size_t size);
int mp_activity_merge(MPActivity *activity, const uint8_t *data, size_t size);
// Clears every day and raises the epoch (with 「清除貓咪紀錄」); flush afterwards.
void mp_activity_clear(MPActivity *activity);
// days: 0 = all 400, else 1-400 (the app offers 90); prunes against today.
// MP_ACTIVITY_OK, _E_NULL or _E_ARG.
int mp_activity_set_keep_days(MPActivity *activity, uint32_t days, uint32_t today);
uint32_t mp_activity_keep_days(const MPActivity *activity);
// Days oldest first; writes up to capacity and returns how many there are.
size_t mp_activity_days(const MPActivity *activity, MPActivityDay *out, size_t capacity);
// The user's overrides, applied before the built-in table (copied; at most
// MP_ACTIVITY_MAX_RULES). MP_ACTIVITY_OK, _E_NULL or _E_ARG.
int mp_activity_set_rules(MPActivity *activity, const MPActivityRule *rules, size_t count);
// MP_ACTIVITY_CAT_* (unknown or NULL id: OTHER) or MP_ACTIVITY_HIDDEN; _E_ARG
// for invalid rules or an id that is not UTF-8.
int mp_activity_classify(const char *id, const MPActivityRule *rules, size_t count);
// "write" ... "other" (static), NULL when out of range.
const char *mp_activity_category_code(uint32_t category);
// One tracker step, see above. *out written only on MP_ACTIVITY_OK.
int mp_activity_step(MPActivity *activity, const MPActivityInput *input,
                     MPActivityStepOut *out, size_t out_size);
// What the status line may show now (for the companion app).
int mp_activity_current(const MPActivity *activity, MPActivityCurrent *out, size_t out_size);
// The rich presence for current, the switches and the clock. *out written only on OK.
int mp_activity_presence(const MPActivityCurrent *current, const MPActivityShare *share,
                         const MPPetsClock *clock, MPActivityPresence *out, size_t out_size);

#ifdef MEOWPUUT_GLYPH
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
    MPS_E_TOO_MANY_SKINS = 19,    // 12 skins installed already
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
#endif // MEOWPUUT_SKIN

#ifdef __cplusplus
}
#endif

#endif
