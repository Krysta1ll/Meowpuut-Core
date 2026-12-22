// Offsets of the Mew v2 ABI draft (MEOWPUUT_MEW_V2_DRAFT) against the tables in docs/mew/LAYOUT.md §3,
// docs/mew/THM.md and docs/mew/MDL1.md §13. Compiled (syntax only) by tests/mew_v2_abi.rs. LP64.
#define MEOWPUUT_KDL 1
#define MEOWPUUT_MEW_V2_DRAFT 1
#include "../include/meowpuut.h"

#include <stddef.h>

#define AT(type, field, off) _Static_assert(offsetof(type, field) == (off), #type "." #field)
#define SIZE(type, n) _Static_assert(sizeof(type) == (n), "sizeof " #type)

_Static_assert(sizeof(void *) == 8 && sizeof(size_t) == 8, "the tables are for LP64");

SIZE(MKDMli1Header, 56);
AT(MKDMli1Header, byte_len, 8); AT(MKDMli1Header, slot_count, 12); AT(MKDMli1Header, view_w, 16);
AT(MKDMli1Header, text_scale, 28); AT(MKDMli1Header, height_pref, 32); AT(MKDMli1Header, safe_bottom, 44);
AT(MKDMli1Header, page_id, 48); AT(MKDMli1Header, idiom, 50); AT(MKDMli1Header, deck_plan, 51);
AT(MKDMli1Header, rows, 52); AT(MKDMli1Header, reference_columns, 54); AT(MKDMli1Header, flags, 55);
SIZE(MKDMli1Slot, 12);
AT(MKDMli1Slot, class_id, 3); AT(MKDMli1Slot, flags, 4); AT(MKDMli1Slot, units, 8);

SIZE(MKDMly1Box, 40);
AT(MKDMly1Box, angle, 16); AT(MKDMly1Box, hit_l, 20); AT(MKDMly1Box, hit_b, 32); AT(MKDMly1Box, shape, 36);
AT(MKDMly1Box, flags, 37); AT(MKDMly1Box, style, 38);
SIZE(MKDMly1Cat, 20);
AT(MKDMly1Cat, angle, 12); AT(MKDMly1Cat, anchor, 16); AT(MKDMly1Cat, flags, 17); AT(MKDMly1Cat, anchor_index, 18);
SIZE(MKDMly1Header, 408);
AT(MKDMly1Header, key_count, 12); AT(MKDMly1Header, key_size, 14); AT(MKDMly1Header, layout_id, 16);
AT(MKDMly1Header, hit_mode, 24); AT(MKDMly1Header, flags, 25); AT(MKDMly1Header, row_count, 26);
AT(MKDMly1Header, wanted_h, 28); AT(MKDMly1Header, min_h, 32); AT(MKDMly1Header, deck, 36);
AT(MKDMly1Header, bar, 52); AT(MKDMly1Header, glass_band, 68); AT(MKDMly1Header, touchable, 84);
AT(MKDMly1Header, row_centers, 100); AT(MKDMly1Header, chevron, 132); AT(MKDMly1Header, idle, 172);
AT(MKDMly1Header, cats, 332); AT(MKDMly1Header, off_polys, 372); AT(MKDMly1Header, poly_count, 376);
AT(MKDMly1Header, off_verts, 380); AT(MKDMly1Header, vert_count, 384); AT(MKDMly1Header, off_buckets, 388);
AT(MKDMly1Header, off_bucket_keys, 392); AT(MKDMly1Header, bucket_key_count, 396);
AT(MKDMly1Header, off_styles, 400); AT(MKDMly1Header, style_count, 404);
SIZE(MKDMly1Key, 76);
AT(MKDMly1Key, angle, 16); AT(MKDMly1Key, hit_l, 20); AT(MKDMly1Key, hit_b, 32); AT(MKDMly1Key, aabb_x, 36);
AT(MKDMly1Key, aabb_h, 48); AT(MKDMly1Key, balloon_x, 52); AT(MKDMly1Key, balloon_y, 56);
AT(MKDMly1Key, shape_param, 60); AT(MKDMly1Key, shape, 64); AT(MKDMly1Key, pop_dir, 65);
AT(MKDMly1Key, legend_mode, 66); AT(MKDMly1Key, flags, 67); AT(MKDMly1Key, style, 68); AT(MKDMly1Key, slot, 70);
AT(MKDMly1Key, poly, 72); AT(MKDMly1Key, z, 74);
SIZE(MKDMly1Poly, 4); SIZE(MKDMly1Bucket, 4); SIZE(MKDMly1Style, 8);

