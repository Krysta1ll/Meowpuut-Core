//! Canonical posters, the interaction preview and the output gate
//! (`LANGUAGE.md` §8.5, §7 step 13; `E-SAF-003`, `E-SAF-004`).
//!
//! Core builds the poster list so every device shows the same bytes: the
//! seed and the environment are fixed here, never by a platform. Platforms
//! render the list once on their GPU replayer and cache it; the QR gate reads
//! back that one render ([`qr_scan`]), so no CPU raster of a poster runs on device.

use meowpuut_script::check::{blocked_literal, CartValues, Gate};
use meowpuut_script::drawlist::{decode_text_box, OpIter, OP_GLYPH_RUN, OP_TEXT, OP_TEXT_BOX};
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::limits::STREAM_IMAGE_MAX_SIDE;
use meowpuut_script::mbc::vm::{PadLayout, Vm, VmEnv, VmError, VmEvent, VmTrap};
use meowpuut_script::mbc::{Policy, TouchRouter};
use meowpuut_script::{Code, ParamOverrides, Report};

#[cfg(any(feature = "motion-poster", test))]
mod pack;
#[cfg(any(feature = "motion-poster", test))]
pub use pack::{pack_motion, PackError, Packed, StaticWhy, MOTION_MAX_BYTES, MOTION_MAX_FRAMES};

/// Ticks the interaction preview runs after the poster state (§8.5).
pub const PREVIEW_TICKS: u32 = 90;

/// Which list [`bake`] returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// `on start`, `cart.poster` ticks without input, `view`.
    Poster,
    /// The poster state, then 90 ticks of the §8.5 synthetic input, `view`.
    Preview,
}

/// Why a bake produced no list.
#[derive(Debug)]
pub enum BakeError {
    /// The source does not parse, check or compile for the host; the spans
    /// index `source` (the canonical text once the input parsed).
    Compile { source: String, report: Box<Report> },
    /// The host has no view entry point (`keyboard.theme`, `kit`) or the module failed verification.
    Vm(VmError),
    /// The preview was asked for on a host that grants neither `pads` nor `touch`.
    NoInput,
    /// A handler or `view` trapped on something other than fuel.
    Trap(VmTrap),
    /// The output gate hit: `E-SAF-003` (text) with the reason.
    Gate { code: Code, why: &'static str },
}

/// FNV-1a 64 over bytes: the poster seed of §8.5.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The canonical poster environment (§8.5): built-in default kit, light,
/// `zh`, no Reduce Motion or Low Power, clock/date 2026-01-01 10:00 (a Thursday).
/// `base` carries what the VM derived from the host and the cart (box, rate, pads).
pub fn canonical_env(base: &VmEnv) -> VmEnv {
    let kit = VmEnv::default();
    VmEnv {
        box_w: base.box_w,
        box_h: base.box_h,
        rate: base.rate,
        pad_layout: base.pad_layout,
        scheme: 0,
        locale: 0,
        reduce_motion: false,
        low_power: false,
        clock_hour: 10,
        clock_minute: 0,
        date_year: 2026,
        date_month: 1,
        date_day: 1,
        date_weekday: 4,
        date_day_of_year: 1,
        ..kit
    }
}

/// Bakes the poster or the interaction preview of `source` for `host`.
///
/// `user` is `None` for the canonical poster (byte-identical everywhere). For
/// the menu thumbnail (§8.5, not cross-device) it carries the user's kit and
/// appearance: `scheme`, `kit_*` replace the canonical ones, everything else
/// stays canonical. The returned list passed the text gate ([`text_gate`]).
pub fn bake(source: &str, host: HostId, which: Which, user: Option<&VmEnv>) -> Result<Vec<u8>, BakeError> {
    let caps = host.profile().caps;
    if which == Which::Preview && !caps.contains(Cap::Pads) && !caps.contains(Cap::Touch) {
        return Err(BakeError::NoInput);
    }
    let (mut vm, _) = poster_state(source, host, user)?;
    if which == Which::Preview {
        let mut input = SyntheticInput::new(&vm, caps);
        for t in 1..=PREVIEW_TICKS {
            input.tick(&mut vm, t)?;
        }
    }
    let mdl = vm.render_view(0).map_err(BakeError::Trap)?.mdl.to_vec();
    if let Some(why) = text_gate(&mdl) {
        return Err(BakeError::Gate { code: Code::ESaf003, why });
    }
    Ok(mdl)
}

/// The VM after `on start` and `cart.poster` ticks in the poster environment (canonical, or the
/// user's look), with the cart values: the state every poster, preview and motion frame starts from.
fn poster_state(source: &str, host: HostId, user: Option<&VmEnv>) -> Result<(Vm, CartValues), BakeError> {
    let caps = host.profile().caps;
    let canonical = meowpuut_script::format(source)
        .map_err(|report| BakeError::Compile { source: source.to_owned(), report })?
        .value;
    let policy = Policy { host, granted: caps };
    let (module, cart, _) = match meowpuut_script::compile_mbc_cart(&canonical, &policy, &ParamOverrides::default()) {
        Ok(out) => out.value,
        Err(report) => return Err(BakeError::Compile { source: canonical, report }),
    };
    let mut vm = Vm::new(&module, &policy, fnv1a64(canonical.as_bytes())).map_err(BakeError::Vm)?;

    let mut base = vm.env().clone();
    base.pad_layout = match (cart.pad_count, cart.pad_rows) {
        (0, _) => PadLayout::None,
        (1, _) => PadLayout::One,
        (2, _) => PadLayout::Two,
        (26, 3) => PadLayout::Keys,
        (count, rows) => unreachable!("checker folded an unknown pad layout ({count} pads, {rows} rows)"),
    };
    if let Some(rate) = cart.rate.or(host.profile().budgets.rate_default) {
        base.rate = f64::from(rate);
    }
    let mut env = canonical_env(&base);
    if let Some(u) = user {
        env.scheme = u.scheme;
        env.kit_colors = u.kit_colors;
        env.kit_radius = u.kit_radius;
        env.kit_stroke = u.kit_stroke;
        env.kit_font = u.kit_font;
        env.kit_material.clone_from(&u.kit_material);
        env.kit_motif.clone_from(&u.kit_motif);
    }
    vm.set_env(env).map_err(BakeError::Vm)?;

    run(&mut vm, VmEvent::Start)?;
    for _ in 0..cart.poster {
        run(&mut vm, VmEvent::Tick)?;
    }
    Ok((vm, cart))
}

/// Frames a second of a motion poster (CANVAS-LIMITS G-11), before whole-tick rounding.
pub const MOTION_FPS: u32 = 15;

/// The per-frame draw lists of a motion poster (CANVAS-LIMITS G-11, step 1 of 2). The host
/// renders each list with its own replayer at `px_w` × `px_h` and hands the pixels to
/// `pack_motion` (step 2); Core never rasterizes a poster on device (L§7 step 13).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MotionLists {
    /// Pixel size to render every frame at: the view box scaled so its longer side is
    /// [`STREAM_IMAGE_MAX_SIDE`] (320 × 160 → 480 × 240).
    pub px_w: u32,
    pub px_h: u32,
    /// `MDL1` lists, one per frame; the first is the poster state (the static poster's own list).
    pub frames: Vec<Vec<u8>>,
    /// Display time of each frame in ms; they add up to exactly `cart.posterLoop` seconds.
    pub durations_ms: Vec<u32>,
}

