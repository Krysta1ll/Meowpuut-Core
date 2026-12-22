//! T1 `view` evaluation directly into `MDL1` (`HOSTS.md` §3.1, §4, §5.2).
//!
//! Serves both Nyadeco `deco.*` views (`deco.widget`, `deco.island`, `deco.lock`, `deco.icon`)
//! and `keyboard.theme`'s optional `view backdrop` / `view overlay` blocks.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::steps::{CountPose, Phase, StepPose};
use super::*;
use crate::ast::{Call, ExprKind, ItemKind, NameRef, SpriteDecl};
use crate::bound::cost;
use crate::check::sig::enums::{AMBIENT_BIND, AMBIENT_KIND, CAT, ICON, KEY_NAME, PHRASES, POSE};
use crate::check::sig::host::HostFn;
use crate::check::{Checked, Global};
use crate::diag::Diagnostic;
use crate::fold::{Budget, EvalStop, Folded, Machine, Site, Value};

/// How the host frames a `draw.field` place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldFrame {
    /// Behind keycaps: the place leaves the key-row gaps the keyboard draws over.
    #[default]
    Keyboard,
    /// A picture of its own (web hero, app pages): the whole box, no key rows.
    Hero,
}

/// Resolved arguments of a `draw.field(...)` host call, passed to [`ViewEnv::field_emitter`].
#[derive(Clone, Debug)]
pub struct FieldCall<'a> {
    pub scene: &'a str,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub cell: u32,
    pub passes: u32,
    pub pool: Option<&'a str>,
    pub speed: f32,
    pub tone: Option<f32>,
    pub seed: Option<f64>,
    pub clock_ms: f32,
    pub dark: bool,
    pub reduce_motion: bool,
    pub frame: FieldFrame,
}

pub type FieldEmitter = Arc<dyn Fn(&FieldCall<'_>, &mut Encoder) -> Result<(), String> + Send + Sync>;

#[derive(Clone)]
pub struct ViewEnv {
    pub box_w: f32,
    pub box_h: f32,
    /// Where the keyboard's bar lies in the box (x, y, width, height); zero for a host without one.
    pub bar: [f32; 4],
    /// The bar offers words to pick.
    pub typing: bool,
    pub dark: bool,
    pub reduce_motion: bool,
    pub low_power: bool,
    pub locale: String,
    pub hour: u8,
    pub minute: u8,
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub weekday: u8,
    pub day_of_year: u16,
    pub battery_level: f64,
    pub battery_charging: bool,
    pub session_state: String,
    pub session_step: u16,
    pub session_steps: u16,
    pub session_kind: String,
    pub session_started_at: f64,
    pub session_ends_at: f64,
    pub session_minutes: u16,
    /// Ambient / arrival clock in milliseconds (`0.0` at t=0).
    pub clock_ms: f32,
    pub kit_colors: BTreeMap<String, [f64; 4]>,
    pub kit_points: BTreeMap<String, f64>,
    pub kit_strings: BTreeMap<String, String>,
    pub field_emitter: Option<FieldEmitter>,
    pub field_frame: FieldFrame,
    /// Resolved local image slots for `asset.width`/`height` and `draw.image` (`L§9.5`).
    pub images: crate::host::ImageSlotTable,
    /// The keyboard's keys, for `view keycap`'s `thisKey.*` (C6 #2); empty outside a keyboard.
    pub keys: Vec<ViewKey>,
    /// The key `thisKey.*` reads while a `view keycap` runs.
    pub cur_key: Option<usize>,
}

/// One key as `view keycap` sees it, in the layout's points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewKey {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub row: u16,
    pub col: u16,
    /// `KeyRole` ordinal (0 character, 1 utility, 2 accent, 3 space).
    pub role: u8,
    pub dimmed: bool,
    /// It has a mark in its corner.
    pub hint: bool,
    /// Index into `KEY_NAME`.
    pub name: u8,
    /// The press balloon's head over this key, for `view popover`.
    pub head: [f32; 4],
}

impl std::fmt::Debug for ViewEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewEnv")
            .field("box_w", &self.box_w)
            .field("box_h", &self.box_h)
            .field("dark", &self.dark)
            .field("reduce_motion", &self.reduce_motion)
            .field("clock_ms", &self.clock_ms)
            .field("field_emitter", &self.field_emitter.as_ref().map(|_| "<fn>"))
            .finish()
    }
}

impl Default for ViewEnv {
    fn default() -> Self {
        let mut kit_colors = BTreeMap::new();
        kit_colors.insert("deck".into(), [0.91, 0.91, 0.94, 1.0]);
        kit_colors.insert("deck2".into(), [0.85, 0.85, 0.88, 1.0]);
        kit_colors.insert("bar".into(), [0.96, 0.95, 0.97, 1.0]);
        kit_colors.insert("ink".into(), [0.18, 0.16, 0.17, 1.0]);
        kit_colors.insert("inkSoft".into(), [0.48, 0.44, 0.45, 1.0]);
        kit_colors.insert("pill".into(), [0.67, 0.53, 0.54, 1.0]);
        kit_colors.insert("pill2".into(), [0.58, 0.43, 0.44, 1.0]);
        kit_colors.insert("pillText".into(), [1.0, 1.0, 1.0, 1.0]);
        kit_colors.insert("accent".into(), [0.57, 0.27, 0.24, 1.0]);
        kit_colors.insert("accent2".into(), [0.72, 0.58, 0.32, 1.0]);
        kit_colors.insert("key".into(), [1.0, 1.0, 1.0, 1.0]);
        kit_colors.insert("keyUtil".into(), [0.82, 0.82, 0.86, 1.0]);
        kit_colors.insert("keyText".into(), [0.0, 0.0, 0.0, 1.0]);
        kit_colors.insert("border".into(), [0.75, 0.75, 0.78, 1.0]);
        let mut kit_points = BTreeMap::new();
        kit_points.insert("radius".into(), 8.5);
        kit_points.insert("stroke".into(), 1.0);
        let mut kit_strings = BTreeMap::new();
        kit_strings.insert("material".into(), "glass".into());
        kit_strings.insert("motif".into(), "pawSeal".into());
        kit_strings.insert("font".into(), "system".into());
        Self {
            box_w: 170.0,
            box_h: 170.0,
            bar: [0.0; 4],
            typing: false,
            dark: false,
            reduce_motion: false,
            low_power: false,
            locale: "zh".into(),
            hour: 12,
            minute: 0,
            year: 2026,
            month: 12,
            day: 4,
            weekday: 5,
            day_of_year: 338,
            battery_level: 0.80,
            battery_charging: false,
            session_state: "active".into(),
            session_step: 0,
            session_steps: 1,
            session_kind: "focus".into(),
            session_started_at: 720.0,
            session_ends_at: 745.0,
            session_minutes: 25,
            clock_ms: 0.0,
            kit_colors,
            kit_points,
            kit_strings,
            field_emitter: None,
            field_frame: FieldFrame::Keyboard,
            images: crate::host::ImageSlotTable::empty(),
            keys: Vec::new(),
            cur_key: None,
        }
    }
}

