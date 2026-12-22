//! The visual studio's JSON surface (S0, CORE_API C16): one JSON request,
//! one JSON answer, so the website's studio (`mew.wasm`) and the apps (C and
//! JNI entries of `meowpuut-ffi`) run the same edit, part and diagnostic
//! code. Stateless: `{"op": "apply" | "parts" | "source_map" | "parts_at" |
//! "diagnose" | "changed" | "schema" | "layout_check" | "replay" | "arrange" | "pick" | "matrix" | "cost" |
//! "feel" | "parse_theme" | "rebind_theme" | "shader_speed_max" | "layout_unhonoured" | "share_source" |
//! "received_source" | "import_slot", …}` through
//! [`dispatch`]. A draft with undo/redo and a last-good source is a
//! [`StudioSession`], whose requests ([`StudioSession::request`]) add `set_source`,
//! `undo`, `redo`, `source` and take the draft's own text.
//! No language logic lives here; every op calls `meowpuut_script::studio`.

mod kdl_ops;
mod session;

pub use session::StudioSession;

use meowpuut_script::ast::BlockName;
use meowpuut_script::span::Span;
use meowpuut_script::studio::catalog::{self, Control, Status};
use meowpuut_script::studio::layout_check::{self, BoxRole, KeyBox, Level, Thresholds, ViewSize};
use meowpuut_script::studio::{self, CanvasNode, Edit, EditError, Fixed, Half, KeySel, Scheme, SpanKind};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum SchemeIn {
    Light,
    Dark,
    Both,
}

