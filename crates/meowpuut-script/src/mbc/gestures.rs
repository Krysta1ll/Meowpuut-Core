//! Deterministic multi-touch gesture quantisation, tracking, and host event
//! routing (`CANVAS.md` §7.1–§7.3, `LANGUAGE.md` §8.6 #4–#5, G-17, CANVAS-LIMITS G-9).

use std::collections::VecDeque;
use std::f64::consts::PI;

use super::vm::{PadLayout, TouchSlot, VmEvent};
use crate::fold::math::{self, total};

pub const MAX_TOUCHES: usize = 5;
pub const MAX_EVENTS_PER_FRAME: usize = 8;
pub const SWIPE_MAX_SECS: f64 = 0.3;
pub const SWIPE_MIN_DIST: f64 = 24.0;
pub const IDLE_RESET_SECS: f64 = 1.0;
pub const PINCH_MIN: f64 = 0.25;
pub const PINCH_MAX: f64 = 4.0;
pub const PINCH_STEP: f64 = 1.0 / 64.0;
pub const ROTATE_STEP: f64 = PI / 64.0;
/// `touch.force` is quantised to `1/16` (`CANVAS-LIMITS.md` G-9): `0..=FORCE_STEPS` steps.
pub const FORCE_STEPS: u8 = 16;

/// Touch event phase (`CANVAS.md` §7.1, `LANGUAGE.md` §16.5 `MPLEvent.phase`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum TouchPhase {
    Down = 0,
    Move = 1,
    Up = 2,
    Cancel = 3,
}

impl TouchPhase {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Down),
            1 => Some(Self::Move),
            2 => Some(Self::Up),
            3 => Some(Self::Cancel),
            _ => None,
        }
    }
}

/// Ordinal of `touch.swipe` (`check::sig::enums::TOUCH_SWIPE`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[repr(u8)]
pub enum SwipeDir {
    #[default]
    None = 0,
    Left = 1,
    Right = 2,
    Up = 3,
    Down = 4,
}

impl SwipeDir {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Left),
            2 => Some(Self::Right),
            3 => Some(Self::Up),
            4 => Some(Self::Down),
            _ => None,
        }
    }
}

/// Quantised multi-touch gesture snapshot exposed to `touch.delta/pinch/rotate/swipe`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TouchGestures {
    pub delta: [[f64; 2]; MAX_TOUCHES],
    pub pinch: f64,
    pub rotate: f64,
    pub swipe: SwipeDir,
}

impl Default for TouchGestures {
    fn default() -> Self {
        Self {
            delta: [[0.0; 2]; MAX_TOUCHES],
            pinch: 1.0,
            rotate: 0.0,
            swipe: SwipeDir::None,
        }
    }
}

impl TouchGestures {
    /// Applies the `CANVAS.md` §7.3 quantisation and clamps to host-supplied values.
    pub fn quantized(self, unit: TouchUnit) -> Self {
        let mut delta = [[0.0; 2]; MAX_TOUCHES];
        for (dst, src) in delta.iter_mut().zip(self.delta.iter()) {
            dst[0] = quantize_unit(src[0], unit);
            dst[1] = quantize_unit(src[1], unit);
        }
        Self {
            delta,
            pinch: quantize_pinch(self.pinch),
            rotate: quantize_rotate(self.rotate),
            swipe: self.swipe,
        }
    }
}

fn zero_norm(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

/// Grid of touch coordinates and deltas (`C§7.3`, `L§8.6` #4): `keyboard.canvas` has no typing
/// (`C§5.3`) so it gets 1 unit; every other host keeps the 4-unit grid its carts shipped with.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TouchUnit {
    One,
    #[default]
    Four,
}

impl TouchUnit {
    pub const fn step(self) -> f64 {
        match self {
            Self::One => 1.0,
            Self::Four => 4.0,
        }
    }
}

/// Quantises a view-space coordinate or displacement to `unit` logical units.
pub fn quantize_unit(v: f64, unit: TouchUnit) -> f64 {
    let step = unit.step();
    zero_norm((total(v) / step).round() * step)
}

/// Quantises a `0..=1` pressure to `1/16` steps (`0..=16`); non-finite input is `0`.
pub fn quantize_force_q(v: f64) -> u8 {
    (total(v).clamp(0.0, 1.0) * f64::from(FORCE_STEPS)).round() as u8
}