impl ViewEnv {
    pub fn resolve_kit(&self, name: &str) -> Value {
        if name == "dark" {
            return Value::Bool(self.dark);
        }
        if let Some(&c) = self.kit_colors.get(name) {
            return Value::Color(c);
        }
        if let Some(&p) = self.kit_points.get(name) {
            return Value::Num(p);
        }
        if let Some(s) = self.kit_strings.get(name) {
            return Value::Str(s.clone());
        }
        Value::Num(0.0)
    }

    pub fn resolve_snapshot(&self, ns: &str, field: &str) -> Option<Value> {
        Some(match (ns, field) {
            ("box", "w") => Value::Num(f64::from(self.box_w)),
            ("box", "h") => Value::Num(f64::from(self.box_h)),
            ("box", "barX") => Value::Num(f64::from(self.bar[0])),
            ("box", "barY") => Value::Num(f64::from(self.bar[1])),
            ("box", "barW") => Value::Num(f64::from(self.bar[2])),
            ("box", "barH") => Value::Num(f64::from(self.bar[3])),
            ("box", "typing") => Value::Bool(self.typing),
            ("thisKey", name) => {
                let k = self.cur_key.and_then(|i| self.keys.get(i).map(|k| (i, k)));
                match (name, k) {
                    ("count", _) => Value::Num(self.keys.len() as f64),
                    ("dimmed", k) => Value::Bool(k.is_some_and(|(_, k)| k.dimmed)),
                    ("hint", k) => Value::Bool(k.is_some_and(|(_, k)| k.hint)),
                    ("name", None) => Value::Str(KEY_NAME[0].into()),
                    (_, None) => Value::Num(0.0),
                    ("x", Some((_, k))) => Value::Num(f64::from(k.x)),
                    ("y", Some((_, k))) => Value::Num(f64::from(k.y)),
                    ("w", Some((_, k))) => Value::Num(f64::from(k.w)),
                    ("h", Some((_, k))) => Value::Num(f64::from(k.h)),
                    ("row", Some((_, k))) => Value::Num(f64::from(k.row)),
                    ("col", Some((_, k))) => Value::Num(f64::from(k.col)),
                    ("role", Some((_, k))) => Value::Num(f64::from(k.role)),
                    ("index", Some((i, _))) => Value::Num(i as f64),
                    ("name", Some((_, k))) => Value::Str(KEY_NAME[usize::from(k.name)].into()),
                    ("headX", Some((_, k))) => Value::Num(f64::from(k.head[0])),
                    ("headY", Some((_, k))) => Value::Num(f64::from(k.head[1])),
                    ("headW", Some((_, k))) => Value::Num(f64::from(k.head[2])),
                    ("headH", Some((_, k))) => Value::Num(f64::from(k.head[3])),
                    _ => return None,
                }
            }
            ("device", "scheme") => Value::Str(if self.dark { "dark" } else { "light" }.into()),
            ("device", "reduceMotion") => Value::Bool(self.reduce_motion),
            ("device", "lowPower") => Value::Bool(self.low_power),
            ("device", "locale") => Value::Str(self.locale.clone()),
            ("clock", "hour") => Value::Num(f64::from(self.hour)),
            ("clock", "minute") => Value::Num(f64::from(self.minute)),
            ("clock", "dayFrac") => Value::Num((f64::from(self.hour) * 60.0 + f64::from(self.minute)) / 1440.0),
            ("date", "year") => Value::Num(f64::from(self.year)),
            ("date", "month") => Value::Num(f64::from(self.month)),
            ("date", "day") => Value::Num(f64::from(self.day)),
            ("date", "weekday") => Value::Num(f64::from(self.weekday)),
            ("date", "dayOfYear") => Value::Num(f64::from(self.day_of_year)),
            ("battery", "level") => Value::Num((self.battery_level * 20.0).round() / 20.0),
            ("battery", "charging") => Value::Bool(self.battery_charging),
            ("session", "state") => Value::Str(self.session_state.clone()),
            ("session", "step") => Value::Num(f64::from(self.session_step)),
            ("session", "steps") => Value::Num(f64::from(self.session_steps)),
            ("session", "kind") => Value::Str(self.session_kind.clone()),
            ("session", "startedAt") => Value::Num(self.session_started_at),
            ("session", "endsAt") => Value::Num(self.session_ends_at),
            ("session", "minutes") => Value::Num(f64::from(self.session_minutes)),
            _ => return None,
        })
    }

    pub fn resolve_phrase(&self, key: &str) -> String {
        let zh = match key {
            "ready" => "準備",
            "tapToStart" => "點一下開始",
            "tapToRetry" => "再點一下重來",
            "go" => "開始",
            "paused" => "暫停中",
            "gameOver" => "結束了",
            "win" => "過關",
            "score" => "分數",
            "best" => "最佳",
            "level" => "關卡",
            "new" => "新紀錄",
            "playAnyKey" => "隨便彈一顆",
            "drawHere" => "用手指畫畫看",
            "battery" => "電量",
            "charging" => "充電中",
            "focus" => "專注",
            "rest" => "休息",
            "done" => "完成",
            "today" => "今天",
            "cat" => "小貓",
            _ => "",
        };
        if !zh.is_empty() {
            return zh.to_string();
        }
        if PHRASES.contains(&key) { key.to_string() } else { String::new() }
    }
}

/// Open path buffer during T1 `view_eval` of a `draw.path(...) { }` block (G-08).
pub(crate) struct ActivePath {
    pub color: u32,
    pub opts: PathExOpts,
    /// `(colour, dx, dy, blur)`, and whether it falls inside.
    pub shadow: Option<((u32, f32, f32, f32), bool)>,
    pub verbs: Vec<u8>,
    pub points: Vec<(f32, f32)>,
    pub bad_first_verb: bool,
    pub capped: bool,
}

impl ActivePath {
    fn new(color: u32, opts: PathExOpts) -> Self {
        Self {
            color,
            opts,
            shadow: None,
            verbs: Vec::new(),
            points: Vec::new(),
            bad_first_verb: false,
            capped: false,
        }
    }
}

/// Evaluates a named (or unnamed when `view_name` is `None`) T1 `view` block into `enc`.
pub fn eval_view_into(
    checked: &Checked<'_>,
    folded: &Folded,
    view_name: Option<&str>,
    env: &ViewEnv,
    mut enc: Encoder,
    fuel_budget: u64,
) -> Result<(Encoder, u64), Box<Diagnostic>> {
    let view = checked.file.items.iter().find_map(|item| match &item.kind {
        ItemKind::View(v) if v.name.as_ref().map(|n| n.name.as_str()) == view_name => Some(v),
        _ => None,
    });
    let Some(view) = view else {
        return Ok((enc, 0));
    };
    if checked.profile.budgets.path_points > 0 {
        enc.set_max_path_points(checked.profile.budgets.path_points);
    }
    let budget = Budget { fuel: fuel_budget, work_bytes: crate::limits::WORK_BYTES };
    let mut m = Machine::new(checked, budget, Site::View);
    m.params = folded.params.iter().map(|(_, v)| v.clone()).collect();
    m.lets = folded.lets.iter().map(|(_, v)| Some(v.clone())).collect();
    m.view = Some((env.clone(), enc));
    let res = m.block(&view.body);
    let spent = m.meter.used;
    match res {
        Ok(_) => {
            let (_, out_enc) = m.view.take().unwrap();
            Ok((out_enc, spent))
        }
        Err(stop) => Err(Box::new(m.report(stop))),
    }
}

