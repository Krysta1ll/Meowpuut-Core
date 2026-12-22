//! 字景 scenes 1–4 (山野、海、街、竹林) through the unified registry (see `common`).

mod common;

#[test]
fn scenes_check_validate_and_keep_moving() {
    common::scenes_check_validate_and_move(&["00_hills", "01_sea", "02_street", "03_bamboo"], "ZIJING_S1_RENDERS");
}
