//! AST extractor for visual canvas nodes (`view backdrop` / `view overlay` `draw.*` calls and `layout` `place` rules).

use std::collections::BTreeMap;

use crate::ast::{
    BinOp, Block, BlockName, Call, DeclBody, DeclNode, Expr, ExprKind, ForIter, ItemKind, LiteralKind, NameRef, StmtKind, UnOp,
};
use crate::span::LineIndex;

pub const VIEW_REF_W: f64 = 390.0;
pub const VIEW_REF_H: f64 = 260.0;

#[derive(Clone, Debug, PartialEq)]
pub enum CanvasNode {
    ViewShape {
        id: String,
        layer: String,
        shape: String,
        nx: f64,
        ny: f64,
        size: f64,
        span_start: usize,
        span_end: usize,
        line: u32,
        label: String,
    },
    Place {
        id: String,
        slot: String,
        row: u8,
        col: u8,
        x: String,
        y: String,
        w: String,
        h: String,
        span_start: usize,
        span_end: usize,
        line: u32,
        label: String,
    },
}

/// Extracts drawable canvas shapes from `view backdrop` / `view overlay` and `place` overrides from `layout` via AST.
pub fn parse_canvas_nodes(src: &str) -> Vec<CanvasNode> {
    let Some(file) = crate::parse(src).file else {
        return Vec::new();
    };
    let li = LineIndex::new(src);
    let mut env = BTreeMap::new();
    for item in &file.items {
        match &item.kind {
            ItemKind::Params(params) => {
                for p in params {
                    if let LiteralKind::Num(n) = p.default.kind {
                        env.insert(p.name.name.clone(), n.value);
                    }
                }
            }
            ItemKind::Let(b) => {
                if let Some(v) = eval_num(&b.init, &env) {
                    env.insert(b.name.name.clone(), v);
                }
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    for item in &file.items {
        match &item.kind {
            ItemKind::View(v) => {
                let Some(name) = v.name.as_ref().map(|id| id.name.as_str()) else { continue };
                if !matches!(name, "backdrop" | "overlay") {
                    continue;
                }
                let mut idx = 0usize;
                let mut local_env = env.clone();
                collect_block(&v.body, name, &mut idx, &mut local_env, src, &li, &mut out);
            }
            ItemKind::Decl(block) if block.name.node == BlockName::Layout => {
                let DeclBody::Lines(nodes) = &block.body else { continue };
                for node in nodes {
                    if let DeclNode::Line(line) = node {
                        if let Some(place) = parse_place_node(src, &li, line.span) {
                            out.push(place);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn collect_block(
    block: &Block,
    layer: &str,
    idx: &mut usize,
    env: &mut BTreeMap<String, f64>,
    src: &str,
    li: &LineIndex,
    out: &mut Vec<CanvasNode>,
) {
    for stmt in &block.stmts {
        match &stmt.kind {
            StmtKind::Let(b) | StmtKind::Var(b) => {
                if let Some(v) = eval_num(&b.init, env) {
                    env.insert(b.name.name.clone(), v);
                }
            }
            StmtKind::If(ifs) => {
                let mut e1 = env.clone();
                collect_block(&ifs.first.body, layer, idx, &mut e1, src, li, out);
                for arm in &ifs.else_ifs {
                    let mut ea = env.clone();
                    collect_block(&arm.body, layer, idx, &mut ea, src, li, out);
                }
                if let Some(eb) = &ifs.else_body {
                    let mut ee = env.clone();
                    collect_block(eb, layer, idx, &mut ee, src, li, out);
                }
            }
            StmtKind::For { var, iter, body, .. } => {
                let mut ef = env.clone();
                let seed = match iter {
                    ForIter::Range { lo, .. } => eval_num(lo, env).unwrap_or(0.0),
                    ForIter::Each(_) => 0.0,
                };
                ef.insert(var.name.clone(), seed);
                collect_block(body, layer, idx, &mut ef, src, li, out);
            }
            StmtKind::While { body, .. } => {
                let mut ew = env.clone();
                collect_block(body, layer, idx, &mut ew, src, li, out);
            }
            StmtKind::Call(call) | StmtKind::DrawPath { call, .. } => {
                if let Some(node) = call_to_view_node(call, layer, *idx, env, li, src) {
                    *idx += 1;
                    out.push(node);
                }
            }
            StmtKind::Assign { .. } | StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue => {}
        }
    }
}

pub(crate) fn draw_method_name(call: &Call) -> Option<&str> {
    let ExprKind::Field { base, name } = &call.callee.kind else { return None };
    let ExprKind::Name(NameRef::Ident(ns)) = &base.kind else { return None };
    (ns.name == "draw").then_some(name.name.as_str())
}

pub(crate) fn view_draw_xy_indices(shape: &str) -> Option<(usize, usize)> {
    match shape {
        "circle" | "arc" | "ellipse" | "radialGrad" | "rect" | "rrect" | "linearGrad" | "silhouette"
        | "shadow" | "backdrop" | "shade" | "shadeShape" | "line" | "tri" => Some((0, 1)),
        "field" | "sprite" | "icon" | "text" | "number" | "glyphRun" | "pixelText" | "textBox" => Some((1, 2)),
        "cat" => Some((2, 3)),
        _ => None,
    }
}

fn call_to_view_node(
    call: &Call,
    layer: &str,
    idx: usize,
    env: &BTreeMap<String, f64>,
    li: &LineIndex,
    src: &str,
) -> Option<CanvasNode> {
    let shape = draw_method_name(call)?;
    let (xi, yi) = view_draw_xy_indices(shape)?;
    let x = call.args.get(xi).and_then(|e| eval_num(e, env))?;
    let y = call.args.get(yi).and_then(|e| eval_num(e, env))?;
    let size = extract_size(shape, &call.args, x, y, env);
    let line = li.line_col(src, call.span.start).line;
    let detail = match shape {
        "cat" | "icon" => call.args.first().and_then(str_arg),
        "sprite" => call.args.first().and_then(|a| match &a.kind {
            ExprKind::Name(NameRef::Ident(id)) => Some(id.name.as_str()),
            _ => None,
        }),
        _ => None,
    };
    let label = match detail {
        Some(d) => format!("{layer} · {shape}({d})"),
        None => format!("{layer} · {shape}"),
    };
    Some(CanvasNode::ViewShape {
        id: format!("{layer}:{idx}:{shape}"),
        layer: layer.to_string(),
        shape: shape.to_string(),
        nx: (x / VIEW_REF_W).clamp(0.0, 1.0),
        ny: (y / VIEW_REF_H).clamp(0.0, 1.0),
        size,
        span_start: call.span.start as usize,
        span_end: call.span.end as usize,
        line,
        label,
    })
}

fn str_arg(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

fn extract_size(shape: &str, args: &[Expr], x: f64, y: f64, env: &BTreeMap<String, f64>) -> f64 {
    match shape {
        "circle" | "arc" => args.get(2).and_then(|e| eval_num(e, env)).unwrap_or(16.0),
        "ellipse" | "radialGrad" => {
            let rx = args.get(2).and_then(|e| eval_num(e, env)).unwrap_or(16.0);
            let ry = args.get(3).and_then(|e| eval_num(e, env)).unwrap_or(rx);
            rx.max(ry)
        }
        "rect" | "rrect" | "linearGrad" | "silhouette" | "shadow" | "backdrop" | "shade" | "shadeShape" => {
            args.get(2).and_then(|e| eval_num(e, env)).unwrap_or(24.0)
        }
        "field" | "textBox" => args.get(3).and_then(|e| eval_num(e, env)).unwrap_or(24.0),
        "icon" => args.get(3).and_then(|e| eval_num(e, env)).unwrap_or(16.0),
        "cat" => args.get(4).and_then(|e| eval_num(e, env)).unwrap_or(24.0),
        "sprite" => args
            .get(3)
            .and_then(|e| match &e.kind {
                ExprKind::Record(fields) => fields
                    .iter()
                    .find(|(k, _)| k.name == "scale")
                    .and_then(|(_, v)| eval_num(v, env)),
                _ => None,
            })
            .unwrap_or(1.0)
            * 24.0,
        "line" => {
            let x1 = args.get(2).and_then(|e| eval_num(e, env)).unwrap_or(x);
            let y1 = args.get(3).and_then(|e| eval_num(e, env)).unwrap_or(y);
            (x1 - x).hypot(y1 - y)
        }
        _ => 16.0,
    }
}

pub(crate) fn eval_num(expr: &Expr, env: &BTreeMap<String, f64>) -> Option<f64> {
    match &expr.kind {
        ExprKind::Num(n) => Some(n.value),
        ExprKind::Name(NameRef::Ident(id)) => env.get(&id.name).copied(),
        ExprKind::Field { base, name } => match &base.kind {
            ExprKind::Name(NameRef::Ident(id)) if id.name == "box" => match name.name.as_str() {
                "w" => Some(VIEW_REF_W),
                "h" => Some(VIEW_REF_H),
                _ => None,
            },
            _ => None,
        },
        ExprKind::Unary { op: UnOp::Neg, expr } => eval_num(expr, env).map(|v| -v),
        ExprKind::Binary { op, lhs, rhs } => {
            let a = eval_num(lhs, env)?;
            let b = eval_num(rhs, env)?;
            Some(match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => if b != 0.0 { a / b } else { 0.0 },
                BinOp::Rem => if b != 0.0 { a % b } else { 0.0 },
                _ => return None,
            })
        }
        ExprKind::Call(c) => {
            let ExprKind::Name(NameRef::Ident(id)) = &c.callee.kind else { return None };
            match id.name.as_str() {
                "min" if c.args.len() == 2 => Some(eval_num(&c.args[0], env)?.min(eval_num(&c.args[1], env)?)),
                "max" if c.args.len() == 2 => Some(eval_num(&c.args[0], env)?.max(eval_num(&c.args[1], env)?)),
                "clamp" if c.args.len() == 3 => {
                    Some(eval_num(&c.args[0], env)?.clamp(eval_num(&c.args[1], env)?, eval_num(&c.args[2], env)?))
                }
                "abs" if c.args.len() == 1 => Some(eval_num(&c.args[0], env)?.abs()),
                "floor" if c.args.len() == 1 => Some(eval_num(&c.args[0], env)?.floor()),
                "ceil" if c.args.len() == 1 => Some(eval_num(&c.args[0], env)?.ceil()),
                "round" if c.args.len() == 1 => Some(eval_num(&c.args[0], env)?.round()),
                _ => None,
            }
        }
        _ => None,
    }
}

fn parse_place_node(src: &str, li: &LineIndex, span: crate::span::Span) -> Option<CanvasNode> {
    let text = span.slice(src);
    let colon = text.find(':')?;
    let base = span.start as usize;
    let head = super::lines::tokens(src, crate::span::Span::new(base, base + colon));
    let body = super::lines::tokens(src, crate::span::Span::new(base + colon + 1, span.end as usize));
    if head.len() != 2 || head[0].text(src) != "place" || body.len() < 4 {
        return None;
    }
    let slot = head[1].text(src).strip_prefix("slot=")?;
    let (r_str, c_str) = slot.split_once('.')?;
    let row: u8 = r_str.parse().ok()?;
    let col: u8 = c_str.parse().ok()?;
    let line = li.line_col(src, span.start).line;
    Some(CanvasNode::Place {
        id: format!("place:{row}.{col}"),
        slot: slot.to_string(),
        row,
        col,
        x: body[0].text(src).to_string(),
        y: body[1].text(src).to_string(),
        w: body[2].text(src).to_string(),
        h: body[3].text(src).to_string(),
        span_start: span.start as usize,
        span_end: span.end as usize,
        line,
        label: format!("slot {slot}"),
    })
}