#[derive(Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
enum SelIn {
    Row { n: u8 },
    Half { side: String },
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum EditIn {
    Role { scheme: SchemeIn, role: String, color: String },
    Keycap { prop: String, value: String },
    KeyProp { sel: SelIn, prop: String, value: String },
    DropPlace { row: u8, col: u8 },
    Line { block: String, key: String, prop: Option<String>, value: String },
    OpenParam { start: u32, end: u32, name: String, lo: f64, hi: f64 },
    SetParam { name: String, value: String },
    MoveViewNode { span_start: usize, span_end: usize, nx: f64, ny: f64, scale: Option<f64> },
}

pub(crate) fn edit(e: &EditIn) -> Result<Edit, String> {
    Ok(match e {
        EditIn::Role { scheme, role, color } => Edit::Role {
            scheme: match scheme {
                SchemeIn::Light => Scheme::Light,
                SchemeIn::Dark => Scheme::Dark,
                SchemeIn::Both => Scheme::Both,
            },
            role: role.clone(),
            color: color.clone(),
        },
        EditIn::Keycap { prop, value } => Edit::Keycap { prop: prop.clone(), value: value.clone() },
        EditIn::KeyProp { sel, prop, value } => Edit::KeyProp { sel: key_sel(sel)?, prop: prop.clone(), value: value.clone() },
        EditIn::DropPlace { row, col } => Edit::DropPlace { row: *row, col: *col },
        EditIn::Line { block, key, prop, value } => Edit::Line {
            block: BlockName::from_head(block).ok_or_else(|| format!("unknown block `{block}`"))?,
            key: key.clone(),
            prop: prop.clone(),
            value: value.clone(),
        },
        EditIn::OpenParam { start, end, name, lo, hi } => Edit::OpenParam { at: Span::new(*start as usize, *end as usize), name: name.clone(), lo: *lo, hi: *hi },
        EditIn::SetParam { name, value } => Edit::SetParam { name: name.clone(), value: value.clone() },
        EditIn::MoveViewNode { span_start, span_end, nx, ny, scale } => Edit::MoveViewNode {
            span_start: *span_start,
            span_end: *span_end,
            nx: *nx,
            ny: *ny,
            scale: *scale,
        },
    })
}

fn key_sel(s: &SelIn) -> Result<KeySel, String> {
    Ok(match s {
        SelIn::Row { n } => KeySel::Row(*n),
        SelIn::Half { side } => KeySel::Half(match side.as_str() {
            "left" => Half::Left,
            "right" => Half::Right,
            other => return Err(format!("unknown half `{other}`")),
        }),
    })
}

fn span(s: Span) -> Value {
    json!([s.start, s.end])
}

fn fixed(f: &Fixed) -> Value {
    json!({
        "code": f.code, "error": f.error, "line": f.line, "col": f.col, "end_line": f.end_line, "end_col": f.end_col,
        "span": span(f.span), "message": f.message, "expected": f.expected, "did_you_mean": f.did_you_mean,
        "fix": f.fix, "repair_prompt": f.repair_prompt,
    })
}

fn edit_error(e: &EditError) -> Value {
    json!({ "error": format!("{e:?}"), "fix": e.fix() })
}

#[derive(Deserialize)]
struct BoxIn {
    part: String,
    role: String,
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    #[serde(default)]
    angle: f32,
    #[serde(default)]
    hit: Vec<(f32, f32)>,
    #[serde(default)]
    z: u16,
}

#[derive(Deserialize)]
pub(crate) struct Request {
    pub(crate) op: String,
    #[serde(default)]
    pub(crate) source: String,
    #[serde(default)]
    pub(crate) imported: Option<String>,
    #[serde(default)]
    pub(crate) edits: Vec<EditIn>,
    #[serde(default)]
    part: String,
    #[serde(default)]
    role: Option<String>,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    boxes: Vec<BoxIn>,
    #[serde(default)]
    pub(crate) view: Option<(f32, f32)>,
    /// `arrange`, `pick`, `matrix`: the page form, `phone` (default) | `landscape` | `pad`.
    #[serde(default)]
    pub(crate) idiom: Option<String>,
    /// `pick`: the point, in view points.
    #[serde(default)]
    pub(crate) x: Option<f32>,
    #[serde(default)]
    pub(crate) y: Option<f32>,
    /// `set_source`: the new whole text.
    #[serde(default)]
    pub(crate) text: Option<String>,
    /// `replay`.
    #[serde(default)]
    needs: Option<NeedsIn>,
    #[serde(default)]
    replayer: Option<ReplayerIn>,
    #[serde(default)]
    situation: Option<SituationIn>,
    /// `parse_theme`: optional param overrides JSON object.
    #[serde(default)]
    params: Option<Value>,
    /// `rebind_theme`: edited schema-2 `theme_json`; `import_slot`: the import's (JSON string or object).
    #[serde(default)]
    theme_json: Option<Value>,
    /// `rebind_theme`: the theme's media files, `{"<file>": {"sha256": "<64 hex>", "px": [w, h]}}`
    /// (`meowpuut_theme_import::media::parse_media_json`). Given, `theme_json`'s media is written into the source.
    #[serde(default)]
    media: Option<Value>,
    /// `received_source`: the SHA-256 (64 hex digits) of each media file this device has.
    #[serde(default)]
    have: Vec<String>,
    /// `import_slot`: the name a theme the app ships goes by.
    #[serde(default)]
    name: Option<String>,
    /// `import_slot`: the program the host will keep beside the theme.
    #[serde(default)]
    program: Option<String>,
    /// `import_slot`: every theme in the themes folder.
    #[serde(default)]
    installed: Vec<InstalledIn>,
    /// `shader_speed_max`: a built-in shader (`liquidGlass` …) and its intensity.
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    intensity: Option<f64>,
}

#[derive(Deserialize)]
struct InstalledIn {
    id: String,
    theme_json: String,
    program: Option<String>,
}

#[derive(Deserialize)]
struct NeedsIn {
    mdl1: u8,
    thm_format: u16,
}

#[derive(Deserialize)]
struct ReplayerIn {
    mdl1: u8,
    thm_format: u16,
}

#[derive(Deserialize)]
struct SituationIn {
    #[serde(default = "yes")]
    full_access: bool,
    #[serde(default)]
    secure_field: bool,
    #[serde(default)]
    layout_invalid: bool,
}

fn yes() -> bool {
    true
}

/// The request was malformed or names an op this surface does not have (`MKD_E_STUDIO_REQUEST`).
pub const E_REQUEST: i32 = -40;
/// An edit was refused; the text is unchanged and the answer says why (`MKD_E_STUDIO_EDIT`).
pub const E_EDIT: i32 = -41;
/// A draft would not open: the answer lists its errors (`MKD_E_STUDIO_OPEN`).
pub const E_OPEN: i32 = -43;

/// One answer: a typed code (0 = ok) and the JSON document that goes with it. A refused request still carries a
/// document that says why.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub code: i32,
    pub body: Value,
}

