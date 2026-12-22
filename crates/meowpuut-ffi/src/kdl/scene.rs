//! The movements of a version-4 list (`POSE`, `RIG`; `MDL1.md` §3.10): the host tells what was touched and reads one
//! matrix and alpha for each `POSE`, in list order. One scene for each surface, on its own thread.

use std::panic::{catch_unwind, AssertUnwindSafe};

use meowpuut_script::drawlist::{Scene, SceneEvent};

use super::{slice_in, ERR_ARG, ERR_CAPACITY, ERR_INTERNAL};

/// Floats `mkd_scene_frame` writes for each pose: the matrix (a b c d tx ty), then the alpha.
pub const MKD_POSE_FLOATS: usize = 7;

/// Floats `mkd_scene_live` writes: `mew_hits` and `mew_hitKeys` (8 × 4 each), then `mew_stir` (2).
pub const MKD_LIVE_FLOATS: usize = meowpuut_script::drawlist::LIVE_FLOATS;

/// What `mkd_scene_tell` takes as `kind`.
pub const MKD_SCENE_DOWN: u8 = 0;
pub const MKD_SCENE_MOVE: u8 = 1;
pub const MKD_SCENE_UP: u8 = 2;
pub const MKD_SCENE_CANCEL: u8 = 3;
pub const MKD_SCENE_DELETE: u8 = 4;
pub const MKD_SCENE_PICK: u8 = 5;
pub const MKD_SCENE_LINE: u8 = 6;
pub const MKD_SCENE_REST: u8 = 7;

/// A scene and the buffers its frames are written in.
#[derive(Default)]
pub struct MKDScene {
    scene: Scene,
    poses: Vec<meowpuut_script::drawlist::PoseOut>,
    floats: Vec<f32>,
}

impl MKDScene {
    /// `list` must be valid. Returns how many poses it has.
    pub(crate) fn load(&mut self, list: &[u8], now_ms: f64) -> usize {
        self.scene.load(list, now_ms);
        self.scene.frame(now_ms, &mut self.poses);
        self.poses.len()
    }

    pub(crate) fn tell(&mut self, kind: u8, key: u16, x: f32, now_ms: f64) -> i32 {
        let event = match kind {
            MKD_SCENE_DOWN => SceneEvent::Down { key, x },
            MKD_SCENE_MOVE => SceneEvent::Move { key, x },
            MKD_SCENE_UP => SceneEvent::Up { key },
            MKD_SCENE_CANCEL => SceneEvent::Cancel,
            MKD_SCENE_DELETE => SceneEvent::Delete,
            MKD_SCENE_PICK => SceneEvent::Pick,
            MKD_SCENE_LINE => SceneEvent::NewLine,
            MKD_SCENE_REST => SceneEvent::Rest,
            _ => return ERR_ARG,
        };
        self.scene.tell(event, now_ms);
        0
    }

    /// The poses at `now_ms` and the wait: 0 = draw the next frame too, -1 = until something is told.
    pub(crate) fn frame(&mut self, now_ms: f64) -> (impl ExactSizeIterator<Item = [f32; MKD_POSE_FLOATS]> + '_, f32) {
        let wait = self.scene.frame(now_ms, &mut self.poses).unwrap_or(-1.0);
        (self.poses.iter().map(|p| [p.m[0], p.m[1], p.m[2], p.m[3], p.m[4], p.m[5], p.alpha]), wait)
    }

    pub(crate) fn live(&self, now_ms: f64) -> Option<[f32; MKD_LIVE_FLOATS]> {
        self.scene.live(now_ms)
    }

    pub(crate) fn picture(&self) -> Option<(usize, usize, u32, &[u8])> {
        self.scene.picture()
    }

    /// The wait, then [`MKD_POSE_FLOATS`] floats for each pose (the JNI host reads them in one copy).
    pub(crate) fn frame_floats(&mut self, now_ms: f64) -> &[f32] {
        let mut floats = std::mem::take(&mut self.floats);
        let (poses, wait) = self.frame(now_ms);
        floats.clear();
        floats.push(wait);
        floats.extend(poses.flatten());
        self.floats = floats;
        &self.floats
    }
}

/// A scene with nothing in it; free it with `mkd_scene_free`.
#[allow(unsafe_code)]
#[no_mangle]
pub extern "C" fn mkd_scene_new() -> *mut MKDScene {
    Box::into_raw(Box::default())
}

/// # Safety
/// `scene` came from `mkd_scene_new` and is not used again (NULL is fine).
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_scene_free(scene: *mut MKDScene) {
    if !scene.is_null() {
        // SAFETY: forwarded caller contract.
        drop(unsafe { Box::from_raw(scene) });
    }
}