/// Ticks between two motion-poster frames at `rate`: whole ticks, `max(1, round(rate / 15))`
/// (12 → 1, 24 → 2, 30 → 2, 60 → 4).
pub fn motion_interval(rate: u32) -> u32 {
    ((rate + MOTION_FPS / 2) / MOTION_FPS).max(1)
}

/// Bakes the per-frame lists of the motion poster of `source` (CANVAS-LIMITS G-11, L§8.5):
/// the poster state, then `cart.posterLoop` seconds of the looped synthetic input, one frame
/// every [`motion_interval`] ticks. `view` runs on **every** tick (only the sampled lists are
/// kept), so the VM's flicker limiter sees logic time exactly as in live play. Every kept list
/// passed the text gate (`E-SAF-003`). `Ok(None)` when the cart has no `posterLoop` (or 0).
/// `user` is the menu thumbnail's look, as in [`bake`].
pub fn bake_motion_lists(source: &str, host: HostId, user: Option<&VmEnv>) -> Result<Option<MotionLists>, BakeError> {
    let caps = host.profile().caps;
    let (mut vm, cart) = poster_state(source, host, user)?;
    if cart.poster_loop == 0 {
        return Ok(None);
    }
    let rate = vm.env().rate.round() as u32;
    assert!(rate > 0, "bake_motion_lists: rate {} of a {} cart", vm.env().rate, host.id());
    let interval = motion_interval(rate);
    let count = cart.poster_loop * rate / interval;
    let (box_w, box_h) = (vm.env().box_w, vm.env().box_h);
    let k = f64::from(STREAM_IMAGE_MAX_SIDE) / box_w.max(box_h);
    let (px_w, px_h) = (((box_w * k).round() as u32).max(1), ((box_h * k).round() as u32).max(1));

    let mut frames = Vec::with_capacity(count as usize);
    let mut input = SyntheticInput::new(&vm, caps);
    for tick in 0..=(count - 1) * interval {
        if tick > 0 {
            // Ticks 1, 2, … of the loop are ticks 1..=90 of the L§8.5 script, over and over.
            input.tick(&mut vm, (tick - 1) % PREVIEW_TICKS + 1)?;
        }
        let mdl = vm.render_view(0).map_err(BakeError::Trap)?.mdl;
        if tick % interval == 0 {
            if let Some(why) = text_gate(mdl) {
                return Err(BakeError::Gate { code: Code::ESaf003, why });
            }
            frames.push(mdl.to_vec());
        }
    }
    // Each frame lasts `interval / rate` s; rounding the running end time (not each frame) keeps
    // the loop exactly `posterLoop` seconds long.
    let end_ms = |i: u32| (u64::from(i) * u64::from(interval) * 1000 + u64::from(rate) / 2) / u64::from(rate);
    let durations_ms = (0..count).map(|i| (end_ms(i + 1) - end_ms(i)) as u32).collect();
    Ok(Some(MotionLists { px_w, px_h, frames, durations_ms }))
}

