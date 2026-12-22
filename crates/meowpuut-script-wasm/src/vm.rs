#![forbid(unsafe_code)]
//! The `web.playground` VM (HOSTS.md §18, CAPABILITY_GAPS G-19): one session
//! per loaded program, run inside the page's Web Worker. The header's host
//! decides the mode (`host::table::simulate`): `for web.playground` is native
//! mode; any other runnable host is simulated with its own row. Live hosts
//! step the `MBC1` VM; baked-views hosts (`deco.widget` …) evaluate a view
//! for one snapshot. Every input (events, pads, the panel's clock, date,
//! battery and session) arrives as an argument: this module, like the whole
//! of `mew.wasm`, imports nothing, so no export can reach the DOM, the
//! network, storage or a clock (HOSTS.md §18.3).

use crate::run::{diagnostics, DiagnosticOut};
use meowpuut_script::check::sig::enums::{LOCALE, SESSION_KIND};
use meowpuut_script::drawlist::view_eval::ViewEnv;
use meowpuut_script::host::table::{simulate, Simulation};
use meowpuut_script::host::{Cap, Exec, HostId, ViewSpace};
use meowpuut_script::mbc::format::MAGIC as MBC_MAGIC;
use meowpuut_script::mbc::{
    decode, synthesize_pcm_into, FxEntry, PadLayout, PadSlot, Policy, TouchSlot, Vm, VmEnv, VmError, VmEvent, VmTrap, FX_SAMPLE_RATE,
};
use meowpuut_script::{route, site, ParamOverrides, Report};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

enum Session {
    Live { vm: Box<Vm>, sim: Simulation },
    /// The checked source, re-evaluated per snapshot (the program is a few KiB).
    Baked { source: String, sim: Simulation, env: Box<ViewEnv> },
}

thread_local! {
    /// `handle - 1` indexes this table; a freed slot is reused.
    static SESSIONS: RefCell<Vec<Option<Session>>> = const { RefCell::new(Vec::new()) };
}

fn insert(s: Session) -> u32 {
    SESSIONS.with_borrow_mut(|all| {
        let i = all.iter().position(Option::is_none).unwrap_or_else(|| {
            all.push(None);
            all.len() - 1
        });
        all[i] = Some(s);
        u32::try_from(i + 1).expect("fewer than 2^32 sessions")
    })
}

fn with_session<R>(handle: u32, f: impl FnOnce(&mut Session) -> R) -> Option<R> {
    let i = usize::try_from(handle).ok()?.checked_sub(1)?;
    SESSIONS.with_borrow_mut(|all| all.get_mut(i).and_then(Option::as_mut).map(f))
}

/// Drops the session; `false` when `handle` names none.
pub fn free(handle: u32) -> bool {
    let Some(i) = usize::try_from(handle).ok().and_then(|h| h.checked_sub(1)) else { return false };
    SESSIONS.with_borrow_mut(|all| all.get_mut(i).and_then(Option::take).is_some())
}

#[derive(Serialize, Debug, Default)]
pub struct LoadOut {
    pub ok: bool,
    /// `0` when nothing was loaded.
    pub handle: u32,
    /// The host whose row applies (the header's).
    pub host: Option<&'static str>,
    /// `false` in native mode (`for web.playground`).
    pub simulated: bool,
    /// `live` (handlers + `view` in the VM) or `views` (baked views per snapshot).
    pub exec: Option<&'static str>,
    /// The snapshot fields the page feeds from its panel: `clock`, `date`, `battery`, `session`.
    pub panel: Vec<&'static str>,
    /// The views a step can render: `[null]` for the unnamed `view { }`.
    pub views: Vec<Option<String>>,
    pub width: f32,
    pub height: f32,
    /// Live hosts: `none`, `one`, `two` or `keys`, and the pads' outline style.
    pub pads: Option<&'static str>,
    pub pads_outline: bool,
    pub rate: Option<u16>,
    pub diagnostics: Vec<DiagnosticOut>,
    pub error: Option<String>,
}