/// Takes the list the host draws from now on (the bytes of a `mkd_build_*`, or any list `mkd_validate` passed). What
/// is pressed and how the puppet is go on where the new list still has them. Returns the number of its poses, or `-1`.
///
/// # Safety
/// `scene` is live and used by one thread at a time; `mdl` is readable for `len` bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_scene_load(scene: *mut MKDScene, mdl: *const u8, len: usize, now_ms: f64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: forwarded caller contract.
        let (Some(scene), Some(list)) = (unsafe { scene.as_mut() }, unsafe { slice_in(mdl, len) }) else { return ERR_ARG };
        if !now_ms.is_finite() {
            return ERR_ARG;
        }
        scene.load(list, now_ms) as i32
    }))
    .unwrap_or(ERR_INTERNAL)
}

/// Tells the scene one thing (`MKD_SCENE_*`); `key` and `x` (pt) count for down, move and up.
///
/// # Safety
/// As [`mkd_scene_load`].
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_scene_tell(scene: *mut MKDScene, kind: u8, key: u16, x: f32, now_ms: f64) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: forwarded caller contract.
        let Some(scene) = (unsafe { scene.as_mut() }) else { return ERR_ARG };
        if !now_ms.is_finite() || !x.is_finite() {
            return ERR_ARG;
        }
        scene.tell(kind, key, x, now_ms)
    }))
    .unwrap_or(ERR_INTERNAL)
}

/// Writes the poses at `now_ms`, [`MKD_POSE_FLOATS`] floats each in list order, and how long (ms) they stay as they
/// are: 0 = draw the next frame too, -1 = until something is told. Returns their number, `-7` when `cap` (in poses) is
/// smaller.
///
/// # Safety
/// As [`mkd_scene_load`]; `out` is writable for `cap * MKD_POSE_FLOATS` floats and `wait_ms` for one.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_scene_frame(scene: *mut MKDScene, now_ms: f64, out: *mut f32, cap: usize, wait_ms: *mut f32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: forwarded caller contract.
        let Some(scene) = (unsafe { scene.as_mut() }) else { return ERR_ARG };
        if !now_ms.is_finite() || wait_ms.is_null() || (out.is_null() && cap > 0) {
            return ERR_ARG;
        }
        let (poses, wait) = scene.frame(now_ms);
        let n = poses.len();
        if n > cap {
            return ERR_CAPACITY;
        }
        for (i, p) in poses.enumerate() {
            // SAFETY: `i < cap`, and `out` holds `cap * MKD_POSE_FLOATS` floats.
            unsafe { std::ptr::copy_nonoverlapping(p.as_ptr(), out.add(i * MKD_POSE_FLOATS), MKD_POSE_FLOATS) };
        }
        // SAFETY: non-null and writable per the caller contract.
        unsafe { wait_ms.write(wait) };
        n as i32
    }))
    .unwrap_or(ERR_INTERNAL)
}

/// Writes what the deck shader reads of the last presses at `now_ms` ([`MKD_LIVE_FLOATS`] floats). 1 = written, 0 = the
/// list has no `FIELD`: its shaders read none of it.
///
/// # Safety
/// As [`mkd_scene_load`]; `out` is writable for [`MKD_LIVE_FLOATS`] floats.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_scene_live(scene: *const MKDScene, now_ms: f64, out: *mut f32) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: forwarded caller contract.
        let Some(scene) = (unsafe { scene.as_ref() }) else { return ERR_ARG };
        if !now_ms.is_finite() || out.is_null() {
            return ERR_ARG;
        }
        let Some(live) = scene.live(now_ms) else { return 0 };
        // SAFETY: `out` holds `MKD_LIVE_FLOATS` floats per the caller contract.
        unsafe { std::ptr::copy_nonoverlapping(live.as_ptr(), out, live.len()) };
        1
    }))
    .unwrap_or(ERR_INTERNAL)
}

/// The picture a deck shader samples (`mew_field`): `*w * *h * 4` bytes, RGBA, top row first, 1 px a pt. NULL: the list has
/// no `FIELD`. `*revision` is another number when the picture is another. The bytes live until the next `mkd_scene_load`.
///
/// # Safety
/// As [`mkd_scene_load`]; the three outputs are writable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_scene_field(scene: *const MKDScene, w: *mut u32, h: *mut u32, revision: *mut u32) -> *const u8 {
    // SAFETY: forwarded caller contract.
    let Some((pw, ph, rev, bytes)) = (unsafe { scene.as_ref() }).and_then(MKDScene::picture) else { return std::ptr::null() };
    if w.is_null() || h.is_null() || revision.is_null() {
        return std::ptr::null();
    }
    // SAFETY: non-null and writable per the caller contract.
    unsafe {
        w.write(pw as u32);
        h.write(ph as u32);
        revision.write(rev);
    }
    bytes.as_ptr()
}
