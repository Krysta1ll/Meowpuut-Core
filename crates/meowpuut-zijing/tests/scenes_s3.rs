//! 字景 scenes 9–12 (火山、沙漠、紅葉、月球) through the unified registry (see `common`).

mod common;

#[test]
fn scenes_check_validate_and_keep_moving() {
    common::scenes_check_validate_and_move(&["08_volcano", "09_desert", "10_maple", "11_lunar"], "ZIJING_S3_RENDERS");
}