fn opt_num(rec: &[(String, Value)], key: &str) -> Option<f32> {
    rec.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.num().ok()).map(|n| n as f32)
}

fn opt_f64(rec: &[(String, Value)], key: &str) -> Option<f64> {
    rec.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.num().ok())
}

fn opt_bool(rec: &[(String, Value)], key: &str) -> Option<bool> {
    rec.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.boolean().ok())
}

fn opt_str<'a>(rec: &'a [(String, Value)], key: &str) -> Option<&'a str> {
    rec.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
        Value::Str(s) => Some(s.as_str()),
        _ => None,
    })
}

fn opt_color(rec: &[(String, Value)], key: &str) -> Option<u32> {
    rec.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
        Value::Color(c) => Some(pack_rgba_f64(*c)),
        _ => None,
    })
}

/// A gradient's stops from `c0`, `c1` and the options `c2..`, `t1..`: the colours up to the first one left out (at
/// most `max`), the first at 0 and the last at 1, each between at `t<i>` or evenly spaced (`i / (n - 1)`).
fn opt_stops(opts: &[(String, Value)], c0: u32, c1: u32, max: usize) -> Vec<GradStop> {
    let mut colors = vec![c0, c1];
    while colors.len() < max {
        let Some(c) = opt_color(opts, &format!("c{}", colors.len())) else { break };
        colors.push(c);
    }
    let last = colors.len() - 1;
    colors
        .into_iter()
        .enumerate()
        .map(|(i, color)| {
            let t = match i {
                0 => 0.0,
                i if i == last => 1.0,
                i => opt_num(opts, &format!("t{i}")).unwrap_or(i as f32 / last as f32),
            };
            GradStop { color, t }
        })
        .collect()
}

fn opt_vec2(rec: &[(String, Value)], key: &str) -> Option<(f32, f32)> {
    rec.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
        Value::Vec(xs) if xs.len() >= 2 => Some((xs[0] as f32, xs[1] as f32)),
        _ => None,
    })
}

fn opt_vec4(rec: &[(String, Value)], key: &str) -> Option<[f32; 4]> {
    rec.iter().find(|(k, _)| k == key).and_then(|(_, v)| match v {
        Value::Vec(xs) if xs.len() >= 4 => Some([xs[0] as f32, xs[1] as f32, xs[2] as f32, xs[3] as f32]),
        _ => None,
    })
}

fn val_image(v: &Value) -> u16 {
    match v {
        Value::Image(slot) => *slot,
        _ => u16::MAX,
    }
}

fn val_num(v: &Value) -> f32 {
    v.num().unwrap_or(0.0) as f32
}

fn resolve_scheme(v: &mut Value, dark: bool) {
    match v {
        Value::Scheme(l, d) => *v = Value::Color(if dark { *d } else { *l }),
        Value::Record(rec) => rec.iter_mut().for_each(|(_, x)| resolve_scheme(x, dark)),
        _ => {}
    }
}

/// `scheme(light, dark)` folds to a pair; a view draws one appearance, so every draw call (`draw.*` and
/// `draw.path`) picks its side of its arguments here.
fn pick_appearance<'v>(m: &Machine<'_, '_>, vals: impl IntoIterator<Item = &'v mut Value>) {
    if let Some((env, _)) = m.view.as_ref() {
        let dark = env.dark;
        vals.into_iter().for_each(|v| resolve_scheme(v, dark));
    }
}

fn val_color(v: &Value) -> u32 {
    match v {
        Value::Color(c) => pack_rgba_f64(*c),
        _ => 0,
    }
}

fn val_vec2(v: &Value) -> (f32, f32) {
    match v {
        Value::Vec(xs) if xs.len() >= 2 => (xs[0] as f32, xs[1] as f32),
        _ => (0.0, 0.0),
    }
}

fn val_str(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Text { template, args } => render_fmt(template, args),
        _ => String::new(),
    }
}

pub fn render_fmt(template: &str, args: &[f64]) -> String {
    let mut out = String::with_capacity(template.len() + args.len() * 6);
    let mut rest = template;
    let mut idx = 0usize;
    while let Some(pos) = rest.find("{}") {
        push_fmt_literal(&rest[..pos], &mut out);
        if let Some(&n) = args.get(idx) {
            let clamped = n.round().clamp(-999_999.0, 999_999.0) as i64;
            out.push_str(&clamped.to_string());
        }
        idx += 1;
        rest = &rest[pos + 2..];
    }
    push_fmt_literal(rest, &mut out);
    out
}

fn push_fmt_literal(s: &str, out: &mut String) {
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'n') {
            chars.next();
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
}

fn parse_fill_opts(rec: &[(String, Value)]) -> FillOpts {
    let outline_width = opt_num(rec, "outline").filter(|&w| w > 0.0);
    let grad_to = opt_color(rec, "to").map(|c| {
        let angle = opt_num(rec, "angle").unwrap_or(core::f32::consts::FRAC_PI_2);
        (c, angle)
    });
    let squircle = opt_bool(rec, "squircle").unwrap_or(false);
    FillOpts { outline_width, grad_to, squircle }
}

fn parse_text_opts(rec: &[(String, Value)], default_ink: u32) -> (f32, u32, u8, u8, u8) {
    let size = opt_num(rec, "size").unwrap_or(12.0);
    let color = opt_color(rec, "color").unwrap_or(default_ink);
    let align = match opt_str(rec, "align") {
        Some("center") => 1,
        Some("right") => 2,
        _ => 0,
    };
    let baseline = match opt_str(rec, "baseline") {
        Some("middle") => 1,
        Some("top") => 2,
        _ => 0,
    };
    let weight = match opt_str(rec, "weight") {
        Some("bold") => 3,
        _ => 1,
    };
    (size, color, align, baseline, weight)
}

