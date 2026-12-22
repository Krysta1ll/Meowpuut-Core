//! VM vectors (`Tests/mdl1-v2/vectors/*.json`): call scripts a host replays once through its
//! binding (C on iOS, JNI on Android) with the results Core produced. Every op names its C and
//! JNI call (`calls`); `expect` is what that call must return.
//!
//! Produced through the `meowpuut-script` entry points the FFI wraps one to one
//! (`crates/meowpuut-ffi/src/vm.rs`): [`canvas_vm`] is `create_vm_inner` for source input and
//! [`Trace::set_env`] is `mpl_vm_set_env`'s field copy. The fx, router and motion calls are the
//! `mew-mobile-core-abi` (P1) wrappers of the same Rust functions used here.

use std::collections::BTreeMap;

use meowpuut_script::check::CartValues;
use meowpuut_script::host::{Cap, HostId};
use meowpuut_script::mbc::flicker::pack_rgba;
use meowpuut_script::mbc::gestures::TouchRouter;
use meowpuut_script::mbc::{
    pcm_hash_fnv1a64, synthesize_pcm, FxEntry, FxMixer, PadLayout, Policy, SynthPatch, SynthWave, Vm, VmEnv, VmEvent, VmTrap,
};
use meowpuut_script::{compile_mbc_cart, ParamOverrides};
use serde_json::{json, Map, Value};

use crate::corpus::{fnv, hex, Files};

const HOST: HostId = HostId::KeyboardCanvas;

fn policy() -> Policy {
    Policy { host: HOST, granted: HOST.profile().caps }
}

/// The `keyboard.canvas` profile as an `MPLVmCreate` caps mask (bit i = `Cap::ALL[i]`).
fn caps_mask() -> u32 {
    Cap::ALL.iter().enumerate().filter(|(_, c)| HOST.profile().caps.contains(**c)).fold(0, |m, (i, _)| m | 1 << i)
}

fn host_index() -> usize {
    HostId::ALL.iter().position(|h| *h == HOST).expect("keyboard.canvas is a host")
}

fn pad_layout(cart: &CartValues) -> PadLayout {
    match (cart.pad_count, cart.pad_rows) {
        (0, _) => PadLayout::None,
        (1, _) => PadLayout::One,
        (2, _) => PadLayout::Two,
        (26, 3) => PadLayout::Keys,
        (count, rows) => unreachable!("checker folded an unknown pad layout ({count} pads, {rows} rows)"),
    }
}

/// `mpl_vm_create(source, …)`: compile under the full profile, verify, then the cart's pads and rate.
pub fn canvas_vm(src: &str, seed: u64) -> Vm {
    let out = compile_mbc_cart(src, &policy(), &ParamOverrides::default()).unwrap_or_else(|r| panic!("{}", r.render(src)));
    let (module, cart, _) = out.value;
    let mut vm = Vm::new(&module, &policy(), seed).expect("verified module");
    let mut env = vm.env().clone();
    env.pad_layout = pad_layout(&cart);
    env.rate = f64::from(cart.rate.or(HOST.profile().budgets.rate_default).unwrap_or(30));
    vm.set_env(env).expect("cart env");
    vm
}

/// `MPLVmEvent` (kind 0 start, 1 tick, 2 pause, 3 resume, 4 press, 5 release, 6 touch).
fn event_json(ev: VmEvent) -> Value {
    let (kind, phase, touch_id, pad_index, x, y) = match ev {
        VmEvent::Start => (0, 0, 0, 0, 0.0, 0.0),
        VmEvent::Tick => (1, 0, 0, 0, 0.0, 0.0),
        VmEvent::Pause => (2, 0, 0, 0, 0.0, 0.0),
        VmEvent::Resume => (3, 0, 0, 0, 0.0, 0.0),
        VmEvent::Press { pad, touch_id, x, y } => (4, 0, touch_id, pad, x, y),
        VmEvent::Release { pad, touch_id, x, y } => (5, 0, touch_id, pad, x, y),
        VmEvent::Touch { id, phase, x, y } => (6, phase, id, 0, x, y),
    };
    json!({ "kind": kind, "phase": phase, "touch_id": touch_id, "pad_index": pad_index, "x": x, "y": y })
}

/// The `MPLVmEnv` fields a C host sets (`sync_pads = sync_touches = sync_gestures = 0`).
fn env_json(e: &VmEnv) -> Value {
    let kit: Vec<u32> = e.kit_colors.iter().map(|c| pack_rgba(c[0], c[1], c[2], c[3])).collect();
    json!({
        "scheme": e.scheme, "reduce_motion": u8::from(e.reduce_motion), "low_power": u8::from(e.low_power),
        "locale": e.locale, "box_w": e.box_w, "box_h": e.box_h, "rate": e.rate,
        "clock_hour": e.clock_hour, "clock_minute": e.clock_minute, "date_year": e.date_year,
        "date_month": e.date_month, "date_day": e.date_day, "date_weekday": e.date_weekday,
        "date_day_of_year": e.date_day_of_year, "battery_level": e.battery_level,
        "battery_charging": u8::from(e.battery_charging), "session_state": e.session_state,
        "session_kind": e.session_kind, "session_step": e.session_step, "session_steps": e.session_steps,
        "session_minutes": e.session_minutes, "session_started_at": e.session_started_at,
        "session_ends_at": e.session_ends_at, "kit_rgba": kit, "kit_radius": e.kit_radius,
        "kit_stroke": e.kit_stroke, "kit_font": e.kit_font, "pad_layout": e.pad_layout as u8,
        "gravity_q": e.gravity_q, "motion_on": u8::from(e.motion_on),
    })
}