/// A live host keeps going after a fuel trap (the handler's state rolled
/// back); the bake does the same so the poster is what a player would see.
fn run(vm: &mut Vm, ev: VmEvent) -> Result<(), BakeError> {
    match vm.step(ev) {
        Ok(_) | Err(VmTrap::OutOfFuel) => Ok(()),
        Err(trap) => Err(BakeError::Trap(trap)),
    }
}

/// L§8.5 synthetic input: tick 10 pad 0 down + touch down at the centre,
/// tick 20 release, ticks 40–60 drag from the centre 80 units right.
/// Touches go through [`TouchRouter`] with no pad layout so the pad 0 press
/// is the only pad event, whatever pad lies under the centre. Every press and
/// touch is released by tick 60, so the script can run again from tick 1 with
/// nothing held (the motion poster's loop, CANVAS-LIMITS G-11).
struct SyntheticInput {
    router: TouchRouter,
    centre: (f64, f64),
    pads: bool,
    touch: bool,
}

impl SyntheticInput {
    fn new(vm: &Vm, caps: CapSet) -> Self {
        Self {
            router: TouchRouter::new(PadLayout::None),
            centre: (vm.env().box_w / 2.0, vm.env().box_h / 2.0),
            pads: caps.contains(Cap::Pads) && vm.env().pad_layout != PadLayout::None,
            touch: caps.contains(Cap::Touch),
        }
    }

    /// Tick `t` (1..=90) of the script: its events, then the tick.
    fn tick(&mut self, vm: &mut Vm, t: u32) -> Result<(), BakeError> {
        let (cx, cy) = self.centre;
        let mut events = Vec::new();
        if self.touch {
            match t {
                10 | 40 => {
                    self.router.pointer_down(0, cx, cy);
                }
                20 => self.router.pointer_up(0, cx, cy),
                41..=59 => self.router.pointer_move(0, cx + 80.0 * f64::from(t - 40) / 20.0, cy),
                60 => self.router.pointer_up(0, cx + 80.0, cy),
                _ => {}
            }
        }
        if self.pads && t == 10 {
            events.push(VmEvent::Press { pad: 0, touch_id: 0, x: cx, y: cy });
        }
        events.extend(self.router.drain_frame());
        if self.pads && t == 20 {
            events.push(VmEvent::Release { pad: 0, touch_id: 0, x: cx, y: cy });
        }
        events.push(VmEvent::Tick);
        for ev in events {
            run(vm, ev)?;
        }
        Ok(())
    }
}