pub(crate) fn eval_host_call(
    m: &mut Machine<'_, '_>,
    h: &'static HostFn,
    c: &Call,
) -> Result<Option<Value>, EvalStop> {
    let req_len = h.args.iter().filter(|a| !matches!(a, crate::check::sig::Arg::Opts(_))).count();
    let mut vals = Vec::with_capacity(c.args.len());
    let mut ref_id: u16 = 0;
    for (idx, arg) in c.args.iter().enumerate() {
        if let Some(crate::check::sig::Arg::RefSprite(_) | crate::check::sig::Arg::RefFn(_)) = h.args.get(idx) {
            if let ExprKind::Name(NameRef::Ident(id)) = &arg.kind {
                ref_id = match m.ch.globals.names.get(&id.name).copied() {
                    Some(Global::Sprite(i) | Global::Fn(i)) => i as u16,
                    _ => 0,
                };
            }
            vals.push(Value::Num(0.0));
        } else if idx >= req_len {
            let ExprKind::Record(entries) = &arg.kind else {
                vals.push(Value::Record(Vec::new()));
                continue;
            };
            let mut rec = Vec::with_capacity(entries.len());
            for (k, v) in entries {
                rec.push((k.name.clone(), m.expr(v)?));
            }
            vals.push(Value::Record(rec));
        } else {
            vals.push(m.expr(arg)?);
        }
    }
    pick_appearance(m, &mut vals);
    let opts: &[(String, Value)] = vals.get(req_len).and_then(|v| match v {
        Value::Record(r) => Some(r.as_slice()),
        _ => None,
    }).unwrap_or(&[]);

    let mut fuel = if h.ns.name() == "path" {
        let pts: u64 = match h.name {
            "move" | "line" => 1,
            "quad" => 2,
            "cubic" => 3,
            _ => 0,
        };
        cost::PATH_VERB.saturating_add(cost::DRAW_POINT.saturating_mul(pts))
    } else if h.ns.name() == "draw" {
        cost::DRAW_CALL
    } else {
        cost::HOST_CALL
    };
    if matches!(h.name, "text" | "a11y" | "textWidth" | "textMetrics" | "glyphRun" | "pixelText") {
        let g = vals.first().map_or(0, |v| val_str(v).chars().count() as u64);
        fuel = fuel.saturating_add(cost::DRAW_GLYPH.saturating_mul(g));
    } else if h.name == "textBox" {
        let g = vals.first().map_or(0, |v| val_str(v).chars().count() as u64);
        fuel = fuel.saturating_add(cost::DRAW_TEXT_BOX_GLYPH.saturating_mul(g));
    } else if h.name == "number" {
        fuel = fuel.saturating_add(cost::DRAW_GLYPH.saturating_mul(6));
    } else if h.name == "poly" {
        let n = vals.first().map_or(0, |v| match v { Value::Array(xs) => xs.len() as u64, _ => 0 });
        fuel = fuel.saturating_add(cost::DRAW_POINT.saturating_mul(n));
    }
    m.charge(fuel, c.span)?;

    if h.ns.name() == "path" {
        let view_rem = m.view.as_ref().map_or(0, |(_, enc)| enc.path_points_remaining());
        if let Some(p) = m.path_buf.as_mut() {
            let (verb, pts): (u8, &[(f32, f32)]) = match h.name {
                "move" => (PATH_VERB_MOVE, &[(val_num(&vals[0]), val_num(&vals[1]))]),
                "line" => (PATH_VERB_LINE, &[(val_num(&vals[0]), val_num(&vals[1]))]),
                "quad" => (
                    PATH_VERB_QUAD,
                    &[(val_num(&vals[0]), val_num(&vals[1])), (val_num(&vals[2]), val_num(&vals[3]))],
                ),
                "cubic" => (
                    PATH_VERB_CUBIC,
                    &[
                        (val_num(&vals[0]), val_num(&vals[1])),
                        (val_num(&vals[2]), val_num(&vals[3])),
                        (val_num(&vals[4]), val_num(&vals[5])),
                    ],
                ),
                _ => (PATH_VERB_CLOSE, &[]),
            };
            if !p.bad_first_verb && !p.capped {
                if p.verbs.is_empty() && verb != PATH_VERB_MOVE {
                    p.bad_first_verb = true;
                } else {
                    let max_pts = crate::limits::PATH_POINTS.min(view_rem);
                    if p.verbs.len() >= crate::limits::PATH_VERBS || p.points.len() + pts.len() > max_pts {
                        p.capped = true;
                    } else {
                        p.verbs.push(verb);
                        p.points.extend_from_slice(pts);
                    }
                }
            }
        }
        return Ok(None);
    }

    let text_box_max_size = if m.ch.profile.caps.contains(crate::host::Cap::Text) {
        crate::text::TEXT_BOX_SIZE_MAX_TEXT_HOST
    } else {
        crate::text::TEXT_BOX_SIZE_MAX_CANVAS
    };
    // The keyboard theme's hosts carry no sprite table (the extension runs no Mew front end), so its sprites go
    // into the list as their own pixels, each palette entry resolved here in this appearance.
    let ch = m.ch;
    let sprite = match (h.ns.name(), h.name, ch.host) {
        ("draw", "sprite", crate::host::HostId::KeyboardTheme) => match ch.globals.sprites.get(usize::from(ref_id)) {
            Some(&decl) => {
                let mut inks = Vec::with_capacity(decl.palette.len());
                for e in &decl.palette {
                    let mut ink = m.expr(e)?;
                    pick_appearance(m, std::iter::once(&mut ink));
                    inks.push(val_color(&ink));
                }
                Some((decl, inks))
            }
            None => None,
        },
        _ => None,
    };
    let Some((env, enc)) = m.view.as_mut() else {
        return Ok(None);
    };
    let default_ink = env.kit_colors.get("ink").copied().map_or(0x2E282BFF, pack_rgba_f64);
    let default_family = env
        .kit_strings
        .get("font")
        .and_then(|name| crate::host::kit::KIT_FONTS.iter().position(|f| f == name))
        .unwrap_or(0) as u8;
    let is_dark = env.dark;
    match (h.ns.name(), h.name) {
        ("clock", "at") => {
            let hr = val_num(&vals[0]).clamp(0.0, 23.0);
            let mn = val_num(&vals[1]).clamp(0.0, 59.0);
            return Ok(Some(Value::Num(f64::from(hr * 3600.0 + mn * 60.0))));
        }
        ("date", "span") => {
            let at = |i: usize| days_since_1970(val_num(&vals[i]) as i32, val_num(&vals[i + 1]) as i32, val_num(&vals[i + 2]) as i32);
            let now = f64::from(days_since_1970(i32::from(env.year), i32::from(env.month), i32::from(env.day))) + f64::from(u32::from(env.hour) * 60 + u32::from(env.minute)) / 1440.0;
            let (from, to) = (f64::from(at(0)), f64::from(at(3)));
            return Ok(Some(Value::Num(((now - from) / (to - from).max(1.0)).clamp(0.0, 1.0))));
        }
        ("draw", "textWidth") => {
            let w = text_width(&val_str(&vals[0]), val_num(&vals[1]));
            return Ok(Some(Value::Num(f64::from(w))));
        }
        ("asset", "width") => {
            let slot = val_image(&vals[0]);
            return Ok(Some(Value::Num(f64::from(env.images.width_px(slot)))));
        }
        ("asset", "height") => {
            let slot = val_image(&vals[0]);
            return Ok(Some(Value::Num(f64::from(env.images.height_px(slot)))));
        }
        ("draw", "image") => {
            let slot = val_image(&vals[0]);
            let (x, y, w, h) = (val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), val_num(&vals[4]));
            let fit = opt_str(opts, "fit").and_then(ImageFit::from_name).unwrap_or(ImageFit::Fill);
            let sampling = opt_str(opts, "sampling").and_then(ImageSampling::from_name).unwrap_or(ImageSampling::Linear);
            let src_uv = opt_vec4(opts, "src").unwrap_or([0.0, 0.0, 1.0, 1.0]);
            let alpha = opt_num(opts, "alpha").unwrap_or(1.0);
            let radius = opt_num(opts, "radius").unwrap_or(0.0);
            match env.images.get(slot) {
                Some(entry) if entry.present => {
                    if enc.image_def(entry.slot, entry.width_px, entry.height_px, entry.sha256) {
                        enc.image(entry.slot, fit, sampling, x, y, w, h, src_uv, alpha, radius);
                    }
                }
                _ => {
                    enc.image_placeholder(x, y, w, h, alpha, radius);
                }
            }
        }
        ("draw", "textMetrics") => {
            let text = val_str(&vals[0]);
            let w = val_num(&vals[1]);
            let size = opt_num(opts, "size").unwrap_or(crate::text::DEFAULT_TEXT_BOX_SIZE);
            let line_h = opt_num(opts, "lineHeight").unwrap_or(crate::text::DEFAULT_LINE_HEIGHT);
            let metrics = crate::text::measure_text(&text, w, size, line_h, text_box_max_size);
            return Ok(Some(Value::Vec(vec![
                f64::from(metrics.max_line_width),
                f64::from(metrics.line_count),
                f64::from(metrics.total_height),
            ])));
        }
        ("draw", "textBox") => {
            let text = val_str(&vals[0]);
            let (x, y, w, h_box) = (val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), val_num(&vals[4]));
            let size = opt_num(opts, "size").unwrap_or(crate::text::DEFAULT_TEXT_BOX_SIZE);
            let line_height = opt_num(opts, "lineHeight").unwrap_or(crate::text::DEFAULT_LINE_HEIGHT);
            let color = opt_color(opts, "color").unwrap_or(default_ink);
            let weight = match opt_str(opts, "weight") {
                Some("bold") => 3,
                _ => 1,
            };
            let align = match opt_str(opts, "align") {
                Some("center") => 1,
                Some("right") => 2,
                Some("justify") => 3,
                _ => 0,
            };
            let valign = match opt_str(opts, "valign") {
                Some("middle") => 1,
                Some("bottom") => 2,
                _ => 0,
            };
            let overflow = match opt_str(opts, "overflow") {
                Some("ellipsis") => crate::text::Overflow::Ellipsis,
                _ => crate::text::Overflow::Clip,
            };
            let max_lines = opt_num(opts, "maxLines")
                .map_or(crate::limits::TEXT_BOX_LINES as u8, |n| {
                    n.round().clamp(1.0, crate::limits::TEXT_BOX_LINES as f32) as u8
                });
            let mut spans = Vec::new();
            // The checker bounds `spans` to <= 8 record literals with `from`/`to` (CANVAS.md §8.10).
            if let Some((_, Value::Array(items))) = opts.iter().find(|(k, _)| k == "spans") {
                for item in items {
                    let Value::Record(rec) = item else {
                        unreachable!("checker admitted a non-record `spans` entry: {item:?}");
                    };
                    let required = |key: &str| {
                        opt_num(rec, key).unwrap_or_else(|| unreachable!("checker admitted a span without `{key}`"))
                    };
                    let from = required("from").max(0.0).floor() as usize;
                    let to = required("to").max(0.0).floor() as usize;
                    let sc = opt_color(rec, "color").unwrap_or(color);
                    let sw = match opt_str(rec, "weight") {
                        Some("bold") => 3,
                        Some(_) => 1,
                        None => weight,
                    };
                    let style = u8::from(opt_bool(rec, "italic").unwrap_or(false))
                        | (u8::from(opt_bool(rec, "underline").unwrap_or(false)) << 1)
                        | (u8::from(opt_bool(rec, "strike").unwrap_or(false)) << 2);
                    spans.push(crate::text::InputSpan { from, to, color: sc, weight: sw, style });
                }
            }
            enc.text_box(
                &text,
                x,
                y,
                w,
                h_box,
                TextBoxOpts {
                    size,
                    line_height,
                    color,
                    align,
                    valign,
                    weight,
                    family: default_family,
                    overflow,
                    max_lines,
                    max_size: text_box_max_size,
                    spans: &spans,
                },
            );
        }
        ("draw", "clear") => { enc.clear(val_color(&vals[0])); }
        ("draw", "rect") => {
            enc.rect(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), val_color(&vals[4]), parse_fill_opts(opts));
        }
        ("draw", "rrect") => {
            enc.rrect(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), val_num(&vals[4]), val_color(&vals[5]), parse_fill_opts(opts));
        }
        ("draw", "circle") => {
            enc.circle(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_color(&vals[3]), parse_fill_opts(opts));
        }
        ("draw", "ellipse") => {
            enc.ellipse(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), val_color(&vals[4]), parse_fill_opts(opts));
        }
        ("draw", "tri") => {
            let pts = [(val_num(&vals[0]), val_num(&vals[1])), (val_num(&vals[2]), val_num(&vals[3])), (val_num(&vals[4]), val_num(&vals[5]))];
            enc.tri(pts, val_color(&vals[6]), parse_fill_opts(opts));
        }
        ("draw", "poly") => {
            if let Value::Array(items) = &vals[0] {
                let pts: Vec<(f32, f32)> = items.iter().map(val_vec2).collect();
                enc.poly(&pts, val_color(&vals[1]), parse_fill_opts(opts));
            }
        }
        ("draw", "line") => {
            let w = opt_num(opts, "width").unwrap_or(1.0);
            enc.line(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), w, val_color(&vals[4]));
        }
        ("draw", "arc") => {
            let w = opt_num(opts, "width").unwrap_or(1.0);
            enc.arc(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), val_num(&vals[4]), w, val_color(&vals[5]));
        }
        ("draw", "bezier") => {
            let (p0, c1, p1) = (val_vec2(&vals[0]), val_vec2(&vals[1]), val_vec2(&vals[2]));
            let sw = opt_num(opts, "width").unwrap_or(0.0);
            if let Some(c2) = opt_vec2(opts, "c2") {
                enc.path_bezier(val_color(&vals[3]), sw, false, &[0, 3], &[p0, c1, c2, p1]);
            } else {
                enc.path_bezier(val_color(&vals[3]), sw, false, &[0, 2], &[p0, c1, p1]);
            }
        }
        ("draw", "linearGrad") => {
            let (x, y, w, h) = (val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]));
            let (c0, c1) = (val_color(&vals[4]), val_color(&vals[5]));
            let ang = opt_num(opts, "angle").unwrap_or(core::f32::consts::FRAC_PI_2);
            let shape = opt_str(opts, "shape").and_then(ShapeKind::from_name).unwrap_or(ShapeKind::RRect);
            let r = opt_num(opts, "r").unwrap_or(0.0);
            let sw = opt_num(opts, "outline").unwrap_or(0.0);
            // The angle is geometric on screen, whatever the box's shape; the axis spans the box's extent along it,
            // so the first and last stops reach the far corners (the palette's CSS axis, `css_gradient_axis`).
            let (sin, cos) = ang.sin_cos();
            let half = 0.5 * (cos.abs() * w + sin.abs() * h);
            let (dx, dy) = (cos * half, sin * half);
            let (cx, cy) = (x + w * 0.5, y + h * 0.5);
            let stops = opt_stops(opts, c0, c1, 8);
            enc.grad_linear(x, y, w, h, r, (cx - dx, cy - dy), (cx + dx, cy + dy), shape, sw, &stops);
        }
        ("draw", "radialGrad") => {
            let (cx, cy, rx, ry) = (val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]));
            let x = opt_num(opts, "x").unwrap_or(cx - rx);
            let y = opt_num(opts, "y").unwrap_or(cy - ry);
            let w = opt_num(opts, "w").unwrap_or(rx * 2.0);
            let h = opt_num(opts, "h").unwrap_or(ry * 2.0);
            let shape = opt_str(opts, "shape").and_then(ShapeKind::from_name).unwrap_or(ShapeKind::RRect);
            let r = opt_num(opts, "r").unwrap_or(rx.min(ry));
            let stops = opt_stops(opts, val_color(&vals[4]), val_color(&vals[5]), 6);
            enc.grad_radial(x, y, w, h, r, (cx, cy), (rx, ry), shape, &stops);
        }
        ("draw", "silhouette") => {
            let shape = ShapeKind::from_name(&val_str(&vals[4])).unwrap_or(ShapeKind::RRect);
            let r = opt_num(opts, "r").unwrap_or(0.0);
            let sw = opt_num(opts, "outline").unwrap_or(0.0);
            let mode = if sw <= 0.0 { 0 } else if opt_bool(opts, "inset").unwrap_or(false) { 2 } else { 1 };
            enc.silhouette(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), r, val_color(&vals[5]), sw, opt_num(opts, "dash").unwrap_or(0.0), opt_num(opts, "gap").unwrap_or(0.0), shape, mode);
        }
        ("draw", "shadow") => {
            let shape = opt_str(opts, "shape").and_then(ShapeKind::from_name).unwrap_or(ShapeKind::Squircle);
            let r = opt_num(opts, "r").unwrap_or(8.0);
            let part = if opt_bool(opts, "inside").unwrap_or(false) { SHADOW_INSIDE } else { u8::from(opt_bool(opts, "cutout").unwrap_or(false)) };
            enc.shadow(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), r, opt_num(opts, "dx").unwrap_or(0.0), opt_num(opts, "dy").unwrap_or(1.0), opt_num(opts, "blur").unwrap_or(0.0), val_color(&vals[4]), shape, part);
        }
        ("draw", "backdrop") => {
            let mat = MaterialKind::from_name(&val_str(&vals[4])).unwrap_or(MaterialKind::Glass);
            let shape = opt_str(opts, "shape").and_then(ShapeKind::from_name).unwrap_or(ShapeKind::Squircle);
            let r = opt_num(opts, "r").unwrap_or(0.0);
            let blur = opt_num(opts, "blur").unwrap_or(16.0).clamp(0.0, 64.0) as u8;
            let flags = (if opt_bool(opts, "vivid").unwrap_or(false) { 2 } else { 1 }) | if is_dark { 4 } else { 0 };
            enc.material_backdrop(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), r, val_color(&vals[5]), mat, shape, blur, flags);
        }
        ("draw", "text") => {
            let (sz, col, al, bl, wt) = parse_text_opts(opts, default_ink);
            enc.text(&val_str(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), sz, col, al, bl, wt, 0, false);
        }
        ("draw", "number") => {
            let n = val_num(&vals[0]).round().clamp(-999_999.0, 999_999.0) as i64;
            let (sz, col, al, bl, wt) = parse_text_opts(opts, default_ink);
            enc.text(&n.to_string(), val_num(&vals[1]), val_num(&vals[2]), sz, col, al, bl, wt, 0, false);
        }
        ("draw", "glyphRun") => {
            let s = val_str(&vals[0]);
            let (mut x, y) = (val_num(&vals[1]), val_num(&vals[2]));
            let sz = opt_num(opts, "size").unwrap_or(12.0);
            let ink = opt_color(opts, "color").unwrap_or(default_ink);
            let halo = opt_color(opts, "halo").unwrap_or(0);
            let pixel = opt_bool(opts, "pixel").unwrap_or(false);
            let wt = if opt_str(opts, "weight") == Some("bold") { 3 } else { 1 };
            let mut glyphs = Vec::with_capacity(s.chars().count());
            for ch in s.chars() {
                glyphs.push((ch as u32, x, y));
                x += char_em_width(ch) * sz;
            }
            enc.glyph_run(sz, ink, halo, u8::from(pixel), if pixel { 4 } else { 0 }, wt, u8::from(halo != 0), false, if halo != 0 { 1.0 } else { 0.0 }, &glyphs);
        }
        ("draw", "pixelText") => {
            let s = val_str(&vals[0]);
            let sc = opt_num(opts, "scale").unwrap_or(1.0).clamp(1.0, 8.0);
            let ink = val_color(&vals[3]);
            let halo = opt_color(opts, "halo").unwrap_or(0);
            let mut x = val_num(&vals[1]);
            let y = val_num(&vals[2]);
            let mut glyphs = Vec::with_capacity(s.chars().count());
            for ch in s.chars() {
                glyphs.push((ch as u32, x, y));
                x += char_em_width(ch) * 12.0 * sc;
            }
            enc.glyph_run(12.0 * sc, ink, halo, 1, 4, 1, u8::from(halo != 0), false, if halo != 0 { 1.0 } else { 0.0 }, &glyphs);
        }
        ("draw", "sprite") => {
            let sc = opt_num(opts, "scale").unwrap_or(1.0);
            let rot = opt_num(opts, "rot").unwrap_or(0.0);
            let flip = opt_bool(opts, "flipX").unwrap_or(false);
            match &sprite {
                Some((decl, inks)) => sprite_pixels(enc, decl, inks, (val_num(&vals[1]), val_num(&vals[2])), sc, rot, flip),
                None => {
                    enc.sprite(ref_id, u16::from(flip), val_num(&vals[1]), val_num(&vals[2]), sc, rot);
                }
            }
        }
        ("draw", "cat") => {
            let who = CAT.iter().position(|&k| k == val_str(&vals[0])).unwrap_or(0) as u8;
            let pose = POSE.iter().position(|&k| k == val_str(&vals[1])).unwrap_or(0) as u8;
            let rot = opt_num(opts, "rot").unwrap_or(0.0);
            let flip = u16::from(opt_bool(opts, "flipX").unwrap_or(false));
            enc.cat(who, pose, flip, val_num(&vals[2]), val_num(&vals[3]), val_num(&vals[4]), rot);
        }
        ("draw", "icon") => {
            let icon = ICON.iter().position(|&k| k == val_str(&vals[0])).unwrap_or(0) as u16;
            enc.icon(icon, 0, val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), val_color(&vals[4]));
        }
        ("draw", "shade") => {
            enc.shade(ref_id, val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]));
        }
        ("draw", "shadeShape") => {
            let shape = opt_str(opts, "shape").and_then(ShapeKind::from_name).unwrap_or(ShapeKind::Squircle);
            let r = opt_num(opts, "r").unwrap_or(0.0);
            let tint = opt_color(opts, "tint").unwrap_or(0xFFFFFFFF);
            enc.shade_rect(ref_id, shape, false, val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), r, [0.0, 0.0, 1.0, 1.0], tint);
        }
        ("draw", "field") => {
            if let Some(emit) = env.field_emitter.clone() {
                let scene = val_str(&vals[0]);
                let call = FieldCall {
                    scene: &scene,
                    x: val_num(&vals[1]),
                    y: val_num(&vals[2]),
                    w: val_num(&vals[3]),
                    h: val_num(&vals[4]),
                    cell: opt_num(opts, "cell").map_or(6, |v| v.round().clamp(4.0, 48.0) as u32),
                    passes: opt_num(opts, "passes").map_or(1, |v| v.round().clamp(1.0, 8.0) as u32),
                    pool: opt_str(opts, "pool"),
                    speed: opt_num(opts, "speed").unwrap_or(1.0),
                    tone: opt_num(opts, "tone"),
                    seed: opt_f64(opts, "seed"),
                    clock_ms: env.clock_ms,
                    dark: env.dark,
                    reduce_motion: env.reduce_motion,
                    frame: env.field_frame,
                };
                if let Err(msg) = emit(&call, enc) {
                    return Err(EvalStop::Diag(Box::new(Diagnostic::new(crate::diag::Code::EBud004, c.span, msg))));
                }
            }
        }
        ("draw", "push") => { enc.push(); }
        ("draw", "pop") => { enc.pop(); }
        ("draw", "translate") => { enc.translate(val_num(&vals[0]), val_num(&vals[1])); }
        ("draw", "rotate") => { enc.rotate(val_num(&vals[0])); }
        ("draw", "scale") => { enc.scale(val_num(&vals[0]), val_num(&vals[1])); }
        ("draw", "alpha") => { enc.alpha(val_num(&vals[0])); }
        ("draw", "clip") => { enc.clip(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3])); }
        ("draw", "clipRound") => {
            let (x, y, w, h) = (val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]));
            clip_rounded(enc, [x, y, w, h], val_num(&vals[4]).clamp(0.0, 0.5 * w.min(h).max(0.0)));
        }
        ("draw", "follow") => {
            let pivot = opt_vec2(opts, "pivot").unwrap_or((0.0, 0.0));
            let what = val_str(&vals[0]);
            let at = |name: &str| opt_vec2(opts, name).unwrap_or((0.0, StepPose::ON));
            if let Some(phase) = Phase::from_name(&what) {
                if let Some(key) = env.cur_key {
                    let pair = |name: &str, rest| opt_vec2(opts, name).unwrap_or(rest);
                    enc.pose(&Pose::Step(StepPose { key: key as u16, phase, at: at("at"), shift: pair("shift", (0.0, 0.0)), alpha: pair("alpha", (1.0, 1.0)) }));
                }
                return Ok(None);
            }
            if what == "count" {
                let whole = |name: &str, rest: f32| opt_num(opts, name).unwrap_or(rest).round().max(0.0);
                let mask = (whole("mask", 0.0) as u32) | opt_num(opts, "state").map_or(0, |s| 1u32.checked_shl(s as u32).unwrap_or(0));
                enc.pose(&Pose::Count(CountPose { add: whole("add", 0.0) as u16, div: whole("div", 1.0) as u16, turn: whole("turns", 1.0) as u16, mask, since: at("at") }));
                return Ok(None);
            }
            match (Driver::named(&what), env.cur_key) {
                (Some(driver), key) if key.is_some() || matches!(driver, Driver::Typing | Driver::Near) => {
                    let key = if driver == Driver::Typing { u16::from(env.typing) } else { key.map_or(u16::MAX, |k| k as u16) };
                    let mut l = LayerPose::new(key, driver, pivot);
                    for (name, to) in [("alpha", &mut l.alpha), ("from", &mut l.from), ("to", &mut l.to), ("over", &mut l.over), ("shift", &mut l.shift), ("finger", &mut l.finger), ("turn", &mut l.turn), ("hinge", &mut l.hinge)] {
                        *to = opt_vec2(opts, name).unwrap_or(*to);
                    }
                    for (name, to) in [("delay", &mut l.delay), ("enter", &mut l.enter), ("leave", &mut l.leave), ("flip", &mut l.flip)] {
                        *to = opt_num(opts, name).unwrap_or(*to);
                    }
                    if driver == Driver::Near {
                        l.finger = (0.0, opt_num(opts, "reach").unwrap_or(130.0));
                    }
                    enc.pose(&Pose::Layer(l));
                }
                (Some(_), _) => {}
                (None, _) if what == "picks" => {
                    let pair = |name: &str| opt_vec2(opts, name).unwrap_or((0.0, 0.0));
                    let nth = opt_num(opts, "state").map_or(1, |n| (n as u8).min(PILE_MAX as u8));
                    let (delay, enter) = (opt_num(opts, "delay").unwrap_or(0.0), opt_num(opts, "enter").unwrap_or(260.0));
                    enc.pose(&Pose::Pile(PilePose { nth, pivot, shift: pair("shift"), turn: pair("turn"), delay, enter }));
                }
                (None, _) if what != "part" => {
                    let num = |name: &str, or: f32| opt_num(opts, name).unwrap_or(or);
                    let rope = num("rope", 0.0) as u8;
                    let pull = opt_vec2(opts, "tight").map_or((PartPose::NONE, 0), |(rig, channel)| (rig as u8, channel as u8));
                    enc.pose(&if what == "knot" {
                        Pose::Knot(KnotPose { rope, end: num("end", 0.0) as u8, at: pivot })
                    } else {
                        let (piece, of) = (num("piece", 0.0) as u8, num("of", 1.0) as u8);
                        Pose::Strand(StrandPose { rope, piece, of, slack: num("slack", 1.0), floor: num("floor", 1e6), weight: num("weight", StrandPose::WEIGHT), swing: num("swing", StrandPose::SWING), pull })
                    });
                }
                (None, _) => {
                    let channel = |name: &str| opt_vec2(opts, name).map_or((PartPose::NONE, 0.0), |(c, by)| (c as u8, by));
                    let ((turn, turn_by), (rise, rise_by), (swell, swell_by)) = (channel("turn"), channel("rise"), channel("swell"));
                    let state = opt_num(opts, "state").map_or(PartPose::NONE, |s| s as u8);
                    let rig = opt_num(opts, "puppet").map_or(0, |r| r as u8);
                    let within = opt_vec2(opts, "within").map_or((PartPose::NONE, 0.0, 0.0), |(from, until)| (opt_num(opts, "by").map_or(0, |c| c as u8), from, until));
                    let (slide, widen) = (channel("slide"), channel("widen"));
                    enc.pose(&Pose::Part(PartPose { turn, rise, swell, state, turn_by, rise_by, swell_by, slide, widen, within, ..PartPose::new(rig, pivot) }));
                }
            }
        }
        ("draw", "legend") => {
            if env.cur_key.is_some() {
                enc.text(LEGEND_MARK, val_num(&vals[0]), val_num(&vals[1]), 12.0, val_color(&vals[2]), 1, 1, 1, 0, false);
            }
        }
        ("draw", "blend") => {
            if let Some(bm) = BlendMode::from_name(&val_str(&vals[0])) {
                enc.blend_mode(bm);
            }
        }
        ("draw", "ambient") => {
            let kind = AMBIENT_KIND.iter().position(|k| *k == val_str(&vals[0])).map_or(0, |i| i as u8 + 1);
            let bind = opt_str(opts, "bind").and_then(|b| AMBIENT_BIND.iter().position(|k| *k == b)).map_or(0, |i| i as u8);
            let (vw, vh) = enc.view_size();
            let pivot = (opt_num(opts, "px").unwrap_or(vw * 0.5), opt_num(opts, "py").unwrap_or(vh * 0.5));
            enc.anim_ambient(kind, bind, [pivot.0, pivot.1, opt_num(opts, "speed").unwrap_or(1.0), opt_num(opts, "amp").unwrap_or(1.0), opt_num(opts, "phase").unwrap_or(0.0), opt_num(opts, "react").unwrap_or(0.0)]);
        }
        ("draw", "clock") => {
            let (sz, col, al, bl, wt) = parse_text_opts(opts, default_ink);
            let fmt = match opt_str(opts, "format") {
                Some("h") => 1, Some("m") => 2, Some("weekday") => 3, Some("monthDay") => 4, _ => 0,
            };
            enc.live_clock(val_num(&vals[0]), val_num(&vals[1]), sz, col, fmt, al, wt, bl);
        }
        ("draw", "timer") => {
            let (sz, col, al, _, wt) = parse_text_opts(opts, default_ink);
            let until = opt_f64(opts, "until").unwrap_or(0.0);
            enc.live_timer(val_num(&vals[0]), val_num(&vals[1]), sz, col, until, al, wt);
        }
        ("draw", "progress") => {
            let from = opt_f64(opts, "from").unwrap_or(0.0);
            let until = opt_f64(opts, "until").unwrap_or(1.0);
            enc.live_progress(val_num(&vals[0]), val_num(&vals[1]), val_num(&vals[2]), val_num(&vals[3]), val_color(&vals[4]), from, until);
        }
        ("draw", "a11y") => {
            let val = opt_num(opts, "value").map(|v| v.round() as i32);
            enc.a11y(&val_str(&vals[0]), val);
        }
        _ => {}
    }
    Ok(None)
}