fn call(op: &str) -> Value {
    let (c, jni) = match op {
        "create" => ("mpl_vm_create(source, len, host, caps_mask, seed, NULL, &err) -> rc in err (Core clamps caps_mask to the host profile; UINT32_MAX is equivalent)", "NativeEngine.mplVmCreate(source, host, capsMask, seed, errOut)"),
        "destroy" => ("mpl_vm_destroy(vm)", "NativeEngine.mplVmDestroy(handle)"),
        "step" => ("mpl_vm_step(vm, &event, 1, &out) (one event per call)", "NativeEngine.mplVmStep(handle, kind, padIndex, touchId, phase, x, y, outEvents) -> outEvents = [status, save_dirty, fuel_used, sfx_count, haptic_count, sfx0..7, hap0..7, wake_lo, wake_hi]"),
        "render_view" => ("mpl_vm_render_view(vm, view, buf, cap, &len)", "NativeEngine.mplVmRenderView(handle, viewId, mdlOut, lenOut) -> rc, lenOut[0] = len"),
        "skip_ticks" => ("mpl_vm_skip_ticks(vm, n)", "NativeEngine.mplVmSkipTicks(handle, n)"),
        "set_env" => ("mpl_vm_set_env(vm, &env) with env = env_base overlaid with patch", "NativeEngine.mplVmSetEnv(handle, boxW, boxH, rate, packedFlags, clockHm, dateYmd, kitRgba, kitRadius, kitStroke, padsMask, touchesXY) for low_power/reduce_motion; NativeEngine.mplVmSetMotion(handle, gx, gy, gz, on) for gravity_q/motion_on"),
        "save" => ("mpl_vm_save(vm, key, out, cap, &len)", "NativeEngine.mplVmSave(handle, key) -> ByteArray?"),
        "load" => ("mpl_vm_load(vm, key, blob, len)", "NativeEngine.mplVmLoad(handle, key, blob)"),
        "fx_haptic" => ("mpl_vm_fx_haptic(vm, fx_index, segs, MPL_VM_HAPTIC_MAX_SEGS, &n)", "NativeEngine.mplVmFxHaptic(handle, fxIndex) -> FloatArray, 5 per segment [at, dur, strength, sharp, kind]"),
        "fx_synth" => ("mpl_vm_fx_synth(vm, fx_index, &patch)", "NativeEngine.mplVmFxSynth(handle, fxIndex) -> DoubleArray(12) [wave, freq, to, attack, decay, sustain, hold, release, gain, cutoff, vibratoDepth, vibratoRate]"),
        "synth_pcm" => ("mpl_vm_synth_pcm(&patch, semitone, out, cap, &n)", "NativeEngine.mplVmSynthPcm(patch: DoubleArray(12), semitone) -> ShortArray"),
        "router_create" => ("mpl_vm_router_create(pad_layout)", "NativeEngine.mplVmRouterCreate(padLayout) -> router"),
        "router_down" => ("mpl_vm_router_down(r, id, x, y) -> slot or -1", "NativeEngine.mplVmRouterDown(router, id, x, y) -> slot or -1"),
        "router_move" => ("mpl_vm_router_move(r, id, x, y)", "NativeEngine.mplVmRouterMove(router, id, x, y)"),
        "router_up" => ("mpl_vm_router_up(r, id, x, y)", "NativeEngine.mplVmRouterUp(router, id, x, y)"),
        "router_cancel" => ("mpl_vm_router_cancel(r, id)", "NativeEngine.mplVmRouterCancel(router, id)"),
        "router_cancel_all" => ("mpl_vm_router_cancel_all(r)", "NativeEngine.mplVmRouterCancelAll(router)"),
        "router_drain" => ("mpl_vm_router_drain(r, out, MPL_VM_ROUTER_MAX_EVENTS) -> MPLVmEvent[n]", "NativeEngine.mplVmRouterDrain(router, out: IntArray(48)) -> n, 6 ints per event [kind, padIndex, touchId, phase, x, y]"),
        "sprite" => ("mpl_vm_sprite(vm, idx, rgba, MPL_VM_SPRITE_MAX_BYTES, &w, &h) -> straight-alpha RGBA8[w * h * 4]", "NativeEngine.mplVmSprite(handle, idx, whOut: IntArray(2)) -> ByteArray? (RGBA8; null past the table), whOut = [w, h]"),
        "mixer_create" => ("mpl_vm_mixer_create() (a later mixer_create first destroys the previous mixer with mpl_vm_mixer_destroy)", "NativeEngine.mplVmMixerCreate() -> mixer (mplVmMixerDestroy(mixer) before the next)"),
        "mixer_render" => ("mpl_vm_mixer_render(m, starts, n_starts, volume, out, frames, ended_ids, n_starts + MPL_VM_MIXER_VOICES, &n_ended); starts[i] = {id, pcm table entry (null: pcm NULL, len 0), gain}", "NativeEngine.mplVmMixerRender(mixer, ids, pcm: Array<ByteBuffer> (direct, native order, the pcm table entry; null entry: allocateDirect(0)), gains, nStarts, volume, out: ByteBuffer (direct, frames * 2 bytes), frames, ended: LongArray(nStarts + 8)) -> nEnded"),
        other => unreachable!("no call for op {other}"),
    };
    json!({ "c": c, "jni": jni })
}

fn patch_json(p: &SynthPatch) -> Value {
    json!({
        "wave": p.wave as u8, "freq": p.freq, "to": p.to, "attack": p.attack, "decay": p.decay,
        "sustain": p.sustain, "hold": p.hold, "release": p.release, "gain": p.gain, "cutoff": p.cutoff,
        "vibrato_depth": p.vibrato_depth, "vibrato_rate": p.vibrato_rate,
    })
}

/// Records one vector: each method runs the call on the Rust side and appends the op with its result.
struct Trace {
    row: &'static str,
    name: &'static str,
    note: &'static str,
    source: Option<&'static str>,
    vm: Option<Vm>,
    env_base: Option<VmEnv>,
    uses_env: bool,
    router: Option<TouchRouter>,
    mixer: Option<FxMixer>,
    ops: Vec<Value>,
    extra: Map<String, Value>,
}

