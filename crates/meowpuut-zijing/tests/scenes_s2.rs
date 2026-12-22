//! 字景 scenes 5–8 (雪山、月、富士、香港) through the unified registry (see `common`).

mod common;

#[test]
fn scenes_check_validate_and_keep_moving() {
    common::scenes_check_validate_and_move(&["04_snow", "05_moon", "06_fuji", "07_hong_kong"], "ZIJING_S2_RENDER_DIR");
}