impl Answer {
    fn ok(body: Value) -> Self {
        Self { code: 0, body }
    }

    pub(crate) fn bad(error: impl Into<String>) -> Self {
        Self { code: E_REQUEST, body: json!({ "error": error.into() }) }
    }
}

pub(crate) fn parse(json_in: &[u8]) -> Result<Request, Answer> {
    serde_json::from_slice(json_in).map_err(|e| Answer::bad(format!("bad request: {e}")))
}

/// One stateless studio request: the source comes with it.
pub fn dispatch(json_in: &[u8]) -> Answer {
    match parse(json_in) {
        Ok(req) => stateless(&req),
        Err(a) => a,
    }
}

/// [`dispatch`] as the website sees it: the document only.
pub fn studio(json_in: &[u8]) -> Value {
    dispatch(json_in).body
}

pub(crate) fn applied(source: &str, edits: &[EditIn]) -> Answer {
    let edits: Result<Vec<Edit>, String> = edits.iter().map(edit).collect();
    match edits {
        Ok(edits) => match studio::apply_edits(source, &edits) {
            Ok(a) => Answer::ok(applied_doc(&a)),
            Err(e) => edit_refused(&e),
        },
        Err(error) => Answer::bad(error),
    }
}

pub(crate) fn applied_doc(a: &studio::Applied) -> Value {
    let patch = |p: &studio::Patch| json!({ "span": span(p.at), "text": p.text });
    json!({
        "ok": true, "source": a.source,
        "patches": a.patches.iter().map(patch).collect::<Vec<_>>(),
        "inverse": a.inverse.iter().map(patch).collect::<Vec<_>>(),
        "written": a.written.iter().map(|s| span(*s)).collect::<Vec<_>>(),
    })
}

pub(crate) fn edit_refused(e: &EditError) -> Answer {
    Answer { code: E_EDIT, body: json!({ "ok": false, "error": edit_error(e) }) }
}

pub(crate) fn parts_doc(source: &str) -> Value {
    json!({ "parts": studio::parts(source).iter().map(|p| json!({
        "id": p.id, "kind": format!("{:?}", p.kind), "label": p.label,
        "editable": match p.editable { studio::parts::Editable::Today => json!("today"), studio::parts::Editable::Pending(by) => json!({ "pending": by }) },
    })).collect::<Vec<_>>() })
}

pub(crate) fn source_map_doc(source: &str, part: &str, role: Option<&str>, imported: Option<&str>) -> Value {
    json!({ "spans": studio::source_map(source, part, role, imported).iter().map(|s| json!({
        "span": span(s.span), "line": s.line, "col": s.col, "end_line": s.end_line, "end_col": s.end_col,
        "kind": match s.kind { SpanKind::Own => "own", SpanKind::Shared => "shared", SpanKind::Override => "override" },
        "block": s.block, "key": s.key,
        "origin": s.origin.map(|o| match o { studio::Origin::Recipe => "recipe", studio::Origin::Edited => "edited" }),
    })).collect::<Vec<_>>() })
}

pub(crate) fn diagnose_doc(source: &str) -> Value {
    json!({ "diagnostics": studio::diagnose(source).iter().map(fixed).collect::<Vec<_>>() })
}

pub(crate) fn fixed_list(list: &[Fixed]) -> Value {
    json!(list.iter().map(fixed).collect::<Vec<_>>())
}

pub(crate) fn changed_doc(imported: &str, source: &str) -> Value {
    json!({ "changed": studio::changed_ranges(imported, source).iter().map(|s| span(*s)).collect::<Vec<_>>() })
}