impl Trace {
    fn new(row: &'static str, name: &'static str, source: Option<&'static str>, note: &'static str) -> Self {
        Self { row, name, note, source, vm: None, env_base: None, uses_env: false, router: None, mixer: None, ops: Vec::new(), extra: Map::new() }
    }

    fn vm(&mut self) -> &mut Vm {
        self.vm.as_mut().expect("create before VM calls")
    }

    /// Creates the program's VM, replacing (destroying) the previous one.
    fn create(&mut self, seed: u64) {
        let vm = canvas_vm(self.source.expect("a VM vector has a program"), seed);
        self.env_base.get_or_insert_with(|| vm.env().clone());
        self.vm = Some(vm);
        self.ops.push(json!({ "op": "create", "seed": seed, "expect": { "rc": 0 } }));
    }

    /// `mpl_vm_step` with one event: what `MPLVmStepOut` holds afterwards.
    fn step_out(&mut self, ev: VmEvent) -> Value {
        let name = self.name;
        let vm = self.vm();
        let (rc, fuel, sfx, haptic) = match vm.step(ev) {
            // A rolled-back `on timer` run reports OUT_OF_FUEL while the frame went on.
            Ok(r) => (i32::from(r.timer_traps > 0), r.fuel_used, r.sfx[..usize::from(r.sfx_len)].to_vec(), r.haptic[..usize::from(r.haptic_len)].to_vec()),
            Err(VmTrap::OutOfFuel) => (1, 0, Vec::new(), Vec::new()),
            Err(trap) => panic!("{name}: step trapped {trap:?}"),
        };
        json!({
            "rc": rc, "status": rc, "save_dirty": u8::from(vm.is_save_dirty()), "fuel_used": fuel,
            "sfx": sfx, "haptic": haptic, "wake_at_tick": vm.wake_at_tick(),
        })
    }

    fn step(&mut self, ev: VmEvent) {
        let expect = self.step_out(ev);
        self.ops.push(json!({ "op": "step", "event": event_json(ev), "expect": expect }));
    }

    /// `n` identical steps; `expect` is the last call's result, every call returns the same `rc`.
    fn steps(&mut self, ev: VmEvent, n: u32) {
        let outs: Vec<Value> = (0..n).map(|_| self.step_out(ev)).collect();
        let last = outs.last().expect("n > 0").clone();
        assert!(outs.iter().all(|o| o["rc"] == last["rc"]), "{}: rc changed inside a repeat", self.name);
        self.ops.push(json!({ "op": "step", "event": event_json(ev), "repeat": n, "expect": last }));
    }

    /// `mpl_vm_render_view(vm, 0, …)`: `rc`, the list length and its FNV-1a 64.
    fn render(&mut self) -> Value {
        let name = self.name;
        let expect = match self.vm().render_view(0) {
            Ok(out) => json!({ "rc": 0, "len": out.mdl.len(), "fnv1a64": fnv(out.mdl.iter().copied()) }),
            // `*out_len = 0` and the caller's buffer (the last frame) stays untouched.
            Err(VmTrap::OutOfFuel) => json!({ "rc": 1, "len": 0 }),
            Err(trap) => panic!("{name}: view trapped {trap:?}"),
        };
        self.ops.push(json!({ "op": "render_view", "view": 0, "expect": expect.clone() }));
        expect
    }

    fn skip(&mut self, n: u64) {
        let skipped = self.vm().skip_idle_ticks(n);
        self.ops.push(json!({ "op": "skip_ticks", "n": n, "expect": skipped }));
    }

    /// `mpl_vm_set_env` with `env_base` overlaid by `patch` (keys of `env_json`).
    fn set_env(&mut self, patch: Value) -> i32 {
        self.uses_env = true;
        let mut env = self.env_base.clone().expect("create before set_env");
        for (key, v) in patch.as_object().expect("patch object") {
            match key.as_str() {
                "low_power" => env.low_power = v == 1,
                "reduce_motion" => env.reduce_motion = v == 1,
                "motion_on" => env.motion_on = v == 1,
                "gravity_q" => env.gravity_q = serde_json::from_value(v.clone()).expect("[i8; 3]"),
                "kit_rgba" => env.kit_colors = kit_colors(&serde_json::from_value(v.clone()).expect("[u32; 14]")),
                other => unreachable!("set_env patch key {other}"),
            }
        }
        // The C path carries kit colours as packed RGBA8.
        for c in &mut env.kit_colors {
            let p = pack_rgba(c[0], c[1], c[2], c[3]);
            *c = [24, 16, 8, 0].map(|s| f64::from((p >> s) & 0xFF) / 255.0);
        }
        let rc = if self.vm().set_env(env).is_ok() { 0 } else { -2 };
        self.ops.push(json!({ "op": "set_env", "patch": patch, "expect": { "rc": rc } }));
        rc
    }

    fn save(&mut self, key: [u8; 32]) -> Vec<u8> {
        let blob = self.vm().save_msb1(&key).expect("the module has a save block");
        self.ops.push(json!({ "op": "save", "key_hex": hex(&key), "expect": { "rc": 0, "len": blob.len(), "blob_hex": hex(&blob) } }));
        blob
    }

    fn load(&mut self, key: [u8; 32], blob: &[u8]) -> i32 {
        let rc = if self.vm().load_msb1(&key, blob).is_ok() { 0 } else { -5 };
        self.ops.push(json!({ "op": "load", "key_hex": hex(&key), "blob_hex": hex(blob), "expect": { "rc": rc } }));
        rc
    }

    fn fx_haptic(&mut self, fx_index: u8) {
        let pattern = self.vm().haptic_pattern(fx_index).expect("a haptic record").clone();
        let segs: Vec<Value> = pattern
            .segs
            .iter()
            .map(|s| json!({ "at_s": s.at, "dur_s": s.dur, "strength": s.strength, "sharp": s.sharp, "kind": s.kind as u8 }))
            .collect();
        self.ops.push(json!({ "op": "fx_haptic", "fx_index": fx_index, "expect": { "rc": 0, "segs": segs } }));
    }

