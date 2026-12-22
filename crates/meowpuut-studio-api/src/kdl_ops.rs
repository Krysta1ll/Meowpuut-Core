//! The ops that need the draw-list builder and the layout solver (`meowpuut-kdl`): `arrange`, `pick`, `matrix`,
//! `cost` and `feel`. Each takes the draft's source (stateless; a [`super::StudioSession`] fills it in from its
//! own text). A draft that does not compile is not a request error: the document is `{"ok": false, "error": …}`
//! with code 0, and the studio keeps showing the last good version.

use meowpuut_kdl::layout::{Idiom, LayoutInput};
use meowpuut_kdl::studio::{arrange_page, cost_lines, draft_thm, feel_of, hint_of, letters_page, matrix_issues, pick_page};
use meowpuut_script::studio::bridge::over_budget;
use meowpuut_script::studio::layout_check::{Level, LayoutIssue};
use meowpuut_script::ParamOverrides;
use serde_json::{json, Value};

use super::{Answer, Request};

fn failed(error: impl Into<String>) -> Answer {
    Answer { code: 0, body: json!({ "ok": false, "error": error.into() }) }
}

/// The letters page at the request's `view` (`[width, height]`) and `idiom` (`phone` | `landscape` | `pad`, default
/// `phone`). The solver is driven by the width; the height is carried for the host's own bookkeeping.
fn page_of(req: &Request) -> Result<LayoutInput, Answer> {
    let Some((w, _h)) = req.view else { return Err(Answer::bad("this op needs `view`: [width, height]")) };
    if !(w.is_finite() && (200.0..=2000.0).contains(&w)) {
        return Err(Answer::bad("`view` width must be between 200 and 2000 points"));
    }
    let idiom = match req.idiom.as_deref() {
        None | Some("phone") => Idiom::Phone,
        Some("landscape") => Idiom::Landscape,
        Some("pad") => Idiom::Pad,
        Some(other) => return Err(Answer::bad(format!("unknown idiom `{other}`"))),
    };
    Ok(letters_page(w, idiom))
}

fn issue(i: &LayoutIssue) -> Value {
    json!({
        "code": i.code, "level": match i.level { Level::Error => "error", Level::Warning => "warning" },
        "parts": i.parts, "measured": i.measured, "required": i.required, "fix": i.fix, "detail": i.detail,
    })
}

pub(crate) fn arrange(req: &Request) -> Answer {
    let page = match page_of(req) {
        Ok(p) => p,
        Err(a) => return a,
    };
    match arrange_page(&req.source, &ParamOverrides::default(), &page) {
        Ok(a) => Answer {
            code: 0,
            body: json!({
                "ok": true,
                "keys": a.keys.iter().map(|k| json!({
                    "part": k.part,
                    "role": match k.role {
                        meowpuut_script::studio::layout_check::BoxRole::Character => "character",
                        meowpuut_script::studio::layout_check::BoxRole::Space => "space",
                        meowpuut_script::studio::layout_check::BoxRole::Return => "return",
                        meowpuut_script::studio::layout_check::BoxRole::Delete => "delete",
                        meowpuut_script::studio::layout_check::BoxRole::Other => "other",
                    },
                    "cx": k.cx, "cy": k.cy, "w": k.w, "h": k.h, "angle": k.angle, "z": k.z,
                    "hit": k.hit.iter().map(|p| json!([p.0, p.1])).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "dropped_cells": a.dropped_cells,
                "issues": a.issues.iter().map(issue).collect::<Vec<_>>(),
            }),
        },
        Err(e) => failed(e),
    }
}

pub(crate) fn pick(req: &Request) -> Answer {
    let page = match page_of(req) {
        Ok(p) => p,
        Err(a) => return a,
    };
    let (Some(x), Some(y)) = (req.x, req.y) else { return Answer::bad("pick needs `x` and `y`") };
    match pick_page(&req.source, &ParamOverrides::default(), &page, x, y) {
        Ok(hits) => Answer {
            code: 0,
            body: json!({ "ok": true, "hits": hits.iter().map(|h| json!({ "part_id": h.part_id, "role": h.role, "z": h.z })).collect::<Vec<_>>() }),
        },
        Err(e) => failed(e),
    }
}

pub(crate) fn matrix(req: &Request) -> Answer {
    let page = match page_of(req) {
        Ok(p) => p,
        Err(a) => return a,
    };
    match matrix_issues(&req.source, &page) {
        Ok(list) => Answer { code: 0, body: json!({ "ok": true, "issues": list.iter().map(issue).collect::<Vec<_>>() }) },
        Err(e) => failed(e),
    }
}

pub(crate) fn cost(req: &Request) -> Answer {
    let lines = match cost_lines(&req.source, &ParamOverrides::default()) {
        Ok(l) => l,
        Err(e) => return failed(e),
    };
    let over: Vec<&str> = over_budget(&lines).iter().map(|l| l.what.as_str()).collect();
    Answer {
        code: 0,
        body: json!({
            "ok": true,
            "lines": lines.iter().map(|l| json!({ "what": l.what, "part": l.part, "used": l.used, "limit": l.limit, "over": l.over(), "corner": l.corner })).collect::<Vec<_>>(),
            "over": over,
        }),
    }
}

pub(crate) fn feel(req: &Request) -> Answer {
    let bytes = match draft_thm(&req.source) {
        Ok(b) => b,
        Err(e) => return failed(e),
    };
    let (Some(f), Some(h)) = (feel_of(&bytes), hint_of(&bytes)) else { return failed("the compiled theme has no readable FEEL/HINT") };
    Answer {
        code: 0,
        body: json!({
            "ok": true, "sounds": f.sounds, "haptics": f.haptics,
            "cues": f.cues.iter().map(|c| json!({ "event": c.event, "role": c.role, "sound": c.sound, "haptic": c.haptic, "volume": c.volume, "pitch": c.pitch })).collect::<Vec<_>>(),
            "hint": { "idle_hz": h.idle_hz, "env_axes": h.env_axes, "field_clock_hz": h.field_clock_hz },
        }),
    }
}
