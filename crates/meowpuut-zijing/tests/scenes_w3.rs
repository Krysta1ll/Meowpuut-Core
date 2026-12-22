//! Web 字景 scenes 19–22 (喵撲宇宙、海上日出、月下雙貓、第一行; host web kit) through the unified registry (see `common`).

mod common;

#[test]
fn scenes_check_validate_and_keep_moving() {
    common::scenes_check_validate_and_move(&["18_glyph_galaxy", "19_day_poster", "20_night_poster", "21_first_line"], "ZIJING_W3_RENDER_DIR");
}