    fn fx_synth(&mut self, fx_index: usize) -> SynthPatch {
        let FxEntry::Synth(patch) = self.vm().module().ext.fx_table[fx_index].clone() else {
            panic!("fx {fx_index} is not a synth record");
        };
        self.ops.push(json!({ "op": "fx_synth", "fx_index": fx_index, "expect": { "rc": 0, "patch": patch_json(&patch) } }));
        patch
    }

    fn synth_pcm(&mut self, patch: &SynthPatch, semitone: i32) -> u64 {
        let pcm = synthesize_pcm(patch, semitone);
        let hash = pcm_hash_fnv1a64(&pcm);
        self.ops.push(json!({
            "op": "synth_pcm", "patch": patch_json(patch), "semitone": semitone,
            "expect": { "rc": 0, "samples": pcm.len(), "fnv1a64": format!("0x{hash:016x}") },
        }));
        hash
    }

    /// `mpl_vm_sprite(vm, idx, …)`: size and the kit-resolved `RGBA8` (`MPL_VM_E_ARG`, 0 x 0 past the table).
    fn sprite(&mut self, idx: u32) {
        let vm = self.vm();
        let expect = match vm.module().ext.sprites.get(idx as usize) {
            Some(s) => {
                let mut rgba = vec![0; s.rgba_len()];
                s.write_rgba(&vm.env().kit_colors, &mut rgba);
                json!({ "rc": 0, "w": s.w, "h": s.h, "fnv1a64": fnv(rgba.iter().copied()), "rgba_hex": hex(&rgba) })
            }
            None => json!({ "rc": -2, "w": 0, "h": 0 }),
        };
        self.ops.push(json!({ "op": "sprite", "idx": idx, "expect": expect }));
    }

    fn router(&mut self) -> &mut TouchRouter {
        self.router.as_mut().expect("router_create first")
    }

    fn router_create(&mut self, layout: PadLayout) {
        self.router = Some(TouchRouter::new(layout));
        self.ops.push(json!({ "op": "router_create", "pad_layout": layout as u8 }));
    }

    fn down(&mut self, id: u64, x: f64, y: f64) {
        let slot = self.router().pointer_down(id, x, y).map_or(-1, i32::from);
        self.ops.push(json!({ "op": "router_down", "id": id, "x": x, "y": y, "expect": slot }));
    }

    fn moved(&mut self, id: u64, x: f64, y: f64) {
        self.router().pointer_move(id, x, y);
        self.ops.push(json!({ "op": "router_move", "id": id, "x": x, "y": y }));
    }

    fn up(&mut self, id: u64, x: f64, y: f64) {
        self.router().pointer_up(id, x, y);
        self.ops.push(json!({ "op": "router_up", "id": id, "x": x, "y": y }));
    }

    fn cancel(&mut self, id: u64) {
        self.router().pointer_cancel(id);
        self.ops.push(json!({ "op": "router_cancel", "id": id }));
    }

    fn cancel_all(&mut self) {
        self.router().cancel_all();
        self.ops.push(json!({ "op": "router_cancel_all" }));
    }

    fn drain(&mut self) -> usize {
        let events: Vec<Value> = self.router().drain_frame().into_iter().map(event_json).collect();
        let n = events.len();
        self.ops.push(json!({ "op": "router_drain", "cap": 8, "expect": events }));
        n
    }

    fn mixer_create(&mut self) {
        self.mixer = Some(FxMixer::new());
        self.ops.push(json!({ "op": "mixer_create" }));
    }

    /// `mpl_vm_mixer_render` with `starts` = `(id, pcm table index or None for an empty voice, gain)`;
    /// returns the ended ids. Gains and volume are exact in `f32`, as the C call carries them.
    fn mixer_render(&mut self, pcm: &[Vec<i16>], starts: &[(u64, Option<usize>, f64)], volume: f64, frames: usize) -> Vec<u64> {
        let mixer = self.mixer.as_mut().expect("mixer_create first");
        let mut ended = Vec::new();
        for &(id, idx, gain) in starts {
            assert_eq!(f64::from(gain as f32), gain, "gain {gain} is exact in f32");
            mixer.start(id, idx.map_or_else(Vec::new, |i| pcm[i].clone()), gain, |e| ended.push(e));
        }
        assert_eq!(f64::from(volume as f32), volume, "volume {volume} is exact in f32");
        let mut out = vec![0i16; frames];
        mixer.mix(&mut out, volume, |e| ended.push(e));
        let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        let starts: Vec<Value> = starts.iter().map(|&(id, idx, gain)| json!({ "id": id, "pcm": idx, "gain": gain })).collect();
        self.ops.push(json!({
            "op": "mixer_render", "starts": starts, "volume": volume, "frames": frames,
            "expect": { "rc": 0, "ended": ended, "peak": peak, "fnv1a64": format!("0x{:016x}", pcm_hash_fnv1a64(&out)) },
        }));
        ended
    }

    fn finish(self, files: &mut Files) -> Value {
        let path = format!("vectors/{}.json", self.name);
        let calls: BTreeMap<String, Value> = self
            .ops
            .iter()
            .map(|op| op["op"].as_str().expect("op name").to_string())
            .map(|op| (op.clone(), call(&op)))
            .collect();
        let mut doc = json!({
            "format": "mew-vm-vector/1", "row": self.row, "name": self.name, "note": self.note,
            "calls": calls, "ops": self.ops,
        });
        if let Some(source) = self.source {
            doc["program"] = json!({ "source": source, "host": host_index(), "host_id": HOST.id(), "caps_mask": caps_mask() });
        }
        if self.uses_env {
            doc["env_base"] = env_json(self.env_base.as_ref().expect("created"));
        }
        for (k, v) in self.extra {
            doc[k] = v;
        }
        let mut text = serde_json::to_string_pretty(&doc).expect("vector json");
        text.push('\n');
        files.push((path.clone(), text.into_bytes()));
        json!({ "name": self.name, "row": self.row, "path": path, "note": self.note })
    }
}

