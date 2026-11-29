// C test of the glyph strip ABI (mp_glyph_strip_*) against include/meowpuut.h.
// Built and run by tests/glyph_strip_abi.rs (cargo feature `glyph`); exits non-zero on the first failed check.
#define MEOWPUUT_GLYPH 1
#include "../include/meowpuut.h"

#include <math.h>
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

_Static_assert(sizeof(MPGlyphStripCellIn) == 24, "MPGlyphStripCellIn");
_Static_assert(sizeof(MPGlyphStripCell) == 104, "MPGlyphStripCell");
_Static_assert(sizeof(MPGlyphStripSize) == 32, "MPGlyphStripSize");

static int nulls(void) {
    CHECK(mp_glyph_strip_k_for(1.0) == 1);
    CHECK(mp_glyph_strip_k_for(1.25) == 2);
    CHECK(mp_glyph_strip_k_for(2.0) == 2);
    CHECK(mp_glyph_strip_k_for(2.5) == 3);
    CHECK(mp_glyph_strip_k_for(0.0 / 0.0) == 1);
    CHECK(mp_glyph_strip_set_theme(NULL, 0, 1, 0, 0) == MP_GLYPH_STRIP_E_NULL);
    CHECK(mp_glyph_strip_set_cells(NULL, NULL, 0) == MP_GLYPH_STRIP_E_NULL);
    CHECK(mp_glyph_strip_key(NULL, MP_GLYPH_STRIP_KEY_LETTER) == MP_GLYPH_STRIP_E_NULL);
    CHECK(mp_glyph_strip_step(NULL) == 0);
    CHECK(mp_glyph_strip_dirty(NULL) == 0);
    CHECK(mp_glyph_strip_busy(NULL) == 0);
    CHECK(mp_glyph_strip_cell_count(NULL) == 0);
    size_t len = 99;
    CHECK(mp_glyph_strip_pixels(NULL, MP_GLYPH_STRIP_ALL, -1, MP_GLYPH_STRIP_RGBA, &len) == NULL && len == 0);
    uint8_t px[4];
    CHECK(mp_glyph_strip_render(NULL, MP_GLYPH_STRIP_ALL, -1, 0, px, 4, 1, 1) == MP_GLYPH_STRIP_E_NULL);
    mp_glyph_strip_free(NULL);
    return 0;
}

// The ledger's place (mp_glyph_place_of_characters into mp_pets_reach_place, read back with mp_pets_mark_places).
static int ledger_place(void) {
    CHECK(mp_glyph_place_of_characters(0) == 1); // every road begins at the sea
    CHECK(mp_glyph_place_of_characters(-5) == 1);
    CHECK(mp_glyph_place_of_characters(3000000) <= 11);
    MPPets *pets = mp_pets_from_bytes(NULL, 0, NULL);
    CHECK(pets != NULL);
    const MPPetsClock clock = {1000, 20406, 600};
    const uint32_t place = mp_glyph_place_of_characters(1000);
    CHECK(place <= 11);
    CHECK(mp_pets_reach_place(pets, &clock, place) == 1);
    CHECK(mp_pets_reach_place(pets, &clock, 15) == 0);
    CHECK(mp_pets_reach_place(NULL, &clock, place) == 0);
    uint8_t places[4] = {0};
    CHECK(mp_pets_mark_places(pets, places, 4) == 1 && places[0] == place);
    CHECK(mp_pets_mark_places(NULL, places, 4) == 0);
    uint8_t state[MP_PETS_STATE_BYTES];
    CHECK(mp_pets_to_bytes(pets, state, sizeof state) == MP_PETS_STATE_BYTES && state[2] == 2);
    mp_pets_free(pets);
    CHECK(MP_PETS_PLACE_UNKNOWN == 255);
    return 0;
}