/// The ops, their request fields and the keys of their answers (also in `docs/mew/STUDIO-FFI.md`).
fn ops_doc() -> Value {
    json!([
        { "op": "arrange", "request": ["source", "view:[w,h]", "idiom?"], "answer": ["ok", "keys[part,role,cx,cy,w,h,angle,z,hit]", "dropped_cells", "issues[code,level,parts,detail,fix]"] },
        { "op": "pick", "request": ["source", "view:[w,h]", "idiom?", "x", "y"], "answer": ["ok", "hits[part_id,role,z] (top first)"] },
        { "op": "matrix", "request": ["source", "view:[w,h]", "idiom?"], "answer": ["ok", "issues[code,level,parts,detail]"] },
        { "op": "cost", "request": ["source"], "answer": ["ok", "lines[what,part,used,limit,over,corner]", "over[what]"] },
        { "op": "feel", "request": ["source"], "answer": ["ok", "sounds", "haptics", "cues[event,role,sound,haptic,volume,pitch]", "hint[idle_hz,env_axes,field_clock_hz]"] },
        { "op": "parse_theme", "request": ["source", "params?"], "answer": ["ok", "version", "theme_json", "params_schema", "diagnostics", "canvas_nodes"] },
        { "op": "rebind_theme", "request": ["theme_json", "source", "media?{<file>:{sha256,px}}"], "answer": ["ok", "source?", "redrawn?[path,kind,why]", "diagnostics?"] },
        { "op": "shader_speed_max", "request": ["kind", "intensity"], "answer": ["max"] },
        { "op": "layout_unhonoured", "request": ["source"], "answer": ["ok", "rules?[what:bar|cat|idle,kind?,cat?,item?,scope:null|{form,page?}]", "line?", "error?"] },
        { "op": "share_source", "request": ["source"], "answer": ["ok", "source?", "error?"] },
        { "op": "received_source", "request": ["source", "have[sha256]"], "answer": ["ok", "source?", "named?[sha256]", "error?"] },
        { "op": "import_slot", "request": ["theme_json|text", "name?", "program?", "installed[id,theme_json,program]"], "answer": ["ok", "id?", "name?", "theme_json?", "reuse?", "warnings?", "code?", "error?"] },
    ])
}

fn schema_doc() -> Value {
    json!({ "ops": ops_doc(), "caps": catalog::schema().iter().map(|c| json!({
        "id": c.id, "group": c.group, "touches_typing": c.touches_typing,
        "control": match c.control { Control::Tool => "tool", Control::Source => "source" },
        "status": match c.status { Status::Today => json!("today"), Status::Host => json!("host"), Status::Later => json!("later"), Status::P1(p) => json!({ "p1": p }), Status::P2 => json!("p2") },
        "theme_key": c.theme_key,
    })).collect::<Vec<_>>() })
}

fn layout_doc(req: &Request) -> Value {
    let boxes: Vec<KeyBox> = req.boxes.iter().map(|b| KeyBox {
        part: b.part.clone(),
        role: match b.role.as_str() { "character" => BoxRole::Character, "space" => BoxRole::Space, "return" => BoxRole::Return, "delete" => BoxRole::Delete, _ => BoxRole::Other },
        cx: b.cx, cy: b.cy, w: b.w, h: b.h, angle: b.angle, hit: b.hit.clone(), z: b.z,
    }).collect();
    let (w, h) = req.view.unwrap_or((390.0, 260.0));
    let issues = layout_check::check(&boxes, ViewSize { w, h }, &Thresholds::default());
    json!({ "issues": issues.iter().map(|i| json!({
        "code": i.code, "level": match i.level { Level::Error => "error", Level::Warning => "warning" },
        "parts": i.parts, "measured": i.measured, "required": i.required, "fix": i.fix,
    })).collect::<Vec<_>>() })
}

/// `replay` (C21): how a theme is drawn on a given extension. `needs` and `replayer` are required.
fn replay_doc(req: &Request) -> Answer {
    use studio::replay::{playback, reasons, Playback, Replayer, Situation, ThemeNeeds};
    let (Some(n), Some(r)) = (&req.needs, &req.replayer) else { return Answer::bad("replay needs `needs` and `replayer`") };
    let needs = ThemeNeeds { mdl1: n.mdl1, thm_format: n.thm_format };
    let replayer = Replayer { mdl1: r.mdl1, thm_format: r.thm_format };
    let now = req.situation.as_ref().map_or(Situation::NORMAL, |s| Situation { full_access: s.full_access, secure_field: s.secure_field, layout_invalid: s.layout_invalid });
    let verdict = match playback(needs, replayer, now) {
        Playback::Full => "full",
        Playback::FullSystemSound => "full_system_sound",
        Playback::StaticSnapshot => "static_snapshot",
        Playback::KeepStyleOnGrid => "keep_style_on_grid",
        Playback::BuiltinDefault => "builtin_default",
    };
    Answer::ok(json!({ "playback": verdict, "reasons": reasons(needs, replayer, now) }))
}