/// Writes `vectors/*.json` and returns their index entries.
pub fn generate(files: &mut Files) -> Vec<Value> {
    [g12(), g13(), g14(), g15(), g16(), g16_mixer(), g17(), g18(), sprite_table()].into_iter().map(|t| t.finish(files)).collect()
}

const PRESS: VmEvent = VmEvent::Press { pad: 0, touch_id: 0, x: 160.0, y: 80.0 };

/// G-12 (`CANVAS.md` §6.7): sleep until `wake_at_tick`, catch up with `skip_ticks`; FFI `vm.rs`
/// `c_abi_wake_at_tick_skip_ticks_and_view_oof_preserves_mdl_out`.
fn g12() -> Trace {
    let mut t = Trace::new("G-12", "g12_wake_skip", Some(G12_SRC), "a 0.5 s timer: start reports wake_at_tick 15 (30 Hz); skip_ticks(100) stops at 14 (never onto the wake tick); stepping tick 15 fires the timer (wake 0 = input only); the next view runs out of fuel (rc 1, len 0) and the host keeps showing its last frame");
    t.create(1);
    t.step(VmEvent::Start);
    t.render();
    t.skip(100);
    t.step(VmEvent::Tick);
    t.render();
    t
}

/// G-13 (`LANGUAGE.md` §18 test 5): two pools after 600 ticks, bit for bit on every target.
fn g13() -> Trace {
    let mut t = Trace::new("G-13", "g13_pools_600", Some(G13_SRC), "particles.emit/step determinism: seed 0x006d6577, start + 600 ticks, then the view; the view hash is 18245781042533010295 (cap_g13_vm_particles.rs)");
    t.create(0x006d_6577);
    t.step(VmEvent::Start);
    t.steps(VmEvent::Tick, 600);
    let view = t.render();
    assert_eq!(view["fnv1a64"], format!("0x{:016x}", 18_245_781_042_533_010_295_u64), "G-13 view hash drifted");
    let state = fnv(t.vm().state().iter().flat_map(|v| v.to_bits().to_le_bytes()));
    assert_eq!(state, format!("0x{:016x}", 18_420_313_057_615_207_176_u64), "G-13 state hash drifted");
    t.extra.insert("rust_only".into(), json!({
        "state_fnv1a64": state,
        "note": "FNV-1a over every state cell's f64 bits (little endian) after the 600 ticks; no C accessor, checked by Rust and the wasm32 run",
    }));
    t
}

const SAVE_KEY: [u8; 32] = [0x42; 32];

/// G-14 (`LANGUAGE.md` §16.5a): `MSB1` round trip; one flipped byte resets to the declared defaults.
fn g14() -> Trace {
    let mut t = Trace::new("G-14", "g14_msb1_round_trip", Some(G14_SRC), "tick mutates every save field; mpl_vm_save → MSB1 bytes; a fresh VM (seed 99) shows the defaults, loads the blob (rc 0, view = the mutated one), then the blob with its last byte ^ 0x01 (rc -5 E-SAV-002 「存檔已重置」, view = the defaults again)");
    t.create(1);
    t.step(VmEvent::Start);
    t.step(VmEvent::Tick);
    let mutated = t.render();
    let blob = t.save(SAVE_KEY);
    t.create(99);
    let defaults = t.render();
    assert_ne!(mutated, defaults);
    assert_eq!(t.load(SAVE_KEY, &blob), 0);
    assert_eq!(t.render(), mutated);
    let mut flipped = blob;
    *flipped.last_mut().expect("non-empty blob") ^= 0x01;
    assert_eq!(t.load(SAVE_KEY, &flipped), -5);
    assert_eq!(t.render(), defaults);
    t
}

/// G-15 (`CANVAS.md` §9.3): patterns → segments, the 2/s pattern cap, replacement, the 8/s tap cap,
/// Low Power mutes and Reduce Motion's single light tap — all in tick time (`cap_g15_haptic.rs`).
fn g15() -> Trace {
    let mut t = Trace::new("G-15", "g15_haptic_caps", Some(G15_SRC), "haptic bytes: bit 7 set = pattern fx_index (0x80 | i), clear = tap 0 light / 1 medium / 2 heavy. Presses cycle mode 0 thump, 1 rumble, 2 thump+rumble in one step (the second replaces), 3 tap heavy. Third pattern in a second is dropped; low_power mutes all; reduce_motion turns a pattern into one light tap");
    t.create(42);
    t.fx_haptic(0);
    t.fx_haptic(1);
    for _ in 0..4 {
        t.step(PRESS);
    }
    t.steps(VmEvent::Tick, 30);
    t.set_env(json!({ "low_power": 1 }));
    for _ in 0..4 {
        t.step(PRESS);
    }
    t.set_env(json!({ "reduce_motion": 1 }));
    t.step(PRESS);
    t.set_env(json!({}));
    t.steps(VmEvent::Tick, 30);
    t.step(PRESS);
    t.steps(VmEvent::Tick, 30);
    t.step(PRESS);
    t
}

/// `cap_g16_synth.rs` `GOLDEN_PCM_HASHES` (sine, triangle, square, saw, noise at semitone 3).
const GOLDEN_PCM_HASHES: [u64; 5] =
    [0xdd80_11f0_022a_b167, 0xa349_02e6_f777_6e20, 0xb962_8f85_e9f8_c5b8, 0x1811_46f9_b2f4_233c, 0x2108_764f_c69f_64d7];