int main(void) {
    if (nulls()) return 1;
    if (ledger_place()) return 1;

    MPGlyphStrip *s = mp_glyph_strip_create();
    CHECK(s != NULL);
    CHECK(mp_glyph_strip_set_scale(s, 2.0) == 2);
    CHECK(mp_glyph_strip_set_theme(s, 0, 1, 0, 0) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_set_place(s, 1) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_set_distance(s, 2100) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_set_characters(s, 300) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_set_clock(s, 2130, 1700000000000LL) == MP_GLYPH_STRIP_OK);

    // 你好, 妳好, 寿司 (Japanese: a paw after it)
    MPGlyphStripCellIn in[3] = {{6, 26, 0}, {6, 26, 0}, {6, 26, MP_GLYPH_STRIP_PAW_W}};
    CHECK(mp_glyph_strip_set_cells(s, NULL, 3) == MP_GLYPH_STRIP_E_ARG);
    CHECK(mp_glyph_strip_set_cells(s, in, 3) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_cell_count(s) == 3);

    MPGlyphStripCell c;
    CHECK(mp_glyph_strip_cell(s, 0, &c) == MP_GLYPH_STRIP_OK);
    CHECK(c.x == 14 && c.y == 55 && c.w == 36 && c.number_x == 14 && c.text_x == 24);
    CHECK((c.flags & MP_GLYPH_STRIP_CELL_SELECTED) && c.halo_color == 0 && c.paw_x == -1);
    CHECK(c.text_color == 0xFFECE8DCu);  // paper, cut out of the vermilion
    CHECK(fmod(c.baseline * 2, 1.0) == 0.0);
    CHECK(mp_glyph_strip_cell(s, 1, &c) == MP_GLYPH_STRIP_OK);
    CHECK(!(c.flags & MP_GLYPH_STRIP_CELL_SELECTED) && c.halo_color == 0xFFECE8DCu && c.text_color == 0xFF1E1C1Au);
    CHECK(mp_glyph_strip_cell(s, 2, &c) == MP_GLYPH_STRIP_OK);
    CHECK((c.flags & MP_GLYPH_STRIP_CELL_PAW) && c.paw_x == c.text_x + 26 + 3 && c.w == 36 + 13);
    CHECK(mp_glyph_strip_cell(s, 3, &c) == MP_GLYPH_STRIP_E_ARG);
    CHECK(mp_glyph_strip_cell(s, 0, NULL) == MP_GLYPH_STRIP_E_NULL);

    MPGlyphStripSize z;
    CHECK(mp_glyph_strip_size(s, NULL) == MP_GLYPH_STRIP_E_NULL);
    CHECK(mp_glyph_strip_size(s, &z) == MP_GLYPH_STRIP_OK);
    CHECK(z.k == 2 && z.width == 240 && z.height == 72 && z.pixel_width == 480 && z.pixel_height == 144);
    CHECK(z.dirty == MP_GLYPH_STRIP_ALL);

    size_t stride = (size_t)z.pixel_width * 4 + 16;
    uint8_t *buf = calloc(stride * z.pixel_height, 1);
    CHECK(buf != NULL);
    CHECK(mp_glyph_strip_render(s, 8, -1, MP_GLYPH_STRIP_BGRA_PREMUL, buf, stride, z.pixel_width, z.pixel_height) == MP_GLYPH_STRIP_E_ARG);
    CHECK(mp_glyph_strip_render(s, MP_GLYPH_STRIP_ALL, -1, 7, buf, stride, z.pixel_width, z.pixel_height) == MP_GLYPH_STRIP_E_ARG);
    CHECK(mp_glyph_strip_render(s, MP_GLYPH_STRIP_ALL, -1, 0, buf, stride, z.pixel_width - 1, z.pixel_height) == MP_GLYPH_STRIP_E_SIZE);
    CHECK(mp_glyph_strip_render(s, MP_GLYPH_STRIP_ALL, -1, 0, buf, 4, z.pixel_width, z.pixel_height) == MP_GLYPH_STRIP_E_SIZE);
    CHECK(mp_glyph_strip_render(s, MP_GLYPH_STRIP_ALL, -1, 0, buf, stride, z.pixel_width, z.pixel_height) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_dirty(s) == 0);
    // the reflection block under word 0, in the vermilion (B G R A, premultiplied)
    const uint8_t *p = buf + (size_t)(55 * 2) * stride + (size_t)(15 * 2) * 4;
    CHECK(p[0] == 0x2A && p[1] == 0x40 && p[2] == 0xC4 && p[3] == 0xFF);
    // the corner is cut clean; the padding after each row is not written
    CHECK(buf[3] == 0 && buf[(size_t)z.pixel_width * 4] == 0);

    // a key: the cats step now, the land waits for the foot
    CHECK(mp_glyph_strip_key(s, 99) == MP_GLYPH_STRIP_E_ARG);
    CHECK(mp_glyph_strip_key(s, MP_GLYPH_STRIP_KEY_LETTER) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_dirty(s) == MP_GLYPH_STRIP_CATS);
    CHECK(mp_glyph_strip_land(s) == 1);
    CHECK(mp_glyph_strip_land(s) == 0);
    // ← →: the sun moves with the selection
    CHECK(mp_glyph_strip_render(s, MP_GLYPH_STRIP_ALL, -1, 0, buf, stride, z.pixel_width, z.pixel_height) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_select(s, 99) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_cell(s, 2, &c) == MP_GLYPH_STRIP_OK && (c.flags & MP_GLYPH_STRIP_CELL_SELECTED));
    CHECK((mp_glyph_strip_dirty(s) & (MP_GLYPH_STRIP_LAND | MP_GLYPH_STRIP_OVER)) == (MP_GLYPH_STRIP_LAND | MP_GLYPH_STRIP_OVER));
    // one frame of the long strip: the land with the sun behind word 0 (not the selection's land)
    CHECK(mp_glyph_strip_render(s, MP_GLYPH_STRIP_LAND, 0, 0, buf, stride, z.pixel_width, z.pixel_height) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_dirty(s) & MP_GLYPH_STRIP_LAND);

    size_t len = 0;
    const uint8_t *q = mp_glyph_strip_pixels(s, MP_GLYPH_STRIP_ALL, -1, MP_GLYPH_STRIP_RGBA, &len);
    CHECK(q != NULL && len == (size_t)z.pixel_width * z.pixel_height * 4);
    CHECK(q[3] == 0 && q[(size_t)(36 * z.pixel_width + 240) * 4 + 3] == 0xFF);
    CHECK(mp_glyph_strip_pixels(s, 99, -1, 0, &len) == NULL && len == 0);
    CHECK(mp_glyph_strip_dirty(s) == 0);

    // the clock runs while something moves, then stops
    int ticks = 0;
    while (mp_glyph_strip_busy(s) && ticks < 1000) {
        mp_glyph_strip_step(s);
        ticks++;
    }
    CHECK(ticks > 36 && ticks < 400);
    CHECK(!mp_glyph_strip_busy(s));

    // expanded, 注音, a game, the safe drawing
    CHECK(mp_glyph_strip_expand(s, 1) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_set_options(s, 4, 0) == MP_GLYPH_STRIP_E_ARG);
    CHECK(mp_glyph_strip_set_options(s, MP_GLYPH_STRIP_ZHUYIN, 0) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_cell(s, 0, &c) == MP_GLYPH_STRIP_OK && c.number_x == c.x + 9);
    CHECK(mp_glyph_strip_set_options(s, MP_GLYPH_STRIP_GAME, 0) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_size(s, &z) == MP_GLYPH_STRIP_OK && z.height == 24);
    CHECK(!mp_glyph_strip_busy(s));
    CHECK(mp_glyph_strip_set_options(s, 0, 300) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_expand(s, 0) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_set_theme(s, 1, 9, 1, 1) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_size(s, &z) == MP_GLYPH_STRIP_OK && z.width == 300 && z.height == 72);
    CHECK(mp_glyph_strip_cell(s, 2, &c) == MP_GLYPH_STRIP_OK && c.halo_color == 0);
    free(buf);
    buf = calloc((size_t)z.pixel_width * z.pixel_height * 4, 1);
    CHECK(buf != NULL);
    CHECK(mp_glyph_strip_render(s, MP_GLYPH_STRIP_ALL, -1, MP_GLYPH_STRIP_RGBA, buf, (size_t)z.pixel_width * 4, z.pixel_width, z.pixel_height) == MP_GLYPH_STRIP_OK);
    CHECK(mp_glyph_strip_set_cells(s, NULL, 0) == MP_GLYPH_STRIP_OK && mp_glyph_strip_cell_count(s) == 0);
    CHECK(mp_glyph_strip_pixels(s, MP_GLYPH_STRIP_ALL, -1, 0, &len) != NULL);

    free(buf);
    mp_glyph_strip_free(s);
    return 0;
}