SIZE(MKDMlc1Request, 24);
AT(MKDMlc1Request, cell_count, 12); AT(MKDMlc1Request, kind, 16); AT(MKDMlc1Request, surface, 17);
AT(MKDMlc1Request, text_scale, 20);
SIZE(MKDMlc1CellIn, 8); AT(MKDMlc1CellIn, natural_em, 4);
SIZE(MKDMlc1Header, 80);
AT(MKDMlc1Header, kind, 16); AT(MKDMlc1Header, track_kind, 17); AT(MKDMlc1Header, scroll_axis, 18);
AT(MKDMlc1Header, flags, 19); AT(MKDMlc1Header, content_w, 20); AT(MKDMlc1Header, track_len, 28);
AT(MKDMlc1Header, cells_id, 32); AT(MKDMlc1Header, layout_id, 40); AT(MKDMlc1Header, off_segments, 48);
AT(MKDMlc1Header, seg_count, 52); AT(MKDMlc1Header, off_polys, 56); AT(MKDMlc1Header, off_verts, 64);
AT(MKDMlc1Header, off_styles, 72); AT(MKDMlc1Header, style_count, 76);
SIZE(MKDMlc1Cell, 48);
AT(MKDMlc1Cell, angle, 16); AT(MKDMlc1Cell, s0, 20); AT(MKDMlc1Cell, text_max_w, 28); AT(MKDMlc1Cell, label_pt, 32);
AT(MKDMlc1Cell, hit_out, 36); AT(MKDMlc1Cell, shape, 40); AT(MKDMlc1Cell, flags, 41); AT(MKDMlc1Cell, style, 42);
AT(MKDMlc1Cell, poly, 44); AT(MKDMlc1Cell, src, 46);
SIZE(MKDMlc1Segment, 36); AT(MKDMlc1Segment, s_end, 32);
SIZE(MKDLayoutBox, 20);

SIZE(MKDThmHeader, 56);
AT(MKDThmHeader, byte_len, 8); AT(MKDThmHeader, section_count, 12); AT(MKDThmHeader, dir_entry_size, 14);
AT(MKDThmHeader, content_hash, 16); AT(MKDThmHeader, flags, 48); AT(MKDThmHeader, reserved, 52);
SIZE(MKDThmSection, 16); AT(MKDThmSection, version, 4); AT(MKDThmSection, offset, 8); AT(MKDThmSection, len, 12);
SIZE(MKDThmHint, 32);
AT(MKDThmHint, motion, 4); AT(MKDThmHint, rate_hz, 5); AT(MKDThmHint, field_clock_hz, 6);
AT(MKDThmHint, height_q8, 8); AT(MKDThmHint, env_axes, 24); AT(MKDThmHint, reserved, 28);
SIZE(MKDThmFeel, 16); AT(MKDThmFeel, cue_count, 6); AT(MKDThmFeel, off_sounds, 8); AT(MKDThmFeel, off_haptics, 12);
SIZE(MKDThmCue, 8); AT(MKDThmCue, pitch, 5);
SIZE(MKDThmSound, 8); AT(MKDThmSound, gain, 4);
SIZE(MKDThmAssets, 8);
SIZE(MKDThmAsset, 44); AT(MKDThmAsset, byte_len, 4); AT(MKDThmAsset, w_px, 8); AT(MKDThmAsset, sha256, 12);
SIZE(MKDThmFont, 24);
AT(MKDThmFont, glyph_count, 8); AT(MKDThmFont, format, 12); AT(MKDThmFont, em_px, 14);
AT(MKDThmFont, off_glyphs, 16); AT(MKDThmFont, off_pages, 20);
SIZE(MKDThmGlyph, 20);
AT(MKDThmGlyph, page, 4); AT(MKDThmGlyph, u_px, 6); AT(MKDThmGlyph, v_px, 8); AT(MKDThmGlyph, w_px, 10);
AT(MKDThmGlyph, x_off, 12); AT(MKDThmGlyph, advance_q4, 14); AT(MKDThmGlyph, reserved, 16);
SIZE(MKDThmShaders, 12); AT(MKDThmShaders, off_entries, 8);
SIZE(MKDThmShaderEntry, 12); AT(MKDThmShaderEntry, offset, 4); AT(MKDThmShaderEntry, len, 8);
SIZE(MKDThmDiag, 8);