fn canvas_node_json(node: CanvasNode) -> Value {
    match node {
        CanvasNode::ViewShape { id, layer, shape, nx, ny, size, span_start, span_end, line, label } => json!({
            "id": id,
            "kind": "view_shape",
            "layer": layer,
            "shape": shape,
            "nx": nx,
            "ny": ny,
            "size": size,
            "span_start": span_start,
            "span_end": span_end,
            "line": line,
            "label": label,
        }),
        CanvasNode::Place { id, slot, row, col, x, y, w, h, span_start, span_end, line, label } => json!({
            "id": id,
            "kind": "place",
            "slot": slot,
            "row": row,
            "col": col,
            "x": x,
            "y": y,
            "w": w,
            "h": h,
            "span_start": span_start,
            "span_end": span_end,
            "line": line,
            "label": label,
        }),
    }
}

fn parse_theme_doc(req: &Request) -> Answer {
    let params_bytes = match &req.params {
        Some(v) if !v.is_null() => serde_json::to_vec(v).unwrap_or_default(),
        _ => Vec::new(),
    };
    let imported = meowpuut_theme_import::import_theme(req.source.as_bytes(), &params_bytes);
    let canvas_nodes: Vec<Value> = studio::parse_canvas_nodes(&req.source)
        .into_iter()
        .map(canvas_node_json)
        .collect();
    Answer::ok(json!({
        "ok": imported.ok,
        "version": imported.version,
        "theme_json": imported.theme_json,
        "params_schema": imported.params_schema,
        "diagnostics": imported.diagnostics,
        "canvas_nodes": canvas_nodes,
    }))
}

/// The request's `theme_json`, given as a string or an object.
fn theme_json_in(req: &Request) -> Option<Vec<u8>> {
    match &req.theme_json {
        Some(Value::String(s)) => Some(s.as_bytes().to_vec()),
        Some(v) if v.is_object() => Some(serde_json::to_vec(v).expect("a JSON value serialises")),
        _ => None,
    }
}

fn rebind_theme_doc(req: &Request) -> Answer {
    let Some(theme_json_bytes) = theme_json_in(req) else { return Answer::bad("rebind_theme needs `theme_json`") };
    use meowpuut_theme_import::{import_theme, ImportDiagnostic};
    let theme_error = |message: String| {
        let code = meowpuut_script::Code::EImp002;
        ImportDiagnostic {
            code: code.as_str(),
            severity: "error",
            line: 1,
            col_utf16: 1,
            end_line: 1,
            end_col_utf16: 1,
            title_zh: code.title_zh(),
            message,
            help: None,
        }
    };
    // A colour pair the save refuses is the reason, said as the save says it (`rebind_edited_theme_noting` refuses it).
    if let Some(why) = meowpuut_theme_import::rebind::palette_refusal(&theme_json_bytes) {
        return Answer::ok(json!({ "ok": false, "diagnostics": [theme_error(why)] }));
    }
    // `redrawn` lists what the source draws differently from the edit so the flash gate can prove it (a slowed
    // shader, a rewritten 1.6.0 shader); the app says so instead of the look changing without a word.
    let rebound = match &req.media {
        None => meowpuut_theme_import::rebind::rebind_edited_theme_noting(&theme_json_bytes, req.source.as_bytes()),
        Some(media) => {
            use meowpuut_theme_import::rebind::{rebind_edited_theme_with_media, RebindError};
            let files = match serde_json::to_vec(media).map_err(|e| e.to_string()).and_then(|b| meowpuut_theme_import::media::parse_media_json(&b)) {
                Ok(f) => f,
                Err(why) => return Answer::bad(format!("rebind_theme `media`: {why}")),
            };
            match rebind_edited_theme_with_media(&theme_json_bytes, req.source.as_bytes(), &files) {
                Ok(r) => Some(r),
                Err(RebindError::Media(m)) => return Answer::ok(json!({ "ok": false, "diagnostics": [theme_error(format!("{}: {}", m.path, m.why))] })),
                Err(RebindError::Refused) => None,
            }
        }
    };
    if let Some(r) = rebound {
        return Answer::ok(json!({ "ok": true, "source": r.source, "redrawn": r.redrawn }));
    }
    // A theme.json that does not convert is a malformed theme (E-IMP-002), not a parameter override (E-IMP-001).
    let migrated = match meowpuut_theme_import::migrate::theme_json_to_mew(&theme_json_bytes) {
        Ok(m) => m,
        Err(e) => return Answer::ok(json!({ "ok": false, "diagnostics": [theme_error(e.0)] })),
    };
    let has_error = |d: &[ImportDiagnostic]| d.iter().any(|d| d.severity == "error");
    // The edited theme is what the user just changed, so its own refusal (a colour pair under the contrast floor is
    // E-IMP-002) explains the failed rebind; the prior source, which imported before the edit, only explains it when it
    // no longer imports. A refusal neither explains is still reported: `ok: false` with no diagnostic leaves the app
    // nothing to show.
    let mut diagnostics = import_theme(migrated.source.as_bytes(), &[]).diagnostics;
    if !has_error(&diagnostics) {
        let prior = if req.source.trim().is_empty() { Vec::new() } else { import_theme(req.source.as_bytes(), &[]).diagnostics };
        if has_error(&prior) {
            diagnostics = prior;
        } else {
            diagnostics.push(ImportDiagnostic {
                help: Some("undo the last change, or edit the skin's source in the code tab.".into()),
                ..theme_error("the edited theme could not be merged into this skin's source".into())
            });
        }
    }
    Answer::ok(json!({ "ok": false, "diagnostics": diagnostics }))
}