fn rejected(error: String, report: Option<(&Report, &str)>) -> LoadOut {
    let diagnostics = report.map(|(r, s)| diagnostics(r, s)).unwrap_or_default();
    LoadOut { error: Some(error), diagnostics, ..LoadOut::default() }
}

fn pads_name(p: PadLayout) -> &'static str {
    match p {
        PadLayout::None => "none",
        PadLayout::One => "one",
        PadLayout::Two => "two",
        PadLayout::Keys => "keys",
    }
}

/// The header's host, when the routing names one; a header without `for`
/// is `keyboard.theme` (LANGUAGE.md §4).
fn header_host(source: &str) -> Option<HostId> {
    let mut scratch = meowpuut_script::diag::Sink::new();
    let routing = route::classify(source, &mut scratch)?;
    if routing.unknown_host {
        return None;
    }
    Some(routing.header.host.map_or(HostId::KeyboardTheme, |h| h.node))
}

/// Loads `@meow` source, or `MBC1` bytes (run with the defaults the apps
/// give a bare module: one pad, 30 Hz), into a new session.
pub fn load(input: &[u8], seed: u64) -> LoadOut {
    if input.starts_with(&MBC_MAGIC) {
        return load_mbc(input, seed);
    }
    let Ok(source) = std::str::from_utf8(input) else {
        return rejected("the input is neither MBC1 nor UTF-8 source".into(), None);
    };
    let Some(host) = header_host(source) else {
        let report = meowpuut_script::check(source, None);
        return rejected("the header does not name a host".into(), Some((&report, source)));
    };
    let sim = simulate(host);
    match sim.profile.exec {
        Exec::Live => load_live(source, sim, seed),
        Exec::BakeViews => load_baked(source, sim),
        Exec::BakeTheme | Exec::DataOnly => {
            rejected(format!("`{}` has no view to run here (keyboard themes preview through mew_kdl_build)", host.id()), None)
        }
        Exec::Outfit | Exec::Pattern => {
            rejected(format!("`{}` has no view to run here (outfits preview through mew_outfit_compile)", host.id()), None)
        }
    }
}

fn load_mbc(bytes: &[u8], seed: u64) -> LoadOut {
    let module = match decode(bytes) {
        Ok(m) => m,
        Err(e) => return rejected(format!("MBC1 does not decode: {e:?}"), None),
    };
    let Some(&host) = HostId::ALL.get(usize::from(module.host)) else {
        return rejected(format!("MBC1 names host index {}", module.host), None);
    };
    let sim = simulate(host);
    start_live(bytes, sim, seed, PadLayout::One, 30, false, None)
}

fn load_live(source: &str, sim: Simulation, seed: u64) -> LoadOut {
    let host = sim.host;
    let policy = Policy { host, granted: sim.profile.caps };
    let out = match meowpuut_script::compile_mbc_cart(source, &policy, &ParamOverrides::default()) {
        Ok(o) => o,
        Err(r) => return rejected("the program does not compile".into(), Some((&r, source))),
    };
    let (module, cart, _) = out.value;
    let pads = match (cart.pad_count, cart.pad_rows) {
        (0, _) => PadLayout::None,
        (1, _) => PadLayout::One,
        (2, _) => PadLayout::Two,
        (26, 3) => PadLayout::Keys,
        (n, rows) => unreachable!("the checker folded an unknown pad layout ({n} pads, {rows} rows)"),
    };
    let rate = cart.rate.or(sim.profile.budgets.rate_default).expect("a live host has a default rate");
    let outline = cart.pads_outline.unwrap_or(pads == PadLayout::Keys);
    start_live(&module, sim, seed, pads, rate, outline, Some((&out.report, source)))
}