/// G-16 (`CANVAS.md` §9.2–§9.4): the 24/s synth cap trace, the VM's patch, and the golden PCM.
fn g16() -> Trace {
    let mut t = Trace::new("G-16", "g16_synth", Some(G16_SRC), "sfx bytes are CANVAS.md §9.2 u32 commands (kind 2 = synth: fx_index, pitch clamped to -24..24, gain in 1/15); a press spends 2 of the 24 synth slots of the second, the next ticks stage 8, 8, 6 (8 is the per-step cap), then nothing until tick 30 opens the next second (8). synth_pcm is 16-bit mono at FX_SAMPLE_RATE; fnv1a64 over the samples' little-endian bytes");
    t.create(7);
    let patch = t.fx_synth(0);
    t.step(VmEvent::Press { pad: 0, touch_id: 0, x: 10.0, y: 10.0 });
    for _ in 0..32 {
        t.step(VmEvent::Tick);
        if t.ops.last().expect("step")["expect"]["sfx"].as_array().expect("sfx").len() == 8 {
            break;
        }
    }
    t.synth_pcm(&patch, -24);
    let waves = [SynthWave::Sine, SynthWave::Triangle, SynthWave::Square, SynthWave::Saw, SynthWave::Noise];
    for (wave, golden) in waves.into_iter().zip(GOLDEN_PCM_HASHES) {
        let patch = SynthPatch {
            wave,
            freq: 440.0,
            to: 880.0,
            attack: 0.01,
            decay: 0.04,
            sustain: 0.6,
            hold: 0.03,
            release: 0.02,
            gain: 0.85,
            cutoff: 6000.0,
            vibrato_depth: 0.4,
            vibrato_rate: 5.0,
            ..SynthPatch::default()
        };
        assert_eq!(t.synth_pcm(&patch, 3), golden, "{wave:?} PCM drifted");
    }
    t
}

/// G-16 (`CANVAS.md` §9.3): Core's one mixer — one voice ending mid-buffer, eight square voices
/// held at −12 dBFS by the limiter (then × volume, 0 = exact silence), the 9th start stealing the
/// oldest, and an empty start that ends at once without stealing.
fn g16_mixer() -> Trace {
    let mut t = Trace::new("G-16", "g16_mixer", None, "48 kHz mono s16. Build the pcm table first: pcm[i] = mpl_vm_synth_pcm(patch, semitone), checked against samples and fnv1a64. A start's pcm is an index into it (null = an empty voice, len 0). Starts begin at the buffer's first frame in order; a start beyond 8 sounding voices steals the oldest. expect.ended = ended_ids[0..n_ended] in order (stolen or empty starts, then voices finished in this buffer); peak = max |sample| of out; fnv1a64 over out's little-endian bytes. Limiter: voices sum with -12 dBFS headroom, an instant-attack / 50 ms-release peak limiter holds the sum <= -12 dBFS, then x volume, truncated: |sample| <= 8230 x volume");
    let square = SynthPatch {
        wave: SynthWave::Square,
        freq: 440.0,
        to: 440.0,
        attack: 0.0,
        decay: 0.0,
        sustain: 1.0,
        hold: 0.05,
        release: 0.0,
        gain: 1.0,
        cutoff: 12_000.0,
        vibrato_depth: 0.0,
        vibrato_rate: 0.0,
        ..SynthPatch::default()
    };
    let sine = SynthPatch {
        wave: SynthWave::Sine,
        freq: 660.0,
        to: 660.0,
        attack: 0.002,
        decay: 0.01,
        sustain: 0.5,
        hold: 0.005,
        release: 0.01,
        gain: 0.8,
        ..square
    };
    let table: Vec<(SynthPatch, i32)> =
        std::iter::once((sine, 0)).chain([0, 2, 4, 5, 7, 9, 11, 12].map(|st| (square, st))).collect();
    let pcm: Vec<Vec<i16>> = table.iter().map(|(p, st)| synthesize_pcm(p, *st)).collect();
    t.extra.insert("pcm".into(), table.iter().zip(&pcm).map(|((p, st), s)| json!({
        "patch": patch_json(p), "semitone": st, "samples": s.len(), "fnv1a64": format!("0x{:016x}", pcm_hash_fnv1a64(s)),
    })).collect());
    assert_eq!((pcm[0].len(), pcm[1].len()), (1296, 2400));

    // One voice: 1296 samples end at frame 296 of the second buffer.
    t.mixer_create();
    assert!(t.mixer_render(&pcm, &[(1, Some(0), 1.0)], 1.0, 1000).is_empty());
    assert_eq!(t.mixer_render(&pcm, &[], 1.0, 1000), [1]);

    // Eight full-scale squares: the limiter holds −12 dBFS, volume scales it, 0 is silence.
    t.mixer_create();
    let eight: Vec<(u64, Option<usize>, f64)> = (0..8).map(|i| (11 + i as u64, Some(1 + i), 1.0)).collect();
    assert!(t.mixer_render(&pcm, &eight, 1.0, 1000).is_empty());
    let peak = |t: &Trace| t.ops.last().expect("render")["expect"]["peak"].as_u64().expect("peak");
    assert!((7000..=8230).contains(&peak(&t)), "8 voices limited to -12 dBFS");
    t.mixer_render(&pcm, &[], 0.5, 1000);
    assert!(peak(&t) <= 4115, "x volume 0.5");
    assert!(t.mixer_render(&pcm, &[], 0.0, 1000).into_iter().eq(11..=18));
    assert_eq!(peak(&t), 0, "volume 0 is exact silence");

    // Steal: the 9th start ends the oldest; an empty start ends at once and steals nothing.
    t.mixer_create();
    let eight: Vec<(u64, Option<usize>, f64)> = (0..8).map(|i| (21 + i as u64, Some(1 + i), 0.5)).collect();
    t.mixer_render(&pcm, &eight, 1.0, 256);
    assert_eq!(t.mixer_render(&pcm, &[(29, Some(1), 0.75)], 1.0, 256), [21]);
    assert_eq!(t.mixer_render(&pcm, &[(30, Some(2), 0.25), (31, None, 1.0), (32, Some(3), 1.0)], 0.75, 256), [22, 31, 23]);
    assert_eq!(t.mixer_render(&pcm, &[], 1.0, 2400), [24, 25, 26, 27, 28, 29, 30, 32]);
    t
}