/// The fastest speed the flash gate proves for a built-in shader at an intensity: where a speed slider ends, so the
/// theme.json it edits is never slowed at the conversion.
fn shader_speed_max_doc(req: &Request) -> Answer {
    let (Some(kind), Some(intensity)) = (req.kind.as_deref(), req.intensity) else {
        return Answer::bad("shader_speed_max needs `kind` and `intensity`");
    };
    match meowpuut_theme_import::migrate::builtin_speed_max(kind, intensity) {
        Some(max) => Answer::ok(json!({ "max": max })),
        None => Answer::bad(format!("the flash gate does not know a built-in shader `{kind}` at intensity {intensity}")),
    }
}

/// The `layout {}` rules the keyboards do not draw (LAYOUT.md §14.6), so the Studio can say so: a theme with them
/// compiles, and the keyboard quietly draws its own bar, seats or idle row instead.
fn layout_unhonoured_doc(source: &str) -> Answer {
    use meowpuut_kdl::layout::honoured::{unhonoured_rules, RulesError, Unhonoured};
    match unhonoured_rules(source) {
        Ok(rules) => {
            let rules: Vec<Value> = rules
                .into_iter()
                .map(|r| {
                    let mut v = match r.rule {
                        Unhonoured::Bar { kind } => json!({ "what": "bar", "kind": kind }),
                        Unhonoured::Cat { cat, kind } => json!({ "what": "cat", "cat": cat, "kind": kind }),
                        Unhonoured::Idle { item } => json!({ "what": "idle", "item": item }),
                    };
                    v["scope"] = r.scope.map_or(Value::Null, scope_doc);
                    v
                })
                .collect();
            Answer::ok(json!({ "ok": true, "rules": rules }))
        }
        Err(RulesError::Script) => Answer::ok(json!({ "ok": false, "error": "the source does not parse" })),
        Err(RulesError::Layout { line, what }) => Answer::ok(json!({ "ok": false, "line": line, "error": what })),
    }
}

/// A `for` block's form as a value the apps put in their own words: `{"form": "zhuyin"}`, `{"form": "page", "page": 3}`.
fn scope_doc(form: meowpuut_kdl::layout::spec::Form) -> Value {
    use meowpuut_kdl::layout::spec::Form;
    let name = match form {
        Form::Zhuyin => "zhuyin",
        Form::Keypad => "keypad",
        Form::Symbols => "symbols",
        Form::Numpad => "numpad",
        Form::Pad => "pad",
        Form::Landscape => "landscape",
        Form::Float => "float",
        Form::Page(page) => return json!({ "form": "page", "page": page }),
    };
    json!({ "form": name })
}