/// `E-SAF-003`: every `TEXT` / `TEXT_BOX` string of `mdl`, in reading order
/// (top to bottom, left to right within a row), joined with spaces and run
/// through the literal gate (`E-SAF-001` skeleton; 7+ digits in a row hit).
/// Positions are the ops' own coordinates.
pub fn text_gate(mdl: &[u8]) -> Option<&'static str> {
    let (_, ops) = OpIter::new_checked(mdl, usize::MAX, u16::MAX)
        .unwrap_or_else(|e| panic!("VM produced an invalid MDL1 list: {e:?}"));
    let mut texts: Vec<(f32, f32, std::borrow::Cow<'_, str>)> = Vec::new();
    for op in ops {
        match op.opcode {
            OP_TEXT => {
                let p = op.payload;
                let f = |i: usize| f32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
                let len = usize::from(u16::from_le_bytes([p[18], p[19]]));
                let text = std::str::from_utf8(&p[20..20 + len]).expect("validated UTF-8");
                texts.push((f(4), f(0), text.into()));
            }
            // CANVAS-LIMITS G-2: a glyph row reads as the text its code points spell.
            OP_GLYPH_RUN => {
                let p = op.payload;
                let n = usize::from(u16::from_le_bytes([p[16], p[17]]));
                let at = |i: usize| f32::from_le_bytes([p[i], p[i + 1], p[i + 2], p[i + 3]]);
                let mut glyphs: Vec<(f32, char)> = (0..n)
                    .filter_map(|i| {
                        let g = 24 + 12 * i;
                        char::from_u32(u32::from_le_bytes([p[g], p[g + 1], p[g + 2], p[g + 3]])).map(|c| (at(g + 4), c))
                    })
                    .collect();
                glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
                if n > 0 {
                    texts.push((at(24 + 8), at(24 + 4), glyphs.into_iter().map(|g| g.1).collect::<String>().into()));
                }
            }
            OP_TEXT_BOX => {
                let tb = decode_text_box(op.payload).expect("validated TEXT_BOX");
                texts.push((tb.y, tb.x, tb.text.into()));
            }
            _ => {}
        }
    }
    texts.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let joined = texts.iter().map(|t| t.2.as_ref()).collect::<Vec<_>>().join(" ");
    blocked_literal(&joined, Gate::EMPTY)
}