fn start_live(
    mbc: &[u8],
    sim: Simulation,
    seed: u64,
    pads: PadLayout,
    rate: u16,
    pads_outline: bool,
    report: Option<(&Report, &str)>,
) -> LoadOut {
    let host = sim.host;
    let mut vm = match Vm::new(mbc, &Policy { host, granted: sim.profile.caps }, seed) {
        Ok(vm) => vm,
        Err(VmError::UnsupportedHost { host }) => return rejected(format!("`{}` does not run in the VM", host.id()), None),
        Err(e) => return rejected(format!("the module does not load: {e:?}"), None),
    };
    let mut env = vm.env().clone();
    env.pad_layout = pads;
    env.rate = f64::from(rate);
    vm.set_env(env).expect("the load env holds the VM's own defaults");
    let (width, height) = (vm.env().box_w as f32, vm.env().box_h as f32);
    LoadOut {
        ok: true,
        handle: insert(Session::Live { vm: Box::new(vm), sim }),
        host: Some(host.id()),
        simulated: host != HostId::WebPlayground,
        exec: Some("live"),
        panel: sim.panel.iter().map(Cap::name).collect(),
        views: vec![None],
        width,
        height,
        pads: Some(pads_name(pads)),
        pads_outline,
        rate: Some(rate),
        diagnostics: report.map(|(r, s)| diagnostics(r, s)).unwrap_or_default(),
        error: None,
    }
}

fn load_baked(source: &str, sim: Simulation) -> LoadOut {
    let host = sim.host;
    let program = match meowpuut_script::parse_view(source, Some(host.id())) {
        Ok(p) => p,
        Err(r) => return rejected("the program does not parse".into(), Some((&r, source))),
    };
    let checked = match program.check() {
        Ok(c) => c,
        Err(r) => return rejected("the program does not check".into(), Some((&r, source))),
    };
    let report = checked.report(meowpuut_script::Phase::Checked);
    let views: Vec<Option<String>> = program
        .file()
        .items
        .iter()
        .filter_map(|i| match &i.kind {
            meowpuut_script::ast::ItemKind::View(v) => Some(v.name.as_ref().map(|n| n.name.clone())),
            _ => None,
        })
        .collect();
    let mut env = ViewEnv::default();
    if let ViewSpace::Fixed { w, h } = sim.profile.space {
        env.box_w = f32::from(w);
        env.box_h = f32::from(h);
    }
    LoadOut {
        ok: true,
        host: Some(host.id()),
        simulated: true,
        exec: Some("views"),
        panel: sim.panel.iter().map(Cap::name).collect(),
        width: env.box_w,
        height: env.box_h,
        views,
        diagnostics: diagnostics(&report, source),
        handle: insert(Session::Baked { source: source.to_string(), sim, env: Box::new(env) }),
        ..LoadOut::default()
    }
}