SIZE(MKDEnv, 12);
AT(MKDEnv, battery, 4); AT(MKDEnv, known, 9); AT(MKDEnv, festival, 6); AT(MKDEnv, field_kind, 8);
SIZE(MKDKeyFace, 40); AT(MKDKeyFace, hint, 16); AT(MKDKeyFace, icon_id, 32); AT(MKDKeyFace, reserved1, 36);
SIZE(MKDCellText, 16);
SIZE(MKDBuildInput, 96);
AT(MKDBuildInput, flags, 4); AT(MKDBuildInput, layout_id, 8); AT(MKDBuildInput, cells_id, 16);
AT(MKDBuildInput, env, 24); AT(MKDBuildInput, scroll, 36); AT(MKDBuildInput, clock_ms, 40);
AT(MKDBuildInput, popup_key, 44); AT(MKDBuildInput, palette_index, 46); AT(MKDBuildInput, effects_tier, 47);
AT(MKDBuildInput, glass_shape_override, 48); AT(MKDBuildInput, glyph_scene, 49);
AT(MKDBuildInput, replay_max_version, 50); AT(MKDBuildInput, studio_flags, 51);
AT(MKDBuildInput, reserved1, 52); AT(MKDBuildInput, glyph_distance, 56); AT(MKDBuildInput, faces, 64);
AT(MKDBuildInput, face_count, 72); AT(MKDBuildInput, cell_texts, 80); AT(MKDBuildInput, cell_text_count, 88);
SIZE(MKDFrameState2, 248);
AT(MKDFrameState2, clock_ms, 4); AT(MKDFrameState2, combo, 16); AT(MKDFrameState2, return_age_ms, 24);
AT(MKDFrameState2, space_age_ms, 28); AT(MKDFrameState2, key_age_ms, 32); AT(MKDFrameState2, letter_age_ms, 36);
AT(MKDFrameState2, delete_age_ms, 40); AT(MKDFrameState2, pick_age_ms, 44); AT(MKDFrameState2, mode_age_ms, 48);
AT(MKDFrameState2, appear_age_ms, 52); AT(MKDFrameState2, dismiss_age_ms, 56); AT(MKDFrameState2, env, 60);
AT(MKDFrameState2, touches, 72); AT(MKDFrameState2, recent_hits, 120);
SIZE(MKDEvalTransform2, 40); AT(MKDEvalTransform2, fill_color, 28); AT(MKDEvalTransform2, hue_shift_rad, 36);

// The v1 frame state keeps its 204-byte layout (kdl_jni.rs reads it as a flat buffer).
SIZE(MKDFrameState, 204);
SIZE(MKDMpm1Header, 24); AT(MKDMpm1Header, entry_count, 12); AT(MKDMpm1Header, op_count, 16);
SIZE(MKDMpm1Entry, 16); AT(MKDMpm1Entry, kind, 8); AT(MKDMpm1Entry, index, 10); AT(MKDMpm1Entry, z, 12);
AT(MKDMpm1Entry, class_id, 15);

// The compile options grew a cancel token and a deadline behind the 40 bytes an older host passes.
_Static_assert(MKD_THM_COMPILE_OPTIONS_SIZE_V1 == 40, "MKD_THM_COMPILE_OPTIONS_SIZE_V1");
// A zeroed tail (an older host, a C or Swift zero initialiser) is no deadline: src/kdl/thm.rs THM_NO_DEADLINE.
_Static_assert(MKD_THM_NO_DEADLINE == 0, "MKD_THM_NO_DEADLINE");
SIZE(MKDThmCompileOptions, 56); AT(MKDThmCompileOptions, cancel, 40); AT(MKDThmCompileOptions, deadline_ms, 48);

// mkd_built_cats: src/kdl.rs MKDBuiltCat.
SIZE(MKDBuiltCat, 40); AT(MKDBuiltCat, rot, 4); AT(MKDBuiltCat, frame, 8); AT(MKDBuiltCat, shown, 24);