/// Days from 1970-01-01 in the Gregorian calendar (Howard Hinnant's `days_from_civil`).
pub fn days_since_1970(year: i32, month: i32, day: i32) -> i32 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// `CLIP_PATH` of a rounded rectangle.
fn clip_rounded(enc: &mut Encoder, [x, y, w, h]: [f32; 4], r: f32) -> bool {
    // A quarter circle as one cubic.
    let k = r * (1.0 - 0.552_284_8);
    let (x1, y1) = (x + w, y + h);
    let (m, l, c, z) = (PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_CUBIC, PATH_VERB_CLOSE);
    enc.clip_path(
        PATH_FILL_NONZERO,
        &[m, l, c, l, c, l, c, l, c, z],
        &[
            (x + r, y), (x1 - r, y), (x1 - k, y), (x1, y + k), (x1, y + r), (x1, y1 - r), (x1, y1 - k), (x1 - k, y1), (x1 - r, y1),
            (x + r, y1), (x + k, y1), (x, y1 - k), (x, y1 - r), (x, y + r), (x, y + k), (x + k, y), (x + r, y),
        ],
    )
}

/// A sprite drawn as its own pixels: one `PIXEL_BITS` mask per palette entry, 1 pt cells centred on `centre`, under
/// the sprite's scale, turn and flip — the picture a host with a sprite table draws for `SPRITE` (nearest-neighbour,
/// turned about its centre, mirrored in its own frame).
fn sprite_pixels(enc: &mut Encoder, decl: &SpriteDecl, inks: &[u32], centre: (f32, f32), scale: f32, rot: f32, flip: bool) {
    let (w, h) = (usize::from(decl.size.node.w), usize::from(decl.size.node.h));
    if !enc.push() {
        return;
    }
    // `scale` keeps to positive factors; the flip is the mirror matrix itself, at the same 1/64..64 bounds.
    let s = scale.clamp(1.0 / 64.0, 64.0);
    if enc.translate(centre.0, centre.1) && enc.rotate(rot) && enc.xform([if flip { -s } else { s }, 0.0, 0.0, s, 0.0, 0.0]) {
        for (i, &ink) in inks.iter().enumerate() {
            let want = i + 1;
            let mut bits = vec![0u8; (w * h).div_ceil(8)];
            let mut any = false;
            for (y, row) in decl.rows.iter().enumerate().take(h) {
                for (x, &cell) in row.cells.iter().enumerate().take(w) {
                    if usize::from(cell) == want {
                        let at = y * w + x;
                        bits[at / 8] |= 0x80 >> (at % 8);
                        any = true;
                    }
                }
            }
            if any {
                // Sides are at most 16 (`E-SPR-001`), inside PIXEL_BITS's 64.
                enc.pixel_bits(-(w as f32) * 0.5, -(h as f32) * 0.5, 1.0, ink, 0, w as u8, h as u8, 0, 0, &bits);
            }
        }
    }
    enc.pop();
}