/// G-17 (`CANVAS.md` §7.1–§7.3): Core's touch router — 5-finger cap (the 6th is refused), lowest free slot, move
/// coalescing, cancel → release order, the 8-events-per-frame cap that defers, never drops,
/// down/up/press/release (`g17_gestures.rs`).
fn g17() -> Trace {
    let mut t = Trace::new("G-17", "g17_router", None, "host pointer ids are opaque u64; coordinates in MPLVmEvent units (pads layout keys: 26 pads, 3 rows); each drain is one frame and its events go to mpl_vm_step in order");
    t.router_create(PadLayout::Keys);
    for (id, x) in [(10, 16.0), (20, 48.0), (30, 80.0), (40, 112.0), (50, 144.0), (55, 176.0)] {
        t.down(id, x, 24.0);
    }
    assert_eq!(t.drain(), 8);
    assert_eq!(t.drain(), 2);
    t.moved(20, 51.0, 24.0);
    t.moved(20, 62.2, 27.9);
    t.drain();
    t.cancel(20);
    t.drain();
    t.down(60, 144.0, 24.0);
    t.drain();
    t.moved(10, 20.0, 24.0);
    t.cancel_all();
    assert_eq!(t.drain(), 8);
    assert_eq!(t.drain(), 2);
    for (id, x) in [(100, 16.0), (101, 48.0), (102, 80.0), (103, 112.0)] {
        t.down(id, x, 24.0);
    }
    t.moved(100, 24.0, 24.0);
    t.up(103, 112.0, 24.0);
    assert_eq!(t.drain(), 8);
    assert_eq!(t.drain(), 2);
    t
}

/// G-18 (`CANVAS.md` §7.5): opt-in gravity in 1/16 g, changes at most 10 times a second (tick
/// time), zero while 「使用傾斜」 is off, out-of-range input rejected (`g18_motion.rs`).
fn g18() -> Trace {
    let mut t = Trace::new("G-18", "g18_motion", Some(G18_SRC), "each tick the host sets gravity_q (motion_on 1) and steps; the view draws gravity x/y/z as bar positions, so its hash shows what motion.* read. `reads` (Rust state: available, gravity) is informational. Off → zeros; gravity_q 17 → rc -2 (MPL_VM_E_ARG)");
    t.create(99);
    t.step(VmEvent::Tick);
    t.render();
    t.set_env(json!({ "motion_on": 0, "gravity_q": [12, -8, 16] }));
    t.step(VmEvent::Tick);
    t.render();
    assert_eq!(t.set_env(json!({ "motion_on": 1, "gravity_q": [17, 0, 0] })), -2);
    for tick in 1..=30_i32 {
        let qx = tick % 33 - 16;
        let qy = (tick * 3) % 33 - 16;
        t.set_env(json!({ "motion_on": 1, "gravity_q": [qx, qy, -qx] }));
        t.step(VmEvent::Tick);
        let s = t.vm().state()[..4].to_vec();
        t.ops.last_mut().expect("step")["reads"] = json!({ "available": s[0], "gravity": [s[1], s[2], s[3]] });
        t.render();
    }
    t.set_env(json!({ "motion_on": 0, "gravity_q": [5, -11, 16] }));
    t.step(VmEvent::Tick);
    t.render();
    t
}

const G12_SRC: &str = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit time }
state { fired: num = 0  trap_view: bool = false }
on start { timer.after("ping", 0.5) }
on timer(e) {
  if e.tag == "ping" {
    state.fired = 1
    state.trap_view = true
  }
}
view {
  if state.trap_view {
    while true {}
  }
  draw.clear(kit.deck)
}
"#;

const G13_SRC: &str = r#"@meow 8.0 for keyboard.canvas
state { a: list<Particle, 256> = []
  b: list<Particle, 256> = [] }
on tick {
  particles.emit(state.a, 5, 160, 80, {speed: vec2(20, 120), angle: vec2(0, 6.2832), life: vec2(0.2, 2), size: vec2(1, 6)})
  particles.emit(state.b, 3, 10, 10)
  particles.step(state.a, {gravity: vec2(3, 98), drag: 0.7})
  particles.step(state.b)
}
view {
  draw.particles(state.a)
  draw.particles(state.b, {shape: "square"})
}
"#;

const G14_SRC: &str = r#"@meow 8.0 for keyboard.canvas
struct Progress { stage: num, mode: "easy" | "hard" }
save {
  best: num = 7
  unlocked: [bool; 4] = [true, false, false, false]
  last: Progress = {stage: 2, mode: "easy"}
  tint: color = #4080C0
  align: "left" | "right" = "left"
  pos: vec2 = vec2(10, 20)
}
state {
  idx: num = 2
}
on tick {
  save.best = 99
  save.unlocked[state.idx] = true
  save.last.stage = 5
  save.last.mode = "hard"
  save.tint = #FF0080
  save.align = "right"
  save.pos = vec2(33, 44)
}
view {
  draw.clear(save.tint)
  draw.number(save.best, save.pos.x, save.pos.y)
}
"#;