pub use meowpuut_script::qr::qr_scan;

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    const TICKING: &str = "@meow 8.0 for keyboard.canvas\ncart { poster: 30 }\nstate {\n  n: num = 0\n  r: num = 0\n}\n\
        on tick {\n  state.n = state.n + 1\n  state.r = rand.next()\n}\n\
        view {\n  draw.clear(kit.deck)\n  draw.number(state.n, 10, 10)\n  draw.number(state.r * 100, 10, 40)\n}\n";

    #[test]
    fn canonical_poster_is_byte_identical_and_ignores_the_user_kit() {
        let a = bake(TICKING, HostId::KeyboardCanvas, Which::Poster, None).unwrap();
        let b = bake(TICKING, HostId::KeyboardCanvas, Which::Poster, None).unwrap();
        assert_eq!(a, b);
        let mut dark = VmEnv::default();
        dark.scheme = 1;
        dark.kit_colors[0] = [0.1, 0.1, 0.12, 1.0];
        let user = bake(TICKING, HostId::KeyboardCanvas, Which::Poster, Some(&dark)).unwrap();
        assert_ne!(a, user, "the user's kit reaches only the thumbnail");
        let preview = bake(TICKING, HostId::KeyboardCanvas, Which::Preview, None).unwrap();
        assert_ne!(a, preview, "the preview runs 90 more ticks");
    }

    #[test]
    fn text_gate_hits_digits_concatenated_at_run_time() {
        let src = "@meow 8.0 for keyboard.canvas\nview {\n  draw.text(fmt(\"{}{}\", 1234, 5678), 10, 10)\n}\n";
        match bake(src, HostId::KeyboardCanvas, Which::Poster, None) {
            Err(BakeError::Gate { code: Code::ESaf003, .. }) => {}
            other => panic!("expected E-SAF-003, got {other:?}"),
        }
    }

    /// A ball that drifts each tick and jumps toward the touch: the motion poster fixture.
    const MOVING: &str = "@meow 8.0 for keyboard.canvas\ncart { poster: 10\n  posterLoop: 1 }\nstate {\n  x: num = 40\n  y: num = 80\n  n: num = 0\n}\n\
        on touch(t) {\n  state.y = t.y - 30\n}\n\
        on tick {\n  state.n = state.n + 1\n  state.x = 40 + (state.n * 3) % 240\n}\n\
        view {\n  draw.clear(kit.deck)\n  draw.circle(state.x, state.y, 14, kit.accent)\n  draw.rect(10, 140, state.n % 100, 8, kit.ink)\n}\n";

    #[test]
    fn motion_lists_are_deterministic_start_at_the_poster_and_last_exactly_the_loop() {
        let lists = bake_motion_lists(MOVING, HostId::KeyboardCanvas, None).unwrap().expect("posterLoop 1");
        assert_eq!(Some(&lists), bake_motion_lists(MOVING, HostId::KeyboardCanvas, None).unwrap().as_ref());
        assert_eq!((lists.px_w, lists.px_h), (480, 240));
        // 30 Hz: a frame every 2 ticks, 15 frames, 1000 ms in all.
        assert_eq!(lists.frames.len(), 15);
        assert_eq!(lists.durations_ms.iter().sum::<u32>(), 1000);
        assert!(lists.durations_ms.iter().all(|&d| d == 66 || d == 67));
        assert_eq!(lists.frames[0], bake(MOVING, HostId::KeyboardCanvas, Which::Poster, None).unwrap());
        assert_ne!(lists.frames[0], lists.frames[14]);
        // Byte lock of the lists (never of pixels): a change here changes every shipped motion poster.
        let digest: [u8; 32] = sha2::Sha256::digest(lists.frames.concat()).into();
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "8f6dac3cf6505797576f10284ec4917b678334f20125d5867ef8a51513a787ee");
        assert_eq!(bake_motion_lists(TICKING, HostId::KeyboardCanvas, None).unwrap(), None, "no posterLoop, no motion");
    }

    #[test]
    fn motion_interval_is_whole_ticks() {
        assert_eq!([12, 24, 30, 60].map(motion_interval), [1, 2, 2, 4]);
    }

    #[test]
    fn motion_lists_go_through_the_text_gate() {
        let src = "@meow 8.0 for keyboard.canvas\ncart { posterLoop: 1 }\nstate {\n  n: num = 0\n}\non tick {\n  state.n = state.n + 1\n}\n\
            view {\n  if state.n > 20 {\n    draw.text(fmt(\"{}{}\", 1234, 5678), 10, 10)\n  }\n}\n";
        assert!(bake(src, HostId::KeyboardCanvas, Which::Poster, None).is_ok(), "the static poster is clean");
        match bake_motion_lists(src, HostId::KeyboardCanvas, None) {
            Err(BakeError::Gate { code: Code::ESaf003, .. }) => {}
            other => panic!("expected E-SAF-003, got {other:?}"),
        }
    }

    /// The reference raster stands in for the host's GPU replayer (tests and tools only, L§7 step 13).
    #[test]
    fn motion_poster_round_trips_through_the_reference_raster() {
        use crate::raster::Rasterizer;
        use meowpuut_script::drawlist::FrameState;
        let lists = bake_motion_lists(MOVING, HostId::KeyboardCanvas, None).unwrap().unwrap();
        let frames: Vec<Vec<u8>> = lists
            .frames
            .iter()
            .map(|mdl| {
                let mut r = Rasterizer::new(320.0, 160.0, 1.5, None);
                r.replay(mdl, &FrameState::default()).unwrap();
                assert_eq!((r.width_px, r.height_px), (lists.px_w, lists.px_h));
                r.into_rgba8()
            })
            .collect();
        let refs: Vec<&[u8]> = frames.iter().map(Vec::as_slice).collect();
        let packed = pack_motion(&refs, lists.px_w, lists.px_h, &lists.durations_ms).unwrap();
        assert_eq!(packed, pack_motion(&refs, lists.px_w, lists.px_h, &lists.durations_ms).unwrap());
        let Packed::Animated { webp, frames: n } = packed else { panic!("expected an animation, got {packed:?}") };
        eprintln!("motion poster fixture: {} frames, {} bytes", n, webp.len());
        let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(&webp)).unwrap();
        assert_eq!(d.num_frames(), n);
        let rgb = |f: &[u8]| -> Vec<u8> { f.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect() };
        let mut buf = vec![0; d.output_buffer_size().unwrap()];
        d.read_frame(&mut buf).unwrap();
        assert_eq!(buf, rgb(&frames[0]), "first frame");
        for _ in 1..n {
            d.read_frame(&mut buf).unwrap();
        }
        assert_eq!(buf, rgb(&frames[frames.len() - 1]), "last frame");
    }

    fn fixture_rgba() -> (Vec<u8>, usize, usize) {
        let png = std::io::Cursor::new(&include_bytes!("../fixtures/poster_qr.png")[..]);
        let mut reader = png::Decoder::new(png).read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        (rgba, info.width as usize, info.height as usize)
    }

    #[test]
    fn qr_scan_finds_a_qr_code_and_not_the_same_modules_without_finders() {
        let (mut rgba, w, h) = fixture_rgba();
        assert!(qr_scan(&rgba, w, h));
        // 4 px modules, 4-module quiet zone, 29 modules: blank the three 8x8 finder corners.
        let px = |m: usize| (4 + m) * 4;
        for (r0, c0) in [(0, 0), (0, 21), (21, 0)] {
            for y in px(r0)..px(r0 + 8) {
                for x in px(c0)..px(c0 + 8) {
                    rgba[(y * w + x) * 4..][..3].fill(255);
                }
            }
        }
        assert!(!qr_scan(&rgba, w, h));
    }
}