/// One `mew_vm_step` request. Absent `env` fields keep their last value.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct StepIn {
    #[serde(default)]
    pub env: EnvIn,
    /// Live programs: stepped in order, then the view is rendered.
    #[serde(default)]
    pub events: Vec<EventIn>,
    /// Baked views: which one (`null`: the unnamed `view { }`).
    #[serde(default)]
    pub view: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct EnvIn {
    pub scheme: Option<Scheme>,
    pub reduce_motion: Option<bool>,
    pub low_power: Option<bool>,
    /// `zh`, `en` or `ja`.
    pub locale: Option<String>,
    /// `[w, h]` in pt (hosts whose space is the host's box).
    #[serde(rename = "box")]
    pub box_size: Option<[f32; 2]>,
    pub clock: Option<ClockIn>,
    pub date: Option<DateIn>,
    pub battery: Option<BatteryIn>,
    pub session: Option<SessionIn>,
    /// Baked views: the ambient clock in ms.
    pub clock_ms: Option<f32>,
    /// Live: `1/16 g` steps per axis, and the cart's 「使用傾斜」 toggle.
    pub gravity: Option<[i8; 3]>,
    pub motion_on: Option<bool>,
    pub pads: Option<Vec<PadIn>>,
    pub touches: Option<Vec<TouchIn>>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    Light,
    Dark,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClockIn {
    pub hour: u8,
    pub minute: u8,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DateIn {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    /// `1` = Monday … `7` = Sunday.
    pub weekday: u8,
    pub day_of_year: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatteryIn {
    pub level: f64,
    pub charging: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionIn {
    /// One of the program's `cart.states`.
    pub state: String,
    pub kind: String,
    pub step: u16,
    pub steps: u16,
    pub started_at: f64,
    pub ends_at: f64,
    pub minutes: u16,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct PadIn {
    pub down: bool,
    pub held_ticks: u32,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(deny_unknown_fields)]
pub struct TouchIn {
    pub down: bool,
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum EventIn {
    Start,
    Tick,
    Pause,
    Resume,
    Press(PadEventIn),
    Release(PadEventIn),
    Touch(TouchEventIn),
}

/// `pad` absent: the pad under `(x, y)` in the 320 × 160 canvas (CANVAS.md §7.3).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PadEventIn {
    pub pad: Option<u8>,
    #[serde(default)]
    pub touch_id: u8,
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TouchEventIn {
    pub id: u8,
    pub phase: TouchPhaseIn,
    pub x: f64,
    pub y: f64,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
pub enum TouchPhaseIn {
    Down,
    Move,
    Up,
    Cancel,
}

/// Rejects a snapshot field the row does not let the panel feed (HOSTS.md
/// §2.1 「模擬」) and any value outside its domain (HOSTS.md §3.5).
fn check_env(e: &EnvIn, sim: Simulation, live: bool) -> Result<(), String> {
    let fed = [(e.clock.is_some(), Cap::Clock), (e.date.is_some(), Cap::Date), (e.battery.is_some(), Cap::Battery), (e.session.is_some(), Cap::Session)];
    if let Some((_, cap)) = fed.iter().find(|(given, cap)| *given && !sim.panel.contains(*cap)) {
        return Err(format!("`{}` does not grant `{}`: the panel has no such field", sim.host.id(), cap.name()));
    }
    let bad = |field: &str| Err(format!("env.{field} is out of range"));
    if e.locale.as_deref().is_some_and(|l| !LOCALE.contains(&l)) {
        return bad("locale");
    }
    if e.box_size.is_some_and(|[w, h]| !(1.0..=4096.0).contains(&w) || !(1.0..=4096.0).contains(&h)) {
        return bad("box");
    }
    if e.clock.as_ref().is_some_and(|c| c.hour > 23 || c.minute > 59) {
        return bad("clock");
    }
    if e.date.as_ref().is_some_and(|d| {
        !(1..=12).contains(&d.month) || !(1..=31).contains(&d.day) || !(1..=7).contains(&d.weekday) || !(1..=366).contains(&d.day_of_year)
    }) {
        return bad("date");
    }
    if e.battery.as_ref().is_some_and(|b| !(0.0..=1.0).contains(&b.level)) {
        return bad("battery.level");
    }
    if let Some(s) = &e.session {
        let ok = SESSION_KIND.contains(&s.kind.as_str())
            && (1..=8).contains(&s.steps)
            && s.step <= s.steps
            && (1..=480).contains(&s.minutes)
            && s.started_at.is_finite()
            && s.ends_at.is_finite();
        if !ok {
            return bad("session");
        }
    }
    let g = meowpuut_script::limits::MOTION_GRAVITY_STEPS;
    if e.gravity.is_some_and(|q| q.iter().any(|v| !(-g..=g).contains(v))) {
        return bad("gravity");
    }
    if e.pads.as_ref().is_some_and(|p| p.len() > 26) || e.touches.as_ref().is_some_and(|t| t.len() > 4) {
        return bad("pads/touches");
    }
    let only_live = e.gravity.is_some() || e.motion_on.is_some() || e.pads.is_some() || e.touches.is_some();
    match (live, only_live, e.clock_ms.is_some()) {
        (false, true, _) => Err("gravity, motion_on, pads and touches are inputs of a live program".into()),
        (true, _, true) => Err("clock_ms is the ambient clock of baked views; a live program counts ticks".into()),
        _ => Ok(()),
    }
}

fn locale_index(l: &str) -> u8 {
    LOCALE.iter().position(|x| *x == l).expect("checked by check_env") as u8
}

fn apply_live(vm: &mut Vm, e: &EnvIn) {
    let mut env: VmEnv = vm.env().clone();
    if let Some(s) = e.scheme {
        env.scheme = u8::from(s == Scheme::Dark);
    }
    env.reduce_motion = e.reduce_motion.unwrap_or(env.reduce_motion);
    env.low_power = e.low_power.unwrap_or(env.low_power);
    if let Some(l) = &e.locale {
        env.locale = locale_index(l);
    }
    if let Some([w, h]) = e.box_size {
        (env.box_w, env.box_h) = (f64::from(w), f64::from(h));
    }
    if let Some(c) = &e.clock {
        (env.clock_hour, env.clock_minute) = (c.hour, c.minute);
    }
    if let Some(d) = &e.date {
        (env.date_year, env.date_month, env.date_day, env.date_weekday, env.date_day_of_year) = (d.year, d.month, d.day, d.weekday, d.day_of_year);
    }
    if let Some(b) = &e.battery {
        (env.battery_level, env.battery_charging) = (b.level, b.charging);
    }
    // No live row grants `session` (HOSTS.md §2.1), so `check_env` refused it.
    debug_assert!(e.session.is_none());
    env.gravity_q = e.gravity.unwrap_or(env.gravity_q);
    env.motion_on = e.motion_on.unwrap_or(env.motion_on);
    vm.set_env(env).unwrap_or_else(|err| panic!("check_env admitted an env the VM refuses: {err:?}"));
    if let Some(p) = &e.pads {
        vm.set_pad_states(&p.iter().map(|p| PadSlot { down: p.down, held_ticks: p.held_ticks }).collect::<Vec<_>>());
    }
    if let Some(t) = &e.touches {
        vm.set_touch_states(&t.iter().map(|t| TouchSlot { down: t.down, x: t.x, y: t.y }).collect::<Vec<_>>());
    }
}

fn apply_baked(env: &mut ViewEnv, e: &EnvIn) {
    if let Some(s) = e.scheme {
        env.dark = s == Scheme::Dark;
    }
    env.reduce_motion = e.reduce_motion.unwrap_or(env.reduce_motion);
    env.low_power = e.low_power.unwrap_or(env.low_power);
    if let Some(l) = &e.locale {
        env.locale.clone_from(l);
    }
    if let Some([w, h]) = e.box_size {
        (env.box_w, env.box_h) = (w, h);
    }
    if let Some(c) = &e.clock {
        (env.hour, env.minute) = (c.hour, c.minute);
    }
    if let Some(d) = &e.date {
        (env.year, env.month, env.day, env.weekday, env.day_of_year) = (d.year, d.month, d.day, d.weekday, d.day_of_year);
    }
    if let Some(b) = &e.battery {
        (env.battery_level, env.battery_charging) = (b.level, b.charging);
    }
    if let Some(s) = &e.session {
        env.session_state.clone_from(&s.state);
        env.session_kind.clone_from(&s.kind);
        (env.session_step, env.session_steps, env.session_minutes) = (s.step, s.steps, s.minutes);
        (env.session_started_at, env.session_ends_at) = (s.started_at, s.ends_at);
    }
    env.clock_ms = e.clock_ms.unwrap_or(env.clock_ms);
}

#[derive(Serialize, Debug, Default)]
pub struct StepOut {
    pub ok: bool,
    /// `ok`, or `out_of_fuel` when a handler or the view ran out (rolled
    /// back; the page keeps its previous frame when `view` is `null`).
    pub status: &'static str,
    pub fuel_used: u32,
    /// `fx_table` / sound commands, in order (`mew_vm_fx_pcm` renders a synth entry).
    pub sfx: Vec<u32>,
    pub haptic: Vec<u8>,
    pub save_dirty: bool,
    /// The next tick a handler needs; ticks before it may be skipped.
    pub wake_at_tick: u64,
    pub view: Option<ViewMeta>,
    pub mdl_bytes: usize,
    pub diagnostics: Vec<DiagnosticOut>,
    pub error: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct ViewMeta {
    pub fuel_used: u32,
    pub flash_clamped: bool,
    pub dropped_ops: bool,
    pub dropped_area: bool,
    pub r_drw_001: bool,
}

fn step_fail(error: String) -> (StepOut, Vec<u8>) {
    (StepOut { status: "ok", error: Some(error), ..StepOut::default() }, Vec::new())
}

fn event(e: &EventIn, pads: PadLayout) -> Result<VmEvent, String> {
    let pad = |p: &PadEventIn| -> Result<(u8, u8), String> {
        let idx = match p.pad {
            Some(i) => i,
            None => u8::try_from(pads.at(p.x, p.y)).map_err(|_| format!("no pad at ({}, {})", p.x, p.y))?,
        };
        if idx >= pads.count() || p.touch_id > 3 {
            return Err(format!("pad {idx} / touch {} is outside the `{}` layout", p.touch_id, pads_name(pads)));
        }
        Ok((idx, p.touch_id))
    };
    Ok(match e {
        EventIn::Start => VmEvent::Start,
        EventIn::Tick => VmEvent::Tick,
        EventIn::Pause => VmEvent::Pause,
        EventIn::Resume => VmEvent::Resume,
        EventIn::Press(p) => pad(p).map(|(pad, touch_id)| VmEvent::Press { pad, touch_id, x: p.x, y: p.y })?,
        EventIn::Release(p) => pad(p).map(|(pad, touch_id)| VmEvent::Release { pad, touch_id, x: p.x, y: p.y })?,
        EventIn::Touch(t) if t.id > 3 => return Err(format!("touch id {} is over 3", t.id)),
        EventIn::Touch(t) => VmEvent::Touch { id: t.id, phase: t.phase as u8, x: t.x, y: t.y },
    })
}

/// Applies the snapshot, steps the events and renders the view: the JSON
/// document and the `MDL1` bytes (empty when no view was produced).
pub fn step(handle: u32, json: &[u8]) -> (StepOut, Vec<u8>) {
    let req: StepIn = match serde_json::from_slice(json) {
        Ok(r) => r,
        Err(e) => return step_fail(format!("bad request: {e}")),
    };
    with_session(handle, |s| match s {
        Session::Live { vm, sim } => step_live(vm, *sim, &req),
        Session::Baked { source, sim, env } => step_baked(source, *sim, env, &req),
    })
    .unwrap_or_else(|| step_fail(format!("no session {handle}")))
}

fn step_live(vm: &mut Vm, sim: Simulation, req: &StepIn) -> (StepOut, Vec<u8>) {
    if req.view.is_some() {
        return step_fail("a live program has one unnamed view".into());
    }
    if let Err(e) = check_env(&req.env, sim, true) {
        return step_fail(e);
    }
    let pads = vm.env().pad_layout;
    let events = match req.events.iter().map(|e| event(e, pads)).collect::<Result<Vec<_>, _>>() {
        Ok(evs) => evs,
        Err(e) => return step_fail(e),
    };
    apply_live(vm, &req.env);
    let mut out = StepOut { ok: true, status: "ok", ..StepOut::default() };
    for ev in events {
        match vm.step(ev) {
            Ok(r) => {
                if r.timer_traps > 0 {
                    out.status = "out_of_fuel";
                }
                out.fuel_used = out.fuel_used.saturating_add(r.fuel_used);
                out.sfx.extend_from_slice(&r.sfx[..usize::from(r.sfx_len)]);
                out.haptic.extend_from_slice(&r.haptic[..usize::from(r.haptic_len)]);
            }
            Err(VmTrap::OutOfFuel) => {
                out.status = "out_of_fuel";
                break;
            }
            Err(VmTrap::BadStringHandle { pc }) => return step_fail(format!("VM trap: bad string handle at pc {pc}")),
        }
    }
    out.sfx.truncate(meowpuut_script::mbc::vm::MAX_SFX_PER_STEP);
    out.haptic.truncate(meowpuut_script::mbc::vm::MAX_HAPTIC_PER_STEP);
    out.save_dirty = vm.is_save_dirty();
    out.wake_at_tick = vm.wake_at_tick();
    let mdl = match vm.render_view(0) {
        Ok(v) => {
            out.view = Some(ViewMeta {
                fuel_used: v.fuel_used,
                flash_clamped: v.flash_clamped,
                dropped_ops: v.dropped_ops,
                dropped_area: v.dropped_area,
                r_drw_001: v.r_drw_001,
            });
            v.mdl.to_vec()
        }
        Err(VmTrap::OutOfFuel) => {
            out.status = "out_of_fuel";
            Vec::new()
        }
        Err(VmTrap::BadStringHandle { pc }) => return step_fail(format!("VM trap: bad string handle at pc {pc}")),
    };
    out.mdl_bytes = mdl.len();
    (out, mdl)
}

fn step_baked(source: &str, sim: Simulation, env: &mut ViewEnv, req: &StepIn) -> (StepOut, Vec<u8>) {
    if !req.events.is_empty() {
        return step_fail("baked views take no events".into());
    }
    if let Err(e) = check_env(&req.env, sim, false) {
        return step_fail(e);
    }
    apply_baked(env, &req.env);
    let budget = site::view_budget(sim.host);
    match meowpuut_script::bake_view_mdl(source, Some(sim.host.id()), &ParamOverrides::default(), req.view.as_deref(), env, budget) {
        Ok(o) => {
            let out = StepOut { ok: true, status: "ok", mdl_bytes: o.value.len(), ..StepOut::default() };
            (out, o.value)
        }
        Err(r) => {
            let mut out = StepOut { status: "ok", error: Some("the view does not evaluate".into()), ..StepOut::default() };
            out.diagnostics = diagnostics(&r, source);
            (out, Vec::new())
        }
    }
}

#[derive(Serialize, Debug, Default)]
pub struct SaveOut {
    pub ok: bool,
    /// `E-SAV-002` when a restore was refused (the `save` slots are reset).
    pub code: Option<&'static str>,
    pub bytes: usize,
    pub error: Option<String>,
}

fn key32(key: &[u8]) -> Result<&[u8; 32], SaveOut> {
    key.try_into().map_err(|_| SaveOut { error: Some(format!("the save key is 32 bytes, not {}", key.len())), ..SaveOut::default() })
}

fn live_vm<R>(handle: u32, f: impl FnOnce(&mut Vm) -> R) -> Result<R, String> {
    with_session(handle, |s| match s {
        Session::Live { vm, .. } => Ok(f(vm)),
        Session::Baked { .. } => Err("baked views keep no save".to_string()),
    })
    .unwrap_or_else(|| Err(format!("no session {handle}")))
}

/// The authenticated `MSB1` of the session's `save` slots (`LANGUAGE.md`
/// §16.5a); the page stores it (IndexedDB) under the program's hash.
pub fn save(handle: u32, key: &[u8]) -> (SaveOut, Vec<u8>) {
    let key = match key32(key) {
        Ok(k) => k,
        Err(out) => return (out, Vec::new()),
    };
    match live_vm(handle, |vm| vm.save_msb1(key)) {
        Ok(Ok(blob)) => (SaveOut { ok: true, bytes: blob.len(), ..SaveOut::default() }, blob),
        Ok(Err(e)) => (SaveOut { error: Some(format!("no save to write: {e:?}")), ..SaveOut::default() }, Vec::new()),
        Err(e) => (SaveOut { error: Some(e), ..SaveOut::default() }, Vec::new()),
    }
}

/// Loads an `MSB1` blob; a refused one resets the slots (`E-SAV-002`, 「存檔已重置」).
pub fn restore(handle: u32, key: &[u8], blob: &[u8]) -> SaveOut {
    let key = match key32(key) {
        Ok(k) => k,
        Err(out) => return out,
    };
    match live_vm(handle, |vm| vm.load_msb1(key, blob)) {
        Ok(Ok(())) => SaveOut { ok: true, bytes: blob.len(), ..SaveOut::default() },
        Ok(Err(e)) => SaveOut { code: Some(e.code()), error: Some(format!("{e:?}")), ..SaveOut::default() },
        Err(e) => SaveOut { error: Some(e), ..SaveOut::default() },
    }
}

#[derive(Serialize, Debug, Default)]
pub struct FxOut {
    pub ok: bool,
    pub sample_rate: u32,
    pub samples: usize,
    pub error: Option<String>,
}

/// 16-bit mono PCM (little-endian) of synth entry `fx_index`, `semitone`
/// steps from its pitch, for the page's `AudioWorklet` (HOSTS.md §18.4).
pub fn fx_pcm(handle: u32, fx_index: u32, semitone: i32) -> (FxOut, Vec<u8>) {
    let pcm = live_vm(handle, |vm| match vm.module().ext.fx_table.get(fx_index as usize) {
        Some(FxEntry::Synth(patch)) => {
            let mut buf = vec![0i16; patch.sample_count()];
            let n = synthesize_pcm_into(patch, semitone, &mut buf);
            buf.truncate(n);
            Ok(buf)
        }
        Some(FxEntry::Haptic(_)) | None => Err(format!("fx {fx_index} is not a synth patch")),
    });
    match pcm.and_then(|r| r) {
        Ok(buf) => {
            let bytes: Vec<u8> = buf.iter().flat_map(|s| s.to_le_bytes()).collect();
            (FxOut { ok: true, sample_rate: FX_SAMPLE_RATE, samples: buf.len(), error: None }, bytes)
        }
        Err(e) => (FxOut { error: Some(e), ..FxOut::default() }, Vec::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meowpuut_script::mpl_prompt::example;

    fn step_json(handle: u32, req: &str) -> StepOut {
        step(handle, req.as_bytes()).0
    }

    /// G-20: the panel feeds only what the applied row grants (HOSTS.md §2.1 「模擬」).
    #[test]
    fn the_panel_feeds_only_the_simulated_hosts_data() {
        let native = load(example(HostId::WebPlayground).as_bytes(), 1);
        assert!(native.ok && !native.simulated && native.pads == Some("keys"), "{native:?}");
        assert_eq!(native.panel, ["clock", "date"]);
        let refused = step_json(native.handle, r#"{"env": {"battery": {"level": 0.5, "charging": false}}}"#);
        assert!(!refused.ok && refused.error.unwrap().contains("does not grant `battery`"));
        assert!(step_json(native.handle, r#"{"events": [{"kind": "start"}, {"kind": "press", "x": 160, "y": 80}]}"#).ok);
        assert!(free(native.handle) && !free(native.handle));

        let island = load(example(HostId::DecoIsland).as_bytes(), 1);
        assert!(island.ok && island.simulated && island.exec == Some("views"), "{island:?}");
        assert!(island.panel.contains(&"session"));
        let session = r#"{"env": {"session": {"state": "rest", "kind": "focus", "step": 1, "steps": 4, "started_at": 0, "ends_at": 60, "minutes": 25}}, "view": "expanded"}"#;
        let (out, mdl) = step(island.handle, session.as_bytes());
        assert!(out.ok && mdl.starts_with(b"MDL1"), "{out:?}");
        assert!(!step_json(island.handle, r#"{"events": [{"kind": "tick"}]}"#).ok, "baked views take no events");
        free(island.handle);
    }
}