/// Clamps pinch scale to `[0.25, 4.0]` and quantises to `1/64` (`C§7.3`).
pub fn quantize_pinch(v: f64) -> f64 {
    let clamped = total(v).clamp(PINCH_MIN, PINCH_MAX);
    zero_norm((clamped * 64.0).round() * PINCH_STEP)
}

/// Wraps an angle in radians to `(-π, π]`.
pub fn wrap_pi(rad: f64) -> f64 {
    let mut a = total(rad);
    let tau = 2.0 * PI;
    if a > PI || a <= -PI {
        a -= tau * ((a + PI) / tau).floor();
        if a <= -PI {
            a += tau;
        }
    }
    zero_norm(a)
}

/// Clamps rotation angle to `[-π, π]` and quantises to `π/64` (`C§7.3`).
pub fn quantize_rotate(v: f64) -> f64 {
    let clamped = total(v).clamp(-PI, PI);
    let steps = (clamped / ROTATE_STEP).round().clamp(-64.0, 64.0);
    zero_norm(steps * ROTATE_STEP)
}

/// Evaluates the `CANVAS.md` §7.3 swipe rule: `elapsed <= 0.3 s` and distance `>= 24` units.
pub fn classify_swipe(dx: f64, dy: f64, elapsed_secs: f64) -> SwipeDir {
    if !elapsed_secs.is_finite() || elapsed_secs < 0.0 || elapsed_secs > SWIPE_MAX_SECS + 1e-9 {
        return SwipeDir::None;
    }
    let (dx, dy) = (total(dx), total(dy));
    if dx * dx + dy * dy < SWIPE_MIN_DIST * SWIPE_MIN_DIST {
        return SwipeDir::None;
    }
    if dx.abs() >= dy.abs() {
        if dx > 0.0 { SwipeDir::Right } else { SwipeDir::Left }
    } else if dy > 0.0 {
        SwipeDir::Down
    } else {
        SwipeDir::Up
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct FingerTrack {
    active: bool,
    start_x: f64,
    start_y: f64,
    start_time_s: f64,
    prev_frame_x: f64,
    prev_frame_y: f64,
    cur_x: f64,
    cur_y: f64,
    moved_this_frame: bool,
}

/// Per-VM deterministic gesture state updated on `Touch` and `Tick` events.
#[derive(Clone, Default, Debug)]
pub(crate) struct GestureTracker {
    fingers: [FingerTrack; MAX_TOUCHES],
    pair_anchor: Option<(usize, usize, f64, f64)>,
    elapsed_secs: f64,
    idle_secs: f64,
    swipe_fresh: bool,
}

impl GestureTracker {
    pub(crate) fn on_touch(
        &mut self,
        id: usize,
        phase: TouchPhase,
        qx: f64,
        qy: f64,
        unit: TouchUnit,
        touches: &[TouchSlot; MAX_TOUCHES],
        gestures: &mut TouchGestures,
    ) {
        match phase {
            TouchPhase::Down => {
                if !self.swipe_fresh {
                    gestures.swipe = SwipeDir::None;
                }
                self.idle_secs = 0.0;
                self.fingers[id] = FingerTrack {
                    active: true,
                    start_x: qx,
                    start_y: qy,
                    start_time_s: self.elapsed_secs,
                    prev_frame_x: qx,
                    prev_frame_y: qy,
                    cur_x: qx,
                    cur_y: qy,
                    moved_this_frame: false,
                };
                gestures.delta[id] = [0.0, 0.0];
            }
            TouchPhase::Move => {
                self.idle_secs = 0.0;
                let f = &mut self.fingers[id];
                if !f.active {
                    *f = FingerTrack {
                        active: true,
                        start_x: qx,
                        start_y: qy,
                        start_time_s: self.elapsed_secs,
                        prev_frame_x: qx,
                        prev_frame_y: qy,
                        cur_x: qx,
                        cur_y: qy,
                        moved_this_frame: false,
                    };
                }
                f.cur_x = qx;
                f.cur_y = qy;
                f.moved_this_frame = true;
                gestures.delta[id] = [quantize_unit(qx - f.prev_frame_x, unit), quantize_unit(qy - f.prev_frame_y, unit)];
            }
            TouchPhase::Up => {
                let f = self.fingers[id];
                if f.active {
                    let dir = classify_swipe(qx - f.start_x, qy - f.start_y, self.elapsed_secs - f.start_time_s);
                    if dir != SwipeDir::None {
                        gestures.swipe = dir;
                        self.swipe_fresh = true;
                    }
                }
                self.fingers[id] = FingerTrack::default();
                gestures.delta[id] = [0.0, 0.0];
                if !touches.iter().any(|t| t.down) {
                    self.idle_secs = 0.0;
                }
            }
            TouchPhase::Cancel => {
                // `CANVAS.md` §7.3: `"cancel"` never produces `swipe`.
                self.fingers[id] = FingerTrack::default();
                gestures.delta[id] = [0.0, 0.0];
                if !touches.iter().any(|t| t.down) {
                    self.idle_secs = 0.0;
                }
            }
        }
        self.update_pinch_rotate(touches, gestures);
    }

    pub(crate) fn on_tick(
        &mut self,
        dt: f64,
        touches: &mut [TouchSlot; MAX_TOUCHES],
        gestures: &mut TouchGestures,
    ) {
        self.elapsed_secs += dt;
        if self.swipe_fresh {
            self.swipe_fresh = false;
        } else {
            gestures.swipe = SwipeDir::None;
        }
        for (i, f) in self.fingers.iter_mut().enumerate() {
            if f.active {
                if f.moved_this_frame {
                    f.prev_frame_x = f.cur_x;
                    f.prev_frame_y = f.cur_y;
                    f.moved_this_frame = false;
                } else {
                    gestures.delta[i] = [0.0, 0.0];
                }
            } else if !touches[i].down {
                gestures.delta[i] = [0.0, 0.0];
            }
        }
        if touches.iter().any(|t| t.down) {
            self.idle_secs = 0.0;
        } else {
            self.idle_secs += dt;
            if self.idle_secs >= IDLE_RESET_SECS - 1e-9 {
                *touches = [TouchSlot::default(); MAX_TOUCHES];
                *gestures = TouchGestures::default();
                self.pair_anchor = None;
            }
        }
    }

    pub(crate) fn sync_touches(&mut self, touches: &[TouchSlot; MAX_TOUCHES]) {
        for (f, t) in self.fingers.iter_mut().zip(touches.iter()) {
            if t.down {
                if !f.active {
                    *f = FingerTrack {
                        active: true,
                        start_x: t.x,
                        start_y: t.y,
                        start_time_s: self.elapsed_secs,
                        prev_frame_x: t.x,
                        prev_frame_y: t.y,
                        cur_x: t.x,
                        cur_y: t.y,
                        moved_this_frame: false,
                    };
                } else {
                    f.cur_x = t.x;
                    f.cur_y = t.y;
                }
            } else {
                *f = FingerTrack::default();
            }
        }
        if touches.iter().any(|t| t.down) {
            self.idle_secs = 0.0;
        }
    }

    pub(crate) fn note_host_gestures(&mut self, gestures: &TouchGestures, touches: &[TouchSlot; MAX_TOUCHES]) {
        self.swipe_fresh = gestures.swipe != SwipeDir::None;
        if touches.iter().any(|t| t.down) || *gestures != TouchGestures::default() {
            self.idle_secs = 0.0;
        }
    }

    fn update_pinch_rotate(
        &mut self,
        touches: &[TouchSlot; MAX_TOUCHES],
        gestures: &mut TouchGestures,
    ) {
        let mut active = [0usize; 2];
        let mut count = 0usize;
        for (i, t) in touches.iter().enumerate() {
            if t.down {
                active[count] = i;
                count += 1;
                if count == 2 {
                    break;
                }
            }
        }
        if count < 2 {
            self.pair_anchor = None;
            gestures.pinch = 1.0;
            gestures.rotate = 0.0;
            return;
        }
        let (a, b) = (active[0], active[1]);
        let dx = touches[b].x - touches[a].x;
        let dy = touches[b].y - touches[a].y;
        let dist = (dx * dx + dy * dy).sqrt();
        // View space has +x right, +y down, so `atan2(dy, dx)` increases clockwise.
        let angle = math::atan2(dy, dx);
        match self.pair_anchor {
            Some((pa, pb, base_dist, base_angle)) if pa == a && pb == b => {
                gestures.pinch = if base_dist > 0.0 { quantize_pinch(dist / base_dist) } else { 1.0 };
                gestures.rotate = if base_dist > 0.0 && dist > 0.0 {
                    quantize_rotate(wrap_pi(angle - base_angle))
                } else {
                    0.0
                };
            }
            _ => {
                self.pair_anchor = Some((a, b, dist, angle));
                gestures.pinch = 1.0;
                gestures.rotate = 0.0;
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct RoutedPointer {
    host_id: u64,
    pad: Option<u8>,
    last_x: f64,
    last_y: f64,
}

/// Deterministic multi-touch & pad event router (`CANVAS.md` §7.1, §7.3):
/// - ≤ 5 simultaneous pointers (lowest free id `0..=4`; 6th ignored)
/// - `press` before `touch("down")`; `touch("up"|"cancel")` before `release`
/// - ≤ 1 coalesced `move` per finger per frame (last position kept)
/// - ≤ 8 events per frame: excess `move`s dropped first; `down`/`up`/`cancel`/`press`/`release` deferred, never dropped.
/// - pressure (`pointer_force`) is latched state read by the host once per frame, not an event: it never
///   consumes the 8-event budget.
#[derive(Clone, Debug)]
pub struct TouchRouter {
    layout: PadLayout,
    slots: [Option<RoutedPointer>; MAX_TOUCHES],
    priority_queue: VecDeque<VmEvent>,
    pending_moves: [Option<(f64, f64)>; MAX_TOUCHES],
    force_q: [u8; MAX_TOUCHES],
    has_force: bool,
    unit: TouchUnit,
}

impl TouchRouter {
    pub fn new(layout: PadLayout) -> Self {
        Self {
            layout,
            slots: [None; MAX_TOUCHES],
            priority_queue: VecDeque::new(),
            pending_moves: [None; MAX_TOUCHES],
            force_q: [0; MAX_TOUCHES],
            has_force: false,
            unit: TouchUnit::Four,
        }
    }

    /// Switches the coordinate grid (default [`TouchUnit::Four`]; `keyboard.canvas` hosts use `One`).
    /// Set it before the first `pointer_down`.
    pub fn set_unit(&mut self, unit: TouchUnit) {
        self.unit = unit;
    }

    pub fn set_layout(&mut self, layout: PadLayout) {
        self.layout = layout;
    }

    pub fn active_count(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    pub fn pending_priority_len(&self) -> usize {
        self.priority_queue.len()
    }

    /// Registers a new pointer press. Returns the assigned slot (`0..=4`), or `None` if all 5 slots are busy.
    pub fn pointer_down(&mut self, host_id: u64, x: f64, y: f64) -> Option<u8> {
        if let Some(existing) = self.find_slot(host_id) {
            return Some(existing as u8);
        }
        let slot = self.slots.iter().position(|s| s.is_none())?;
        let (qx, qy) = (quantize_unit(x, self.unit), quantize_unit(y, self.unit));
        let pad_idx = self.layout.at(qx, qy);
        let pad = (pad_idx >= 0).then_some(pad_idx as u8);
        self.slots[slot] = Some(RoutedPointer { host_id, pad, last_x: qx, last_y: qy });
        self.pending_moves[slot] = None;
        self.force_q[slot] = 0;
        if let Some(p) = pad {
            self.priority_queue.push_back(VmEvent::Press {
                pad: p,
                touch_id: slot as u8,
                x: qx,
                y: qy,
            });
        }
        self.priority_queue.push_back(VmEvent::Touch {
            id: slot as u8,
            phase: TouchPhase::Down as u8,
            x: qx,
            y: qy,
        });
        Some(slot as u8)
    }

    /// Records pointer motion, coalescing to the latest position within the current frame.
    pub fn pointer_move(&mut self, host_id: u64, x: f64, y: f64) {
        let Some(slot) = self.find_slot(host_id) else {
            return;
        };
        let (qx, qy) = (quantize_unit(x, self.unit), quantize_unit(y, self.unit));
        if let Some(p) = &mut self.slots[slot] {
            p.last_x = qx;
            p.last_y = qy;
        }
        self.pending_moves[slot] = Some((qx, qy));
    }

    /// Records the pressure (`0..=1`, quantised to `1/16`) of a live pointer and marks the device as
    /// pressure-capable (`touch.hasForce`) for the rest of this router's life. Unknown ids are ignored.
    pub fn pointer_force(&mut self, host_id: u64, force: f64) {
        let Some(slot) = self.find_slot(host_id) else {
            return;
        };
        self.force_q[slot] = quantize_force_q(force);
        self.has_force = true;
    }

    /// Latched pressure for the VM's `touch.force` / `touch.hasForce`: `1/16` steps per slot (`0` for
    /// lifted pointers) and whether the host ever reported pressure.
    pub fn forces(&self) -> ([u8; MAX_TOUCHES], bool) {
        (self.force_q, self.has_force)
    }

    /// Ends a pointer normally: `touch("up")` then `release` (if bound to a pad).
    pub fn pointer_up(&mut self, host_id: u64, x: f64, y: f64) {
        let Some(slot) = self.find_slot(host_id) else {
            return;
        };
        let ptr = self.slots[slot].take().expect("slot found");
        self.pending_moves[slot] = None;
        self.force_q[slot] = 0;
        let (qx, qy) = (quantize_unit(x, self.unit), quantize_unit(y, self.unit));
        self.priority_queue.push_back(VmEvent::Touch {
            id: slot as u8,
            phase: TouchPhase::Up as u8,
            x: qx,
            y: qy,
        });
        if let Some(pad) = ptr.pad {
            self.priority_queue.push_back(VmEvent::Release {
                pad,
                touch_id: slot as u8,
                x: qx,
                y: qy,
            });
        }
    }

    /// Cancels a pointer (OS interruption / focus loss): `touch("cancel")` then `release`.
    pub fn pointer_cancel(&mut self, host_id: u64) {
        let Some(slot) = self.find_slot(host_id) else {
            return;
        };
        self.cancel_slot(slot);
    }

    /// Cancels every active pointer in slot order `0..5` (e.g. `web.playground` blur).
    pub fn cancel_all(&mut self) {
        for slot in 0..MAX_TOUCHES {
            if self.slots[slot].is_some() {
                self.cancel_slot(slot);
            }
        }
    }

    /// Drains up to `MAX_EVENTS_PER_FRAME` (8) events for one VM tick.
    pub fn drain_frame(&mut self) -> Vec<VmEvent> {
        let mut out = Vec::with_capacity(MAX_EVENTS_PER_FRAME);
        while out.len() < MAX_EVENTS_PER_FRAME {
            let Some(ev) = self.priority_queue.pop_front() else {
                break;
            };
            out.push(ev);
        }
        for slot in 0..MAX_TOUCHES {
            if let Some((qx, qy)) = self.pending_moves[slot].take() {
                if out.len() < MAX_EVENTS_PER_FRAME {
                    out.push(VmEvent::Touch {
                        id: slot as u8,
                        phase: TouchPhase::Move as u8,
                        x: qx,
                        y: qy,
                    });
                }
            }
        }
        out
    }

    fn find_slot(&self, host_id: u64) -> Option<usize> {
        self.slots.iter().position(|s| matches!(s, Some(p) if p.host_id == host_id))
    }

    fn cancel_slot(&mut self, slot: usize) {
        let ptr = self.slots[slot].take().expect("active slot");
        self.pending_moves[slot] = None;
        self.force_q[slot] = 0;
        self.priority_queue.push_back(VmEvent::Touch {
            id: slot as u8,
            phase: TouchPhase::Cancel as u8,
            x: ptr.last_x,
            y: ptr.last_y,
        });
        if let Some(pad) = ptr.pad {
            self.priority_queue.push_back(VmEvent::Release {
                pad,
                touch_id: slot as u8,
                x: ptr.last_x,
                y: ptr.last_y,
            });
        }
    }
}

/// Maps a physical QWERTY `KeyboardEvent.code` (`"KeyQ"`..`"KeyM"`) to a pad index
/// for `web.playground` (`CANVAS.md` §7.3). Never accepts character values (`KeyboardEvent.key`),
/// and never intercepts `"Tab"` or `"Escape"`.
pub fn qwerty_code_to_pad(code: &str, layout: PadLayout) -> Option<u8> {
    const KEYS_CODES: [&str; 26] = [
        "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP",
        "KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK", "KeyL",
        "KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "KeyN", "KeyM",
    ];
    let key_idx = KEYS_CODES.iter().position(|&c| c == code)? as i32;
    match layout {
        PadLayout::None => None,
        PadLayout::One => Some(0),
        PadLayout::Two => {
            let [x, y, w, h] = PadLayout::Keys.rect(key_idx);
            let idx = PadLayout::Two.at(x + 0.5 * w, y + 0.5 * h);
            (idx >= 0).then_some(idx as u8)
        }
        PadLayout::Keys => Some(key_idx as u8),
    }
}
