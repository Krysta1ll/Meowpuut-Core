// C test of the activity ABI (ledger, tracker, presence) against include/meowpuut.h.
// Built and run by tests/activity_abi.rs; exits non-zero on the first failed check.
#include "../include/meowpuut.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(cond)                                                                      \
    do {                                                                                 \
        if (!(cond)) {                                                                   \
            fprintf(stderr, "%s:%d: check failed: %s\n", __FILE__, __LINE__, #cond);     \
            return 1;                                                                    \
        }                                                                                \
    } while (0)

_Static_assert(sizeof(MPActivityStepOut) == MP_ACTIVITY_STEP_OUT_BYTES, "MPActivityStepOut");
_Static_assert(sizeof(MPActivityCurrent) == MP_ACTIVITY_CURRENT_BYTES, "MPActivityCurrent");
_Static_assert(sizeof(MPActivityPresence) == MP_ACTIVITY_PRESENCE_BYTES, "MPActivityPresence");
_Static_assert(sizeof(MPActivityDay) == 36, "MPActivityDay");
#if UINTPTR_MAX == 0xFFFFFFFFFFFFFFFFu
_Static_assert(sizeof(MPActivityInput) == MP_ACTIVITY_INPUT_BYTES, "MPActivityInput");
_Static_assert(sizeof(MPActivityRule) == 16, "MPActivityRule");
_Static_assert(sizeof(MPActivityShare) == 24, "MPActivityShare");
#endif

// 1 when `needle` occurs in the bytes (memmem is not standard C).
static int contains(const uint8_t *hay, size_t n, const char *needle) {
    size_t k = strlen(needle);
    for (size_t i = 0; k <= n && i <= n - k; i++) {
        if (memcmp(hay + i, needle, k) == 0) return 1;
    }
    return 0;
}

static MPActivityInput step_input(uint64_t minute, const char *id, const char *name, uint32_t flags) {
    MPActivityInput in;
    memset(&in, 0, sizeof in);
    in.struct_size = sizeof in;
    in.clock.mono_ms = minute * 60000u;
    in.clock.day = 20416;
    in.clock.minute = (uint32_t)(1260 + minute);  // 21:00, night
    in.app_id = id;
    in.app_name = name;
    in.idle_seconds = 0;
    in.flags = flags;
    return in;
}

static int tracker_and_ledger(void) {
    int status = 99;
    MPActivity *a = mp_activity_from_bytes(NULL, 0, &status);
    CHECK(a != NULL && status == MP_ACTIVITY_FRESH);
    MPActivityRule rule = {"Weixin.exe", MP_ACTIVITY_HIDDEN, 0};
    CHECK(mp_activity_set_rules(a, &rule, 1) == MP_ACTIVITY_OK);

    // Twenty minutes of music with a 9-minute pause: media keeps counting.
    MPActivityStepOut out;
    uint32_t total = 0;
    for (uint64_t m = 0; m <= 20; m++) {
        MPActivityInput in = step_input(m, "Spotify.exe", "Spotify", MP_ACTIVITY_RECORDING);
        in.idle_seconds = (m >= 5 && m < 14) ? (uint32_t)(m - 4) * 60u : 0u;
        CHECK(mp_activity_step(a, &in, &out, sizeof out) == MP_ACTIVITY_OK);
        total += out.minutes;
    }
    CHECK(total == 20);
    CHECK(out.state == MP_ACTIVITY_NOW_ACTIVE && out.category == MP_ACTIVITY_CAT_MEDIA);
    CHECK(out.wake_after_ms == 60000);

    MPActivityCurrent cur;
    CHECK(mp_activity_current(a, &cur, sizeof cur) == MP_ACTIVITY_OK);
    CHECK(cur.state == MP_ACTIVITY_NOW_ACTIVE && strcmp(cur.app, "Spotify") == 0);

    // The hidden app: nothing counts after the switch, and no name.
    MPActivityInput in = step_input(21, "WEIXIN.EXE", "微信", MP_ACTIVITY_RECORDING);
    CHECK(mp_activity_step(a, &in, &out, sizeof out) == MP_ACTIVITY_OK);
    CHECK(out.minutes == 1 && out.state == MP_ACTIVITY_NOW_HIDDEN);
    in = step_input(30, "WEIXIN.EXE", "微信", MP_ACTIVITY_RECORDING);
    CHECK(mp_activity_step(a, &in, &out, sizeof out) == MP_ACTIVITY_OK);
    CHECK(out.minutes == 0 && out.category == MP_ACTIVITY_NO_CATEGORY && out.wake_after_ms == 0);
    CHECK(mp_activity_current(a, &cur, sizeof cur) == MP_ACTIVITY_OK && cur.app[0] == 0);

    // Round trip.
    uint8_t *bytes = malloc(MP_ACTIVITY_STATE_BYTES);
    CHECK(bytes != NULL);
    CHECK(mp_activity_to_bytes(a, NULL, 0) == MP_ACTIVITY_STATE_BYTES);
    CHECK(mp_activity_to_bytes(a, bytes, MP_ACTIVITY_STATE_BYTES) == MP_ACTIVITY_STATE_BYTES);
    CHECK(!contains(bytes, MP_ACTIVITY_STATE_BYTES, "potify"));
    CHECK(!contains(bytes, MP_ACTIVITY_STATE_BYTES, "eixin"));
    MPActivity *b = mp_activity_from_bytes(bytes, MP_ACTIVITY_STATE_BYTES, &status);
    CHECK(status == MP_ACTIVITY_OK);
    MPActivityDay days[2];
    CHECK(mp_activity_days(b, NULL, 0) == 1);
    CHECK(mp_activity_days(b, days, 2) == 1);
    CHECK(days[0].day == 20416 && days[0].minutes[MP_ACTIVITY_CAT_MEDIA] == 21);
    CHECK(days[0].parts[MP_ACTIVITY_CAT_MEDIA] == (1u << 3));  // night

    // Two processes flushing deltas: minutes add.
    uint8_t delta[MP_ACTIVITY_DELTA_BYTES];
    CHECK(mp_activity_take_delta(a, delta, sizeof delta) == MP_ACTIVITY_DELTA_BYTES);
    CHECK(mp_activity_apply_delta(b, delta, sizeof delta) == 1);
    CHECK(mp_activity_days(b, days, 1) == 1 && days[0].minutes[MP_ACTIVITY_CAT_MEDIA] == 42);
    CHECK(mp_activity_merge(b, bytes, MP_ACTIVITY_STATE_BYTES) == 1);
    CHECK(mp_activity_days(b, days, 1) == 1 && days[0].minutes[MP_ACTIVITY_CAT_MEDIA] == 42);
    CHECK(mp_activity_apply_delta(b, bytes, MP_ACTIVITY_STATE_BYTES) == 0);
    CHECK(mp_activity_merge(b, delta, sizeof delta) == 0);

    // Damage is caught.
    bytes[200] ^= 0x10;
    mp_activity_free(mp_activity_from_bytes(bytes, MP_ACTIVITY_STATE_BYTES, &status));
    CHECK(status == MP_ACTIVITY_CORRUPT);
    mp_activity_free(mp_activity_from_bytes(bytes, 10, &status));
    CHECK(status == MP_ACTIVITY_CORRUPT);
    free(bytes);

    // Keep 90 days, clear; clear wins over the older copy.
    CHECK(mp_activity_set_keep_days(b, 90, 20416) == MP_ACTIVITY_OK && mp_activity_keep_days(b) == 90);
    CHECK(mp_activity_days(b, NULL, 0) == 1);
    CHECK(mp_activity_set_keep_days(b, 401, 20416) == MP_ACTIVITY_E_ARG);
    uint8_t cleared[MP_ACTIVITY_STATE_BYTES];
    mp_activity_clear(b);
    CHECK(mp_activity_days(b, NULL, 0) == 0);
    CHECK(mp_activity_to_bytes(b, cleared, sizeof cleared) == MP_ACTIVITY_STATE_BYTES);
    CHECK(mp_activity_merge(a, cleared, sizeof cleared) == 1);
    CHECK(mp_activity_days(a, NULL, 0) == 0);

    // Errors never write.
    MPActivityStepOut untouched;
    memset(&untouched, 0x55, sizeof untouched);
    in = step_input(31, "x", NULL, MP_ACTIVITY_RECORDING);
    CHECK(mp_activity_step(NULL, &in, &untouched, sizeof untouched) == MP_ACTIVITY_E_NULL);
    CHECK(mp_activity_step(a, NULL, &untouched, sizeof untouched) == MP_ACTIVITY_E_NULL);
    CHECK(mp_activity_step(a, &in, &untouched, sizeof untouched - 1) == MP_ACTIVITY_E_SIZE);
    in.struct_size = 4;
    CHECK(mp_activity_step(a, &in, &untouched, sizeof untouched) == MP_ACTIVITY_E_SIZE);
    for (size_t i = 0; i < sizeof untouched; i++) CHECK(((uint8_t *)&untouched)[i] == 0x55);
    CHECK(mp_activity_set_rules(a, NULL, 1) == MP_ACTIVITY_E_ARG);

    mp_activity_free(a);
    mp_activity_free(b);
    mp_activity_free(NULL);
    return 0;
}

static int presence(void) {
    MPActivityCurrent cur;
    memset(&cur, 0, sizeof cur);
    cur.state = MP_ACTIVITY_NOW_ACTIVE;
    cur.category = MP_ACTIVITY_CAT_CODE;
    strcpy(cur.app, "VS Code");
    MPActivityShare share = {MP_ACTIVITY_SHARE | MP_ACTIVITY_SHOW_APP | MP_ACTIVITY_SHOW_TRACK,
                             MP_ACTIVITY_UNTIL_DAY, 20416, "歌名"};
    MPPetsClock clock = {1000, 20416, 600};
    MPActivityPresence p;
    CHECK(mp_activity_presence(&cur, &share, &clock, &p, sizeof p) == MP_ACTIVITY_OK);
    CHECK(p.action == MP_ACTIVITY_PRESENCE_SET && p.pair_count == 4);
    CHECK(strcmp(p.keys[0], "steam_display") == 0 && strcmp(p.values[0], "#Status_code_app_track") == 0);
    CHECK(strcmp(p.keys[1], "kind") == 0 && strcmp(p.values[1], "code") == 0);
    for (int k = 0; k < 4; k++) CHECK(strcmp(p.keys[k], "status") != 0);
    CHECK(strcmp(p.keys[2], "app") == 0 && strcmp(p.values[2], "VS Code") == 0);
    CHECK(strcmp(p.keys[3], "track") == 0 && strcmp(p.values[3], "歌名") == 0);

    // Sharing off, or the next day with "today": clear.
    share.flags = MP_ACTIVITY_SHOW_APP;
    CHECK(mp_activity_presence(&cur, &share, &clock, &p, sizeof p) == MP_ACTIVITY_OK);
    CHECK(p.action == MP_ACTIVITY_PRESENCE_CLEAR && p.pair_count == 0);
    share.flags = MP_ACTIVITY_SHARE | MP_ACTIVITY_SHOW_APP | MP_ACTIVITY_SHOW_TRACK;
    clock.day = 20417;
    CHECK(mp_activity_presence(&cur, &share, &clock, &p, sizeof p) == MP_ACTIVITY_OK);
    CHECK(p.action == MP_ACTIVITY_PRESENCE_CLEAR);
    clock.day = 20416;

    // A game: focus only.
    cur.category = MP_ACTIVITY_CAT_GAME;
    CHECK(mp_activity_presence(&cur, &share, &clock, &p, sizeof p) == MP_ACTIVITY_OK);
    CHECK(strcmp(p.values[0], "#Status_focus") == 0 && p.values[2][0] == 0 && p.values[3][0] == 0);

    // Idle with a song.
    cur.state = MP_ACTIVITY_NOW_IDLE;
    cur.category = MP_ACTIVITY_NO_CATEGORY;
    CHECK(mp_activity_presence(&cur, &share, &clock, &p, sizeof p) == MP_ACTIVITY_OK);
    CHECK(strcmp(p.values[0], "#Status_idle_track") == 0 && strcmp(p.values[1], "idle") == 0);

    CHECK(mp_activity_presence(NULL, &share, &clock, &p, sizeof p) == MP_ACTIVITY_E_NULL);
    CHECK(mp_activity_presence(&cur, &share, &clock, &p, sizeof p - 1) == MP_ACTIVITY_E_SIZE);
    cur.state = 42;
    CHECK(mp_activity_presence(&cur, &share, &clock, &p, sizeof p) == MP_ACTIVITY_E_ARG);
    return 0;
}

static int table(void) {
    CHECK(mp_activity_classify("com.microsoft.VSCode", NULL, 0) == MP_ACTIVITY_CAT_CODE);
    CHECK(mp_activity_classify("com.tencent.xinWeChat", NULL, 0) == MP_ACTIVITY_CAT_CHAT);
    CHECK(mp_activity_classify("QQMusic.exe", NULL, 0) == MP_ACTIVITY_CAT_MEDIA);
    CHECK(mp_activity_classify("D:\\SteamLibrary\\steamapps\\common\\X\\x.exe", NULL, 0) == MP_ACTIVITY_CAT_GAME);
    CHECK(mp_activity_classify("nothing.exe", NULL, 0) == MP_ACTIVITY_CAT_OTHER);
    MPActivityRule r = {"nothing.exe", MP_ACTIVITY_CAT_LEARN, 0};
    CHECK(mp_activity_classify("NOTHING.EXE", &r, 1) == MP_ACTIVITY_CAT_LEARN);
    r.target = 99;
    CHECK(mp_activity_classify("nothing.exe", &r, 1) == MP_ACTIVITY_E_ARG);
    CHECK(strcmp(mp_activity_category_code(MP_ACTIVITY_CAT_WRITE), "write") == 0);
    CHECK(strcmp(mp_activity_category_code(MP_ACTIVITY_CAT_OTHER), "other") == 0);
    CHECK(mp_activity_category_code(MP_ACTIVITY_CATEGORIES) == NULL);
    return 0;
}

int main(void) {
    if (tracker_and_ledger() || presence() || table()) return 1;
    fprintf(stderr, "activity ABI: ok\n");
    return 0;
}
