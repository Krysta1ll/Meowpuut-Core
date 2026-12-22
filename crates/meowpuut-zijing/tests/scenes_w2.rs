//! Web 字景 scenes 16–18 (暮橋、聽雨窗、雪站; own `kit { }` pairs, clock as `secs`) through the unified registry (see `common`).

mod common;

#[test]
fn scenes_check_validate_and_keep_moving() {
    common::scenes_check_validate_and_move(&["15_dusk_bridge", "16_rain_window", "17_winter_platform"], "ZIJING_W2_RENDER_DIR");
}
