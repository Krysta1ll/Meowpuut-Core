// C layout lock of the Mew VM / KDL host ABI against include/meowpuut.h.
// Built and run by tests/vm_abi.rs, which compares every printed size and offset
// with Rust's size_of / offset_of. The hand-computed numbers below fail the build
// first if the header drifts.
#define MEOWPUUT_SCRIPT_VM 1
#define MEOWPUUT_KDL 1
#include "../include/meowpuut.h"

#include <stddef.h>
#include <stdio.h>

_Static_assert(sizeof(MPLVmEnv) == 608, "MPLVmEnv");
_Static_assert(MPL_VM_ENV_SIZE_V1 == 560, "MPL_VM_ENV_SIZE_V1");
_Static_assert(offsetof(MPLVmEnv, touch4) == MPL_VM_ENV_SIZE_V1, "MPLVmEnv.touch4");
_Static_assert(offsetof(MPLVmEnv, delta4) == 584, "MPLVmEnv.delta4");
_Static_assert(offsetof(MPLVmEnv, force_q) == 600, "MPLVmEnv.force_q");
_Static_assert(offsetof(MPLVmEnv, has_force) == 605, "MPLVmEnv.has_force");
_Static_assert(offsetof(MPLVmEnv, battery_level) == 48, "MPLVmEnv.battery_level");
_Static_assert(offsetof(MPLVmEnv, kit_rgba) == 80, "MPLVmEnv.kit_rgba");
_Static_assert(offsetof(MPLVmEnv, pads) == 160, "MPLVmEnv.pads");
_Static_assert(offsetof(MPLVmEnv, touches) == 368, "MPLVmEnv.touches");
_Static_assert(offsetof(MPLVmEnv, gestures) == 464, "MPLVmEnv.gestures");
_Static_assert(offsetof(MPLVmEnv, gravity_q) == 552, "MPLVmEnv.gravity_q");
_Static_assert(offsetof(MPLVmEnv, motion_on) == 555, "MPLVmEnv.motion_on");
_Static_assert(sizeof(MPLVmStepOut) == 64, "MPLVmStepOut");
_Static_assert(offsetof(MPLVmStepOut, sfx) == 12, "MPLVmStepOut.sfx");
_Static_assert(offsetof(MPLVmStepOut, haptic) == 44, "MPLVmStepOut.haptic");
_Static_assert(offsetof(MPLVmStepOut, wake_at_tick) == 56, "MPLVmStepOut.wake_at_tick");
_Static_assert(sizeof(MPLVmEvent) == 24, "MPLVmEvent");
_Static_assert(offsetof(MPLVmEvent, x) == 8, "MPLVmEvent.x");
_Static_assert(sizeof(MPLVmTouchGestures) == 88, "MPLVmTouchGestures");
_Static_assert(offsetof(MPLVmTouchGestures, swipe) == 80, "MPLVmTouchGestures.swipe");
_Static_assert(sizeof(MPLVmCart) == 8, "MPLVmCart");
_Static_assert(offsetof(MPLVmCart, needs) == 7, "MPLVmCart.needs");
_Static_assert(sizeof(MPLVmLimits) == 36, "MPLVmLimits");
_Static_assert(offsetof(MPLVmLimits, features) == 32, "MPLVmLimits.features");
_Static_assert(sizeof(MPLVmSynthPatch2) == 136, "MPLVmSynthPatch2");
_Static_assert(sizeof(MPLVmPadState) == 8, "MPLVmPadState");
_Static_assert(sizeof(MPLVmTouchState) == 24, "MPLVmTouchState");
_Static_assert(sizeof(MPLVmHapticSeg) == 20, "MPLVmHapticSeg");
_Static_assert(offsetof(MPLVmHapticSeg, kind) == 16, "MPLVmHapticSeg.kind");
_Static_assert(sizeof(MPLVmSynthPatch) == 96, "MPLVmSynthPatch");
_Static_assert(offsetof(MPLVmSynthPatch, vibrato_rate) == 88, "MPLVmSynthPatch.vibrato_rate");
#if UINTPTR_MAX == 0xFFFFFFFFFFFFFFFFu
_Static_assert(sizeof(MPLVmMixVoice) == 32, "MPLVmMixVoice");
_Static_assert(offsetof(MPLVmMixVoice, gain) == 24, "MPLVmMixVoice.gain");
_Static_assert(sizeof(MKDLayoutState) == 120, "MKDLayoutState");
_Static_assert(offsetof(MKDLayoutState, keys) == 40, "MKDLayoutState.keys");
_Static_assert(offsetof(MKDLayoutState, popup_key) == 72, "MKDLayoutState.popup_key");
_Static_assert(offsetof(MKDLayoutState, clock_ms) == 76, "MKDLayoutState.clock_ms");
_Static_assert(offsetof(MKDLayoutState, glyph_distance) == 80, "MKDLayoutState.glyph_distance");
_Static_assert(offsetof(MKDLayoutState, key_turns) == 88, "MKDLayoutState.key_turns");
_Static_assert(offsetof(MKDLayoutState, candidate_turns) == 96, "MKDLayoutState.candidate_turns");
_Static_assert(offsetof(MKDLayoutState, chevron_x) == 104, "MKDLayoutState.chevron_x");
_Static_assert(offsetof(MKDLayoutState, chevron_y) == 108, "MKDLayoutState.chevron_y");
_Static_assert(offsetof(MKDLayoutState, pinyin_breathes) == 112, "MKDLayoutState.pinyin_breathes");
_Static_assert(sizeof(MKDKeyMetric) == 96, "MKDKeyMetric");
_Static_assert(offsetof(MKDKeyMetric, label_pt) == 75, "MKDKeyMetric.label_pt");
_Static_assert(offsetof(MKDKeyMetric, pinyin_hint) == 80, "MKDKeyMetric.pinyin_hint");
_Static_assert(offsetof(MKDKeyMetric, pinyin_hint_len) == 88, "MKDKeyMetric.pinyin_hint_len");
#endif