const G15_SRC: &str = "@meow 8.0 for keyboard.canvas
cart { needs: draw haptic kit pads time }
let thump = [{at: 0, kind: \"tap\", strength: 1, sharp: 0.3, dur: 0},
             {at: 0.08, kind: \"buzz\", strength: 0.5, sharp: 0.1, dur: 0.15}]
let rumble = [{at: 0, kind: \"buzz\", strength: 0.8, sharp: 0.4, dur: 0.5}]
state { mode: num = 0 }
on press(p) {
  if state.mode == 0 {
    haptic.pattern(thump)
  } else if state.mode == 1 {
    haptic.pattern(rumble)
  } else if state.mode == 2 {
    // Two patterns in the same step: second replaces first (no stacking).
    haptic.pattern(thump)
    haptic.pattern(rumble)
  } else {
    haptic.tap(\"heavy\")
  }
  state.mode = (state.mode + 1) % 4
}
on tick {
  let _ = time.tick
}
view { draw.clear(kit.ink) }
";

const G16_SRC: &str = r#"@meow 8.0 for keyboard.canvas
cart {
  needs: draw kit pads sfx
  rate: 30
}
let p0 = { wave: "square", freq: 440, attack: 0.005, decay: 0.05, sustain: 0.4, release: 0.05 }
on press(p) {
  sfx.synth(p0, {pitch: -30, gain: 0.5})
  sfx.synth(p0, {pitch: 12, gain: 1})
}
on tick {
  for i in 0..10 {
    sfx.synth(p0, {pitch: i, gain: 0.8})
  }
}
view { draw.clear(kit.deck) }
"#;

const G18_SRC: &str = r#"@meow 8.0 for keyboard.canvas
cart {
  needs: [draw, motion]
  rate: 30
}
state {
  avail: bool = false
  gx: num = 0
  gy: num = 0
  gz: num = 0
}
on tick {
  state.avail = motion.available
  let g = motion.gravity
  state.gx = g.x
  state.gy = g.y
  state.gz = g.z
}
view {
  draw.clear(#202830)
  let g = motion.gravity
  draw.rect(150 + g.x * 140, 10, 20, 40, #FF4040)
  draw.rect(150 + g.y * 140, 60, 20, 40, #40FF40)
  draw.rect(150 + g.z * 140, 110, 20, 40, #4080FF)
  if motion.available {
    draw.rect(0, 0, 8, 8, #FFFFFF)
  }
}
"#;

/// `MPLVmEnv.kit_rgba` (packed `0xRRGGBBAA`) as `VmEnv::kit_colors`, the C path's field copy.
pub fn kit_colors(rgba: &[u32; 14]) -> [[f64; 4]; 14] {
    rgba.map(|p| [24, 16, 8, 0].map(|s| f64::from((p >> s) & 0xFF) / 255.0))
}

/// The two kits the sprite goldens and vector use: `kit_a` = `VmEnv`'s default (light), `kit_b`
/// a dark kit whose `border` is translucent (`#6C6488CC`, straight alpha survives `mpl_vm_sprite`).
pub fn sprite_kits() -> [(&'static str, [u32; 14]); 2] {
    let light = VmEnv::default().kit_colors.map(|c| pack_rgba(c[0], c[1], c[2], c[3]));
    let dark = [
        0x1E1B_2EFF, 0x2A26_40FF, 0x2A26_40FF, 0xF2EE_E6FF, 0xB8B2_C8FF, 0x3A34_58FF, 0x4A44_70FF,
        0xF2EE_E6FF, 0x7FD1_B9FF, 0xF25F_5CFF, 0x2E2A_44FF, 0x2420_3AFF, 0xF2EE_E6FF, 0x6C64_88CC,
    ];
    [("kit_a", light), ("kit_b", dark)]
}

/// Program sprites (abi item 11, `C§8.3`, `L§9.4`): the compiler's `ext_table` sprite table read
/// back through `mpl_vm_sprite` under two kits; an index past the table is `MPL_VM_E_ARG`.
fn sprite_table() -> Trace {
    let mut t = Trace::new("SPRITE", "sprite_table", Some(SPRITE_SRC), "sprite 0 fish 7x5 [accent, ink], sprite 1 star 5x5 [pill, accent2, border] (25 cells: odd, so the packed table has a spare nibble); kit_a = the default env kit, then set_env kit_rgba = kit_b (dark, translucent border #6C6488CC); idx 2 is past the table. The view's MDL1 does not depend on the kit (fnv equal before and after)");
    let [(_, kit_a), (_, kit_b)] = sprite_kits();
    t.create(1);
    t.set_env(json!({ "kit_rgba": kit_a }));
    for idx in 0..3 {
        t.sprite(idx);
    }
    t.step(VmEvent::Start);
    let before = t.render();
    t.set_env(json!({ "kit_rgba": kit_b }));
    t.sprite(0);
    t.sprite(1);
    assert_eq!(t.render(), before, "the SPRITE op names an index; the kit only changes the texture");
    t
}

pub const SPRITE_SRC: &str = r#"@meow 8.0 for keyboard.canvas
sprite fish 7x5 [kit.accent, kit.ink] {
  .1111.1
  1211111
  111111.
  .1111.1
  ..1....
}
sprite star 5x5 [kit.pill, kit.accent2, kit.border] {
  ..1..
  .121.
  13331
  .121.
  ..1..
}
view {
  draw.clear(#101018)
  draw.sprite(fish, 40, 40, {scale: 4})
  draw.sprite(fish, 110, 40, {scale: 4, flipX: true})
  draw.sprite(star, 180, 40, {scale: 6, rot: 0.6})
  draw.sprite(fish, 260, 40, {scale: 3, rot: -1.2, flipX: true})
  draw.sprite(star, 60, 115, {scale: 2.5})
  draw.sprite(fish, 170, 115, {scale: 8})
}
"#;

pub const SPRITE_PARTICLES_SRC: &str = r#"@meow 8.0 for keyboard.canvas
sprite star 5x5 [kit.pill, kit.accent2, kit.border] {
  ..1..
  .121.
  13331
  .121.
  ..1..
}
state { p: list<Particle, 16> = [] }
on start {
  for i in 0..5 {
    state.p.push({x: 40 + 60 * i, y: 80, vx: 0, vy: 0, age: i * 0.75, life: 4, size: 10 + 6 * i})
  }
}
view {
  draw.clear(#101018)
  draw.particles(state.p, {shape: star, color: #FFFFFF, to: #80C0FF})
}
"#;