pub(crate) fn eval_draw_path(
    m: &mut Machine<'_, '_>,
    c: &Call,
    body: &crate::ast::Block,
) -> Result<crate::fold::Flow, EvalStop> {
    let mut color = m.expr(&c.args[0])?;
    let mut rec = Vec::new();
    if let Some(arg) = c.args.get(1) {
        if let ExprKind::Record(entries) = &arg.kind {
            for (k, v) in entries {
                rec.push((k.name.clone(), m.expr(v)?));
            }
        }
    }
    pick_appearance(m, std::iter::once(&mut color).chain(rec.iter_mut().map(|(_, v)| v)));
    let color = val_color(&color);
    let opts = PathExOpts {
        stroke_width: opt_num(&rec, "width").unwrap_or(0.0),
        fill_rule: match opt_str(&rec, "fill") {
            Some("evenodd") => PATH_FILL_EVENODD,
            _ => PATH_FILL_NONZERO,
        },
        cap: match opt_str(&rec, "cap") {
            Some("round") => PATH_CAP_ROUND,
            Some("square") => PATH_CAP_SQUARE,
            _ => PATH_CAP_BUTT,
        },
        join: match opt_str(&rec, "join") {
            Some("round") => PATH_JOIN_ROUND,
            Some("bevel") => PATH_JOIN_BEVEL,
            _ => PATH_JOIN_MITER,
        },
        miter_limit: opt_num(&rec, "miter").unwrap_or(4.0),
        dash: opt_vec2(&rec, "dash").unwrap_or((0.0, 0.0)),
        grad_to: opt_color(&rec, "to").map(|to| (to, opt_num(&rec, "angle").unwrap_or(0.0))),
    };
    m.charge(cost::DRAW_CALL, c.span)?;
    let num = |key: &str| opt_num(&rec, key).unwrap_or(0.0);
    let shadow = opt_color(&rec, "shadow").map(|c| ((c, num("dx"), num("dy"), num("blur")), opt_bool(&rec, "inside").unwrap_or(false)));
    let prev = m.path_buf.replace(ActivePath { shadow, ..ActivePath::new(color, opts) });
    let res = m.block(body);
    let finished = std::mem::replace(&mut m.path_buf, prev);
    if let (Some(p), Some((_, enc))) = (finished, m.view.as_mut()) {
        if p.bad_first_verb {
            enc.r_drw_001 = enc.r_drw_001.saturating_add(1);
        } else {
            if p.capped {
                enc.cut_paths = enc.cut_paths.saturating_add(1);
            }
            if opt_bool(&rec, "clip").unwrap_or(false) {
                enc.clip_path(p.opts.fill_rule, &p.verbs, &p.points);
            } else if !p.verbs.is_empty() {
                if let Some((shadow, inside)) = p.shadow {
                    enc.path_shadow(&p.verbs, &p.points, shadow, inside);
                }
                enc.path_ex(p.color, p.opts, &p.verbs, &p.points);
            }
        }
    }
    res
}