#define SZ(T) printf("%s %zu\n", #T, sizeof(T))
#define OFF(T, f) printf("%s.%s %zu\n", #T, #f, offsetof(T, f))

int main(void) {
    SZ(MPLVmEnv);
    OFF(MPLVmEnv, scheme);
    OFF(MPLVmEnv, box_w);
    OFF(MPLVmEnv, rate);
    OFF(MPLVmEnv, clock_hour);
    OFF(MPLVmEnv, date_year);
    OFF(MPLVmEnv, date_day_of_year);
    OFF(MPLVmEnv, date_weekday);
    OFF(MPLVmEnv, kit_font);
    OFF(MPLVmEnv, battery_level);
    OFF(MPLVmEnv, session_state);
    OFF(MPLVmEnv, session_step);
    OFF(MPLVmEnv, session_minutes);
    OFF(MPLVmEnv, session_started_at);
    OFF(MPLVmEnv, session_ends_at);
    OFF(MPLVmEnv, kit_rgba);
    OFF(MPLVmEnv, kit_radius);
    OFF(MPLVmEnv, kit_stroke);
    OFF(MPLVmEnv, sync_pads);
    OFF(MPLVmEnv, sync_gestures);
    OFF(MPLVmEnv, reserved);
    OFF(MPLVmEnv, pads);
    OFF(MPLVmEnv, touches);
    OFF(MPLVmEnv, gestures);
    OFF(MPLVmEnv, gravity_q);
    OFF(MPLVmEnv, motion_on);
    OFF(MPLVmEnv, motion_reserved);
    OFF(MPLVmEnv, touch4);
    OFF(MPLVmEnv, delta4);
    OFF(MPLVmEnv, force_q);
    OFF(MPLVmEnv, has_force);
    OFF(MPLVmEnv, tail_reserved);
    SZ(MPLVmStepOut);
    OFF(MPLVmStepOut, status);
    OFF(MPLVmStepOut, haptic_count);
    OFF(MPLVmStepOut, fuel_used);
    OFF(MPLVmStepOut, sfx);
    OFF(MPLVmStepOut, haptic);
    OFF(MPLVmStepOut, wake_at_tick);
    SZ(MPLVmEvent);
    OFF(MPLVmEvent, kind);
    OFF(MPLVmEvent, phase);
    OFF(MPLVmEvent, touch_id);
    OFF(MPLVmEvent, pad_index);
    OFF(MPLVmEvent, x);
    OFF(MPLVmEvent, y);
    SZ(MPLVmTouchGestures);
    OFF(MPLVmTouchGestures, delta_y);
    OFF(MPLVmTouchGestures, pinch);
    OFF(MPLVmTouchGestures, rotate);
    OFF(MPLVmTouchGestures, swipe);
    SZ(MPLVmPadState);
    OFF(MPLVmPadState, held_ticks);
    SZ(MPLVmTouchState);
    OFF(MPLVmTouchState, x);
    OFF(MPLVmTouchState, y);
    SZ(MPLVmCart);
    OFF(MPLVmCart, pad_layout);
    OFF(MPLVmCart, rate);
    OFF(MPLVmCart, pads_outline);
    OFF(MPLVmCart, needs);
    SZ(MPLVmLimits);
    OFF(MPLVmLimits, fuel_view);
    OFF(MPLVmLimits, glyphs);
    OFF(MPLVmLimits, features);
    SZ(MPLVmHapticSeg);
    OFF(MPLVmHapticSeg, dur_s);
    OFF(MPLVmHapticSeg, sharp);
    OFF(MPLVmHapticSeg, kind);
    SZ(MPLVmSynthPatch);
    SZ(MPLVmSynthPatch2);
    OFF(MPLVmSynthPatch2, q);
    OFF(MPLVmSynthPatch2, noise_decay);
    OFF(MPLVmSynthPatch, freq);
    OFF(MPLVmSynthPatch, sustain);
    OFF(MPLVmSynthPatch, cutoff);
    OFF(MPLVmSynthPatch, vibrato_rate);
    SZ(MPLVmMixVoice);
    OFF(MPLVmMixVoice, id);
    OFF(MPLVmMixVoice, pcm);
    OFF(MPLVmMixVoice, len);
    OFF(MPLVmMixVoice, gain);
    SZ(MKDLayoutState);
    return 0;
}