/// The source to share (a `.meow` file, an MPT3 code, a copy): without the media lines, whose files do not travel with it.
fn share_source_doc(source: &str) -> Answer {
    match meowpuut_theme_import::media::without_media(source) {
        Some(shared) => Answer::ok(json!({ "ok": true, "source": shared })),
        None => Answer::ok(json!({ "ok": false, "error": "the source does not parse" })),
    }
}

/// The source an import keeps: without the media lines whose files are not among `have`. `named` is every file the
/// source names, so a host asks once with nothing, and again only when it has one of them.
fn received_source_doc(req: &Request) -> Answer {
    use meowpuut_theme_import::media::{named_media, parse_sha256, without_missing_media};
    let have: Result<Vec<[u8; 32]>, String> = req.have.iter().map(|h| parse_sha256(h).ok_or_else(|| format!("received_source `have`: `{h}` is not 64 hex digits"))).collect();
    let have = match have {
        Ok(h) => h,
        Err(why) => return Answer::bad(why),
    };
    match named_media(&req.source).zip(without_missing_media(&req.source, &have)) {
        Some((named, source)) => Answer::ok(json!({ "ok": true, "source": source, "named": named })),
        None => Answer::ok(json!({ "ok": false, "error": "the source does not parse" })),
    }
}

/// Where an import goes without replacing a theme the user has since changed
/// (`meowpuut_skin::ugc_package::import_slot`).
fn import_slot_doc(req: &Request) -> Answer {
    use meowpuut_theme_import::{import_slot, read_ai_text, validate_and_rewrite, InstalledCopy};
    let import = match (theme_json_in(req), &req.text) {
        (Some(json), None) => validate_and_rewrite(&json, &[]),
        (None, Some(text)) => read_ai_text(text),
        _ => return Answer::bad("import_slot needs one of `theme_json` and `text`"),
    };
    let installed: Vec<InstalledCopy> = req.installed.iter().map(|i| InstalledCopy { id: &i.id, theme_json: &i.theme_json, program: i.program.as_deref() }).collect();
    let slot = import.and_then(|theme| import_slot(&theme, req.name.as_deref(), req.program.as_deref(), &installed).map(|s| (s, theme.warnings)));
    match slot {
        Ok((s, warnings)) => Answer::ok(json!({ "ok": true, "id": s.id, "name": s.name, "theme_json": s.theme_json, "reuse": s.reuse, "warnings": warnings })),
        Err(e) => Answer::ok(json!({ "ok": false, "code": e.code as i32, "error": e.detail })),
    }
}

pub(crate) fn stateless(req: &Request) -> Answer {
    match req.op.as_str() {
        "apply" => applied(&req.source, &req.edits),
        "parts" => Answer::ok(parts_doc(&req.source)),
        "source_map" => Answer::ok(source_map_doc(&req.source, &req.part, req.role.as_deref(), req.imported.as_deref())),
        "parts_at" => Answer::ok(json!({ "parts": studio::parts_at(&req.source, req.offset) })),
        "diagnose" => Answer::ok(diagnose_doc(&req.source)),
        "changed" => Answer::ok(changed_doc(req.imported.as_deref().unwrap_or(""), &req.source)),
        "schema" => Answer::ok(schema_doc()),
        "layout_check" => Answer::ok(layout_doc(req)),
        "replay" => replay_doc(req),
        "arrange" => kdl_ops::arrange(req),
        "pick" => kdl_ops::pick(req),
        "matrix" => kdl_ops::matrix(req),
        "cost" => kdl_ops::cost(req),
        "feel" => kdl_ops::feel(req),
        "parse_theme" => parse_theme_doc(req),
        "rebind_theme" => rebind_theme_doc(req),
        "shader_speed_max" => shader_speed_max_doc(req),
        "layout_unhonoured" => layout_unhonoured_doc(&req.source),
        "share_source" => share_source_doc(&req.source),
        "received_source" => received_source_doc(req),
        "import_slot" => import_slot_doc(req),
        other => Answer::bad(format!("unknown op `{other}`")),
    }
}
