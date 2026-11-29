// C test of the desk-pet ABI (pulse, desk, achievements) against include/meowpuut.h.
// Built and run by tests/desk_abi.rs; exits non-zero on the first failed check.
#include "../include/meowpuut.h"

#include <stdio.h>
#include <string.h>

#define CHECK(cond)                                                                      \
    do {                                                                                 \
        if (!(cond)) {                                                                   \
            fprintf(stderr, "%s:%d: check failed: %s\n", __FILE__, __LINE__, #cond);     \
            return 1;                                                                    \
        }                                                                                \
    } while (0)

_Static_assert(sizeof(MPPulse) == 32, "MPPulse");
_Static_assert(sizeof(MPPulseOrigin) == 8, "MPPulseOrigin");
_Static_assert(sizeof(MPDeskSettings) == 48, "MPDeskSettings");
_Static_assert(sizeof(MPDeskGround) == 48, "MPDeskGround");
_Static_assert(sizeof(MPDeskSide) == 16, "MPDeskSide");
_Static_assert(sizeof(MPDeskDoors) == 32, "MPDeskDoors");
_Static_assert(sizeof(MPDeskWalls) == 32, "MPDeskWalls");
_Static_assert(sizeof(MPDeskPulse) == 40, "MPDeskPulse");
_Static_assert(sizeof(MPDeskEvent) == 32, "MPDeskEvent");
_Static_assert(sizeof(MPDeskEventOut) == 16, "MPDeskEventOut");
_Static_assert(sizeof(MPDeskCat) == 64, "MPDeskCat");
_Static_assert(sizeof(MPDeskOutput) == MP_DESK_OUTPUT_BYTES, "MPDeskOutput");
_Static_assert(sizeof(MPAchievementProgress) == 72, "MPAchievementProgress");
#if UINTPTR_MAX == 0xFFFFFFFFFFFFFFFFu
_Static_assert(sizeof(MPDeskInput) == MP_DESK_INPUT_BYTES, "MPDeskInput");
_Static_assert(sizeof(MPAchievement) == 48, "MPAchievement");
#endif

static MPPetsClock clk(uint64_t t) {
    MPPetsClock c = {t, 20416, 900};
    return c;
}

static int pulse_roundtrip(void) {
    MPPulseOrigin o;
    CHECK(mp_pulse_origin_measure(300.0, 318.0, 22.0, &o) == 1);
    CHECK(o.x == 37 && o.y == 39 && o.line == 3);
    CHECK(mp_pulse_origin_measure(0.0 / 0.0, 1.0, 1.0, &o) == 0);
    CHECK(mp_pulse_origin_measure(1.0, 1.0, 1.0, NULL) == 0);

    MPPulse p = {0};
    p.seq = 7; p.keys = 40; p.commits = 3; p.graphemes = 11; p.display = 2;
    p.flags = MP_PULSE_COMPOSING | MP_PULSE_ORIGIN | MP_PULSE_ABOVE;
    p.origin_x = o.x; p.origin_y = o.y; p.line = o.line;
    uint8_t bytes[MP_PULSE_BYTES];
    CHECK(mp_pulse_encode(&p, bytes, sizeof bytes) == MP_PULSE_BYTES);
    CHECK(bytes[0] == 0x9C && bytes[1] == 0xB0 && bytes[2] == 1);
    MPPulse q;
    memset(&q, 0xAA, sizeof q);
    CHECK(mp_pulse_decode(bytes, sizeof bytes, &q) == MP_PULSE_OK);
    CHECK(memcmp(&p, &q, sizeof p) == 0);

    // Errors never crash and never write.
    uint8_t big[MP_PULSE_BYTES + 1];
    memcpy(big, bytes, sizeof bytes);
    big[MP_PULSE_BYTES] = 0;
    MPPulse untouched;
    memset(&untouched, 0x55, sizeof untouched);
    CHECK(mp_pulse_encode(NULL, bytes, sizeof bytes) == 0);
    CHECK(mp_pulse_encode(&p, NULL, sizeof bytes) == 0);
    CHECK(mp_pulse_encode(&p, bytes, MP_PULSE_BYTES - 1) == 0);
    CHECK(mp_pulse_decode(NULL, sizeof bytes, &untouched) == MP_PULSE_E_ARG);
    CHECK(mp_pulse_decode(bytes, sizeof bytes, NULL) == MP_PULSE_E_ARG);
    CHECK(mp_pulse_decode(bytes, MP_PULSE_BYTES - 1, &untouched) == MP_PULSE_E_CORRUPT);
    CHECK(mp_pulse_decode(big, sizeof big, &untouched) == MP_PULSE_E_CORRUPT);
    CHECK(mp_pulse_decode(bytes, 0, &untouched) == MP_PULSE_E_CORRUPT);
    big[10] ^= 0x40;  // a torn read
    CHECK(mp_pulse_decode(big, MP_PULSE_BYTES, &untouched) == MP_PULSE_E_CORRUPT);
    uint8_t bad[MP_PULSE_BYTES];
    memcpy(bad, bytes, sizeof bad);
    bad[0] = 0;
    CHECK(mp_pulse_decode(bad, sizeof bad, &untouched) == MP_PULSE_E_CORRUPT);
    for (size_t i = 0; i < sizeof untouched; i++) CHECK(((uint8_t *)&untouched)[i] == 0x55);
    return 0;
}

// The prototype's desktop: the memo window's top edge (owner 3), the Dock, two floors.
static const MPDeskGround GROUNDS[] = {
    {4, MP_DESK_GROUND_EDGE, 214, 718, 258, 130, 3, MP_DESK_GROUND_BEHIND},
    {5, MP_DESK_GROUND_SHELF, 466, 974, 832, 0, 0, MP_DESK_GROUND_BEHIND},
    {6, MP_DESK_GROUND_FLOOR, 14, 444, 900, 0, 0, 0},
    {7, MP_DESK_GROUND_FLOOR, 996, 1426, 900, 0, 0, 0},
};
static const MPDeskSide SIDES[] = {{-1, 5, 520}, {1, 5, 900}};

static int desk_scene(void) {
    MPDesk *desk = mp_desk_create(NULL, 1);
    CHECK(desk != NULL);

    MPDeskEventOut taken[16];
    MPDeskEvent ev[3];
    memset(ev, 0, sizeof ev);
    ev[0].kind = MP_DESK_EV_POINTER; ev[0].x = 60; ev[0].y = 400;
    ev[1].kind = MP_DESK_EV_OUT; ev[1].cat = MP_PETS_MIMIMO; ev[1].arg = 1;
    ev[2].kind = MP_DESK_EV_OUT; ev[2].cat = MP_PETS_MOMO; ev[2].arg = 1;

    MPDeskInput in;
    memset(&in, 0, sizeof in);
    in.struct_size = sizeof in;
    in.flags = MP_DESK_WORLD_SET;
    in.grounds = GROUNDS; in.ground_count = sizeof GROUNDS / sizeof GROUNDS[0];
    in.sides = SIDES; in.side_count = 2;
    MPDeskDoors doors = {1180, 84, 0, 1180};
    MPDeskWalls walls = {0, 1440, 24, 940};
    in.doors = doors; in.walls = walls;
    in.events = ev; in.event_count = 3;
    in.events_out = taken; in.events_out_capacity = 16;

    MPDeskOutput out;
    uint64_t t = 1000;
    CHECK(mp_desk_step(desk, &(MPPetsClock){t, 20416, 900}, &in, &out, sizeof out) == MP_DESK_OK);
    CHECK(out.cats[0].body != MP_DESK_BODY_HOME && out.cats[1].body != MP_DESK_BODY_HOME);

    // Six seconds of the cats finding the desk.
    in.flags = 0; in.event_count = 0;
    for (int i = 0; i < 375; i++) {
        t += 16;
        CHECK(mp_desk_step(desk, &(MPPetsClock){t, 20416, 900}, &in, &out, sizeof out) == MP_DESK_OK);
    }
    for (int c = 0; c < 2; c++) {
        CHECK(out.cats[c].body == MP_DESK_BODY_GROUND);
        CHECK(out.cats[c].ground != 0);
    }
    CHECK(out.tier != MP_DESK_TIER_OFF);

    // A short typing scene: one pulse per key in the memo window, origin (300, 318), a commit at the end.
    MPPulseOrigin o;
    CHECK(mp_pulse_origin_measure(300.0, 318.0, 22.0, &o) == 1);
    MPPulse p = {0};
    p.flags = MP_PULSE_COMPOSING | MP_PULSE_ORIGIN;
    p.origin_x = o.x; p.origin_y = o.y; p.line = o.line;
    MPDeskPulse pulses[2];
    uint32_t taken_total = 0, steps = 0, glass_events = 0;
    int momo_glass = 0;
    for (int key = 1; key <= 33; key++) {  // 33 * 150 ms is 5 s
        p.seq = (uint32_t)key; p.keys = (uint32_t)key;
        p.flags = key == 33 ? MP_PULSE_ORIGIN : (MP_PULSE_COMPOSING | MP_PULSE_ORIGIN);
        p.commits = key == 33 ? 1 : 0;
        memset(&pulses[0], 0, sizeof pulses[0]);
        CHECK(mp_pulse_encode(&p, pulses[0].bytes, sizeof pulses[0].bytes) == MP_PULSE_BYTES);
        pulses[0].caret_owner = 3;
        in.pulses = pulses; in.pulse_count = 1;
        for (int sub = 0; sub < 9; sub++) {  // ~16 ms ticks between keys; the pulse rides the first
            t += 16;
            CHECK(mp_desk_step(desk, &(MPPetsClock){t, 20416, 900}, &in, &out, sizeof out) == MP_DESK_OK);
            in.pulse_count = 0;
            CHECK(out.pulses_rejected == 0);
            for (uint32_t k = 0; k < out.event_count; k++) {
                if (taken[k].kind == MP_DESK_OUT_STEP) steps++;
                if (taken[k].kind == MP_DESK_OUT_GLASS && taken[k].cat == MP_PETS_MOMO) glass_events++;
            }
            taken_total += out.event_count;
            if (out.cats[1].body == MP_DESK_BODY_GLASS) momo_glass = 1;
        }
    }
    CHECK(out.user_state == MP_DESK_USER_TYPING || out.user_state == MP_DESK_USER_PRESENT);
    CHECK(glass_events == 1);
    CHECK(momo_glass);
    CHECK(out.cats[1].body == MP_DESK_BODY_GLASS);
    CHECK(out.cats[1].pose == MP_DESK_POSE_NONE);  // drawn by the IME, nothing on the desktop
    CHECK(out.cats[0].body != MP_DESK_BODY_HOME);
    CHECK(taken_total > 0);
    fprintf(stderr, "typing scene: mimimo body %u ground %u act %s, %u events, %u steps\n",
            out.cats[0].body, out.cats[0].ground, mp_desk_enum_name(MP_DESK_GROUP_ACT, out.cats[0].act),
            taken_total, steps);

    // Pulses of the wrong size cannot be passed; a corrupt one is skipped and counted.
    MPDeskPulse junk;
    memset(&junk, 7, sizeof junk);
    in.pulses = &junk; in.pulse_count = 1;
    t += 16;
    CHECK(mp_desk_step(desk, &(MPPetsClock){t, 20416, 900}, &in, &out, sizeof out) == MP_DESK_OK);
    CHECK(out.pulses_rejected == 1);
    in.pulse_count = 0;

    // Eight seconds after the last key Momo is back on the desk.
    for (int i = 0; i < 700; i++) {
        t += 16;
        CHECK(mp_desk_step(desk, &(MPPetsClock){t, 20416, 900}, &in, &out, sizeof out) == MP_DESK_OK);
    }
    CHECK(out.cats[1].body == MP_DESK_BODY_GROUND);

    // Errors change nothing and write nothing.
    MPDeskOutput keep;
    memset(&keep, 0x33, sizeof keep);
    MPPetsClock now = clk(t + 16);
    CHECK(mp_desk_step(NULL, &now, &in, &keep, sizeof keep) == MP_DESK_E_NULL);
    CHECK(mp_desk_step(desk, NULL, &in, &keep, sizeof keep) == MP_DESK_E_NULL);
    CHECK(mp_desk_step(desk, &now, &in, NULL, sizeof keep) == MP_DESK_E_NULL);
    CHECK(mp_desk_step(desk, &now, &in, &keep, sizeof keep - 1) == MP_DESK_E_SIZE);
    MPDeskInput small = in;
    small.struct_size = sizeof in - 1;
    CHECK(mp_desk_step(desk, &now, &small, &keep, sizeof keep) == MP_DESK_E_SIZE);
    MPDeskInput many = in;
    many.event_count = MP_DESK_MAX_EVENTS + 1;
    CHECK(mp_desk_step(desk, &now, &many, &keep, sizeof keep) == MP_DESK_E_ARG);
    many = in; many.pulse_count = 1; many.pulses = NULL;
    CHECK(mp_desk_step(desk, &now, &many, &keep, sizeof keep) == MP_DESK_E_ARG);
    MPDeskEvent bad = {0};
    bad.kind = 99;
    many = in; many.events = &bad; many.event_count = 1;
    CHECK(mp_desk_step(desk, &now, &many, &keep, sizeof keep) == MP_DESK_E_ARG);
    bad.kind = MP_DESK_EV_PET; bad.cat = 3;
    CHECK(mp_desk_step(desk, &now, &many, &keep, sizeof keep) == MP_DESK_E_ARG);
    MPDeskGround badg = GROUNDS[0];
    badg.kind = 9;
    many = in; many.flags = MP_DESK_WORLD_SET; many.grounds = &badg; many.ground_count = 1;
    CHECK(mp_desk_step(desk, &now, &many, &keep, sizeof keep) == MP_DESK_E_ARG);
    for (size_t i = 0; i < sizeof keep; i++) CHECK(((uint8_t *)&keep)[i] == 0x33);
    // NULL input is a plain run; a larger out buffer is fine.
    struct { MPDeskOutput o; uint8_t tail[16]; } wide;
    memset(&wide, 0x44, sizeof wide);
    CHECK(mp_desk_step(desk, &now, NULL, &wide.o, sizeof wide) == MP_DESK_OK);
    for (size_t i = 0; i < sizeof wide.tail; i++) CHECK(wide.tail[i] == 0x44);

    // Settings and adopt.
    MPDeskSettings s = {0};
    s.mode = MP_DESK_MODE_QUIET; s.typing = MP_DESK_TYPING_GLASS;
    s.art[0] = s.art[1] = 61;
    s.size[0].w = 34; s.size[0].h = 52; s.size[1].w = 35; s.size[1].h = 52;
    CHECK(mp_desk_set_settings(desk, &now, &s) == MP_DESK_OK);
    s.mode = 9;
    CHECK(mp_desk_set_settings(desk, &now, &s) == MP_DESK_E_ARG);
    CHECK(mp_desk_set_settings(NULL, &now, &s) == MP_DESK_E_NULL);
    CHECK(mp_desk_create(&s, 1) == NULL);
    uint8_t state[MP_PETS_STATE_BYTES];
    MPPets *pets = mp_pets_from_bytes(NULL, 0, NULL);
    CHECK(mp_pets_to_bytes(pets, state, sizeof state) == MP_PETS_STATE_BYTES);
    CHECK(mp_desk_adopt(desk, state, sizeof state) == MP_DESK_OK);
    CHECK(mp_desk_adopt(desk, state, sizeof state - 1) == MP_DESK_E_DATA);
    CHECK(mp_desk_adopt(desk, NULL, 0) == MP_DESK_E_NULL);
    CHECK(mp_desk_adopt(NULL, state, sizeof state) == MP_DESK_E_NULL);
    mp_pets_free(pets);
    mp_desk_free(desk);
    mp_desk_free(NULL);
    return 0;
}

static int achievements(void) {
    size_t n = mp_achievements_count();
    CHECK(n > 0);
    MPAchievement a;
    CHECK(mp_achievements_get(n, &a, sizeof a) == 0);
    CHECK(mp_achievements_get(0, NULL, sizeof a) == 0);
    CHECK(mp_achievements_get(0, &a, 0) == 0);
    for (size_t i = 0; i < n; i++) {
        CHECK(mp_achievements_get(i, &a, sizeof a) == 1);
        CHECK(a.api && a.api[0] && a.zh_hant && a.zh_hans && a.desc_hant && a.desc_hans);
    }

    MPPets *pets = mp_pets_from_bytes(NULL, 0, NULL);
    // A fresh state with nothing known unlocks nothing; a cat out on the desk unlocks the outing one.
    CHECK(mp_achievements_evaluate(pets, NULL, NULL, 0, NULL, 0) == 0);
    CHECK(mp_achievements_evaluate(NULL, NULL, NULL, 0, NULL, 0) == 0);
    MPAchievementProgress p = {0};
    p.outings = 1; p.purrs = 1; p.steps = 100000; p.places = 0xFFFFFFFFu;
    uint32_t idx[64];
    size_t total = mp_achievements_evaluate(pets, &p, NULL, 0, idx, 64);
    CHECK(total > 0 && total <= 64);
    CHECK(mp_achievements_evaluate(pets, &p, NULL, 0, NULL, 0) == total);
    // Tiny capacity: the count is still complete.
    uint32_t one[1];
    CHECK(mp_achievements_evaluate(pets, &p, NULL, 0, one, 1) == total && one[0] == idx[0]);
    // Calling again with every name known returns nothing new.
    const char *known[64];
    for (size_t i = 0; i < total; i++) {
        CHECK(mp_achievements_get(idx[i], &a, sizeof a) == 1);
        CHECK(a.flags & MP_ACH_ENABLED);
        known[i] = a.api;
    }
    CHECK(mp_achievements_evaluate(pets, &p, known, total, idx, 64) == 0);
    // NULL entries in `already` are skipped.
    const char *with_null[2] = {NULL, known[0]};
    CHECK(mp_achievements_evaluate(pets, &p, with_null, 2, idx, 64) == total - 1);
    mp_pets_free(pets);
    return 0;
}

int main(void) {
    if (pulse_roundtrip()) return 1;
    if (desk_scene()) return 1;
    if (achievements()) return 1;
    puts("desk_abi.c ok");
    return 0;
}
