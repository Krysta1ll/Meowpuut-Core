//! `pet.pattern` (PET_OUTFIT §3): the program runs once per cat that
//! `garment.for` names, with `body.*` that cat's measurements, and gives the
//! panels, seams, pins and cloths `meowpuut-garment` bakes. Every `E-PAT-*`
//! is found here; the baker reports `E-BAKE-*`.

use super::geom::{self, Outline, Seg, P};
use super::run::Run;
use super::syntax::{self, Tok};
use super::tables::{Cat, For, Measures, Slot};
use crate::ast::{Call, EdgeRef, ExprKind, Item, ItemKind, NameRef, PanelDecl, PetBlock, PetEntry, PetItem, PinDecl, SeamDecl};
use crate::check::sig::host::HostFn;
use crate::check::{name_list, Checked};
use crate::diag::{suggest, Code, Diagnostic, Sink};
use crate::fold::{Budget, EvalStop, Fault, Machine, ParamOverrides};
use crate::lex::PetHead;
use crate::limits;
use crate::span::Span;

/// A cloth preset (PET_OUTFIT §3.4); the discriminant indexes [`PRESETS`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    Cotton,
    Knit,
    Denim,
    Felt,
    Silk,
    Vinyl,
    Leather,
    Tulle,
}

/// One row of the preset table: what the preset is, not a guess for a
/// missing value.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PresetRow {
    pub preset: Preset,
    pub name: &'static str,
    pub weight_gsm: f64,
    /// `stretch: 0..1` maps onto this range.
    pub stretch: (f64, f64),
    /// `bend: 0..1` maps onto this range.
    pub bend: (f64, f64),
    pub slots: &'static [Slot],
}

const ANY_SLOT: &[Slot] = &Slot::ALL;

pub const PRESETS: [PresetRow; 8] = [
    PresetRow { preset: Preset::Cotton, name: "cotton", weight_gsm: 140.0, stretch: (0.05, 0.15), bend: (0.2, 0.4), slots: ANY_SLOT },
    PresetRow { preset: Preset::Knit, name: "knit", weight_gsm: 200.0, stretch: (0.2, 0.5), bend: (0.1, 0.3), slots: ANY_SLOT },
    PresetRow { preset: Preset::Denim, name: "denim", weight_gsm: 380.0, stretch: (0.02, 0.08), bend: (0.5, 0.8), slots: ANY_SLOT },
    PresetRow { preset: Preset::Felt, name: "felt", weight_gsm: 300.0, stretch: (0.02, 0.06), bend: (0.6, 0.9), slots: ANY_SLOT },
    PresetRow { preset: Preset::Silk, name: "silk", weight_gsm: 70.0, stretch: (0.03, 0.1), bend: (0.02, 0.1), slots: ANY_SLOT },
    PresetRow { preset: Preset::Vinyl, name: "vinyl", weight_gsm: 260.0, stretch: (0.01, 0.04), bend: (0.4, 0.7), slots: ANY_SLOT },
    PresetRow { preset: Preset::Leather, name: "leather", weight_gsm: 450.0, stretch: (0.01, 0.03), bend: (0.7, 1.0), slots: ANY_SLOT },
    PresetRow { preset: Preset::Tulle, name: "tulle", weight_gsm: 40.0, stretch: (0.1, 0.3), bend: (0.0, 0.05), slots: &[Slot::Outer, Slot::Neck] },
];

impl Preset {
    pub fn row(self) -> &'static PresetRow {
        &PRESETS[self as usize]
    }
}

/// The placement surfaces of PET_OUTFIT §3.5; a panel's `place` is an index.
pub const MOUNTS: [&str; 16] = [
    "back", "chest", "belly", "side_l", "side_r", "arm_l", "arm_r", "neck_ring", "head_top", "ear_l", "ear_r", "tail_ring",
    "paw_fl", "paw_fr", "paw_hl", "paw_hr",
];

/// The ranges of the optional `cloth` values (PET_OUTFIT §3.2).
const WEIGHT_GSM: (f64, f64) = (40.0, 600.0);
const THICKNESS_MM: (f64, f64) = (0.2, 3.0);
const GATHER: (f64, f64) = (1.0, 2.0);
/// Seam edges may differ by this fraction of the target length.
const SEAM_TOLERANCE: f64 = 0.02;

/// What one cat's run of a pattern gives the baker. Lengths are cm.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    pub cat: Cat,
    pub name: String,
    pub slot: Slot,
    pub cats: For,
    pub regions: Vec<String>,
    pub cloths: Vec<Cloth>,
    pub panels: Vec<Panel>,
    pub seams: Vec<Seam>,
    pub pins: Vec<Pin>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cloth {
    pub name: String,
    pub preset: Preset,
    /// The written weight, or the preset's (§3.4: the preset defines it).
    pub weight_gsm: f64,
    /// Mapped onto the preset's range; `None` when not written.
    pub stretch: Option<f64>,
    pub bend: Option<f64>,
    pub thickness_mm: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub name: String,
    /// Index into [`Pattern::regions`].
    pub region: u8,
    /// The region of the inner face: `inside`, or `region` when not written
    /// (§3.2).
    pub inside: u8,
    /// Index into [`Pattern::cloths`].
    pub cloth: u8,
    pub place: Placement,
    /// Where `path.move` put the pen.
    pub start: P,
    /// In declaration order; each edge's segments in drawing order.
    pub edges: Vec<Edge>,
    pub area_cm2: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Index into [`MOUNTS`].
    pub mount: u8,
    pub u: f64,
    pub v: f64,
    pub turn_deg: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub name: String,
    pub segs: Vec<Seg>,
    /// Along the flattened curve ([`geom::length`]).
    pub length_cm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeAt {
    pub panel: u8,
    pub edge: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seam {
    pub a: EdgeAt,
    pub b: EdgeAt,
    /// `a` = `b` × `gather`; 1 without `gather`.
    pub gather: f64,
    pub flip: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub at: EdgeAt,
    pub bone: &'static str,
}

/// The evaluator's state while a pattern runs for one cat.
#[derive(Debug)]
pub(crate) struct Cut {
    pub body: Measures,
    /// The panel whose program is running.
    cutting: Option<Cutting>,
    points: usize,
    max_points: usize,
}

impl Cut {
    pub fn new(body: Measures, max_points: usize) -> Cut {
        Cut { body, cutting: None, points: 0, max_points }
    }
}

#[derive(Debug)]
struct Cutting {
    panel: String,
    edges: Vec<String>,
    verbs: Vec<(Verb, Span)>,
}

#[derive(Clone, Copy, Debug)]
enum Verb {
    Move(P),
    Edge(usize),
    Line(P),
    Quad(P, P),
    Cubic(P, P, P),
    Close,
}

impl Verb {
    /// As `draw.path` counts its points (C§8.9).
    fn points(self) -> usize {
        match self {
            Verb::Move(_) | Verb::Line(_) => 1,
            Verb::Quad(..) => 2,
            Verb::Cubic(..) => 3,
            Verb::Edge(_) | Verb::Close => 0,
        }
    }
}

/// A `path.*` call inside a panel's program: recorded, with the per-panel
/// verb and per-garment point limits (`E-PAT-006`) and the edge names of
/// the running panel (`E-PAT-001`).
pub(crate) fn verb(m: &mut Machine<'_, '_>, h: &HostFn, c: &Call) -> Result<(), EvalStop> {
    let shape = EvalStop::Fault(Fault::Shape, c.span);
    let edge = match (h.name, c.args.first().map(|a| &a.kind)) {
        ("edge", Some(ExprKind::Name(NameRef::Ident(id)))) => Some(id.name.as_str()),
        ("edge", _) => return Err(shape),
        _ => None,
    };
    let mut xs = Vec::with_capacity(c.args.len());
    if edge.is_none() {
        for v in m.all(&c.args)? {
            xs.push(v.num().map_err(|f| m.fault(f, c.span))?);
        }
    }
    m.charge(crate::bound::cost::HOST_CALL, c.span)?;
    let at = |i: usize| -> Option<P> { Some([*xs.get(i)?, *xs.get(i + 1)?]) };
    let Some(cut) = m.cut.as_mut() else { return Err(shape) };
    let Some(cutting) = cut.cutting.as_mut() else { return Err(shape) };
    let verb = match (h.name, edge) {
        ("move", _) => at(0).map(Verb::Move),
        ("line", _) => at(0).map(Verb::Line),
        ("quad", _) => at(0).zip(at(2)).map(|(c, p)| Verb::Quad(c, p)),
        ("cubic", _) => at(0).zip(at(2)).zip(at(4)).map(|((c1, c2), p)| Verb::Cubic(c1, c2, p)),
        ("close", _) => Some(Verb::Close),
        ("edge", Some(name)) => match cutting.edges.iter().position(|e| e == name) {
            Some(i) => Some(Verb::Edge(i)),
            None => {
                let mut d = Diagnostic::new(Code::EPat001, c.span, format!("panel `{}` has no edge `{}`", cutting.panel, crate::diag::clip(name)))
                    .expected(name_list(&cutting.edges));
                let names: Vec<&str> = cutting.edges.iter().map(String::as_str).collect();
                if let Some(hit) = suggest(name, &names) {
                    d = d.did_you_mean(format!("`{hit}`"));
                }
                return Err(EvalStop::Diag(Box::new(d.fix("declare the edge in `panel NAME(edges…)`, or name one that is declared."))));
            }
        },
        _ => None,
    };
    let Some(verb) = verb else { return Err(shape) };
    if cutting.verbs.len() >= limits::PATTERN_PANEL_VERBS {
        return Err(EvalStop::Diag(Box::new(Diagnostic::new(
            Code::EPat006,
            c.span,
            format!("panel `{}` has more than {} path verbs", cutting.panel, limits::PATTERN_PANEL_VERBS),
        ))));
    }
    cutting.verbs.push((verb, c.span));
    cut.points += verb.points();
    if cut.points > cut.max_points {
        return Err(EvalStop::Diag(Box::new(Diagnostic::new(
            Code::EPat006,
            c.span,
            format!("the pattern has more than {} path points", cut.max_points),
        ))));
    }
    Ok(())
}

/// The pattern items of a checked program.
struct Items<'a> {
    garments: Vec<(&'a Item, &'a PetBlock)>,
    cloths: Vec<&'a PetBlock>,
    panels: Vec<&'a PanelDecl>,
    seams: Vec<(&'a Item, &'a SeamDecl)>,
    pins: Vec<(&'a Item, &'a PinDecl)>,
}

impl<'a> Items<'a> {
    fn of(ch: &Checked<'a>) -> Items<'a> {
        let mut it = Items { garments: vec![], cloths: vec![], panels: vec![], seams: vec![], pins: vec![] };
        for item in &ch.file.items {
            let ItemKind::Pet(pet) = &item.kind else { continue };
            match pet {
                PetItem::Block(b) if b.head.node == PetHead::Garment => it.garments.push((item, b)),
                PetItem::Block(b) if b.head.node == PetHead::Cloth => it.cloths.push(b),
                PetItem::Block(_) => {}
                PetItem::Panel(p) => it.panels.push(p),
                PetItem::Seam(s) => it.seams.push((item, s)),
                PetItem::Pin(p) => it.pins.push((item, p)),
            }
        }
        it
    }
}

/// `garment { }` (§3.2): read before anything runs, since `for` decides
/// which cats run. No field takes a slot.
struct Head {
    name: String,
    slot: Slot,
    cats: For,
    regions: Vec<String>,
}

const GARMENT_KEYS: [&str; 4] = ["name", "slot", "for", "regions"];
const CLOTH_KEYS: [&str; 5] = ["preset", "weight", "stretch", "bend", "thickness"];

/// The pattern of every cat `garment.for` names that `bodies` measures, in
/// `for` order; `None` when an error was reported. Without bodies only the
/// pattern's structure is checked (the cuts need a cat's measurements).
pub(crate) fn build(ch: &Checked<'_>, params: &ParamOverrides, bodies: &[Measures], sink: &mut Sink) -> Option<Vec<Pattern>> {
    let items = Items::of(ch);
    let mut errs: Vec<Diagnostic> = Vec::new();
    let head = head(ch, &items, &mut errs);
    let topology = head.as_ref().map(|h| topology(&items, h.slot, &mut errs));
    let (Some(head), Some(Some((seams, pins)))) = (head, topology) else {
        return report(sink, errs);
    };
    if !errs.is_empty() {
        return report(sink, errs);
    }
    let fuel = ch.profile.budgets.fuel_view.expect("the `pet.pattern` profile budgets the fuel of one cat's run");
    let budget = Budget { fuel: u64::from(fuel), work_bytes: limits::WORK_BYTES };
    let max_points = ch.profile.budgets.path_points as usize;
    let mut out = Vec::new();
    for &cat in head.cats.cats() {
        let Some(body) = bodies.iter().find(|b| b.cat == cat) else { continue };
        match run_cat(ch, params, budget, Cut::new(*body, max_points), &head, &items, &seams, &pins) {
            Ok(p) => out.push(p),
            Err(errs) => return report(sink, errs),
        }
    }
    Some(out)
}

fn report<T>(sink: &mut Sink, errs: Vec<Diagnostic>) -> Option<T> {
    for d in errs {
        sink.push(d);
    }
    None
}

fn head(ch: &Checked<'_>, items: &Items<'_>, errs: &mut Vec<Diagnostic>) -> Option<Head> {
    let source = ch.source;
    let b = match items.garments.as_slice() {
        [(_, b)] => *b,
        [] => {
            errs.push(
                Diagnostic::new(Code::EPat008, ch.file.header.span, "a pattern needs its `garment { }` block")
                    .fix("add `garment { name: \"…\"  slot: …  for: …  regions: … }`."),
            );
            return None;
        }
        [_, (second, _), ..] => {
            errs.push(Diagnostic::new(Code::EPat008, second.span, "a pattern has exactly one `garment { }` block"));
            return None;
        }
    };
    unknown_keys(&b.entries, &GARMENT_KEYS, Code::EPat008, "`garment`", errs);
    let need = |key: &str, errs: &mut Vec<Diagnostic>| {
        let e = b.entry(key);
        if e.is_none() {
            errs.push(Diagnostic::new(Code::EPat008, b.head.span, format!("`garment` needs `{key}:`")));
        }
        e
    };
    let name = need("name", errs).and_then(|e| {
        let text = syntax::quoted(source, &e.value).filter(|t| t.chars().count() <= limits::OUTFIT_NAME_GLYPHS);
        if text.is_none() {
            errs.push(
                Diagnostic::new(Code::EPat008, e.value.span, "`name` is a string of at most 16 glyphs")
                    .expected("`\"…\"`"),
            );
        }
        text
    });
    let slot = need("slot", errs).and_then(|e| {
        let slot = syntax::one(source, &e.value).and_then(|(w, _)| Slot::from_name(w));
        if slot.is_none() {
            let names: Vec<&str> = Slot::ALL.iter().map(|s| s.name()).collect();
            errs.push(Diagnostic::new(Code::EPat008, e.value.span, "unknown `slot`").expected(name_list(&names)));
        }
        slot
    });
    let cats = need("for", errs).and_then(|e| for_value(source, e, Code::EPat008, errs));
    let regions = need("regions", errs).and_then(|e| {
        let words = syntax::raw_words(source, &e.value);
        let names: Option<Vec<String>> =
            words.iter().map(|w| w.filter(|(t, _)| syntax::is_ident(t)).map(|(t, _)| t.to_string())).collect();
        let fits = names.as_ref().is_some_and(|n| {
            (1..=limits::PATTERN_REGIONS).contains(&n.len()) && n.iter().enumerate().all(|(i, r)| !n[..i].contains(r))
        });
        if !fits {
            errs.push(
                Diagnostic::new(Code::EPat008, e.value.span, "`regions` names 1 to 6 different regions")
                    .expected("names separated by spaces, as `shell hood lining`"),
            );
        }
        names.filter(|_| fits)
    });
    Some(Head { name: name?, slot: slot?, cats: cats?, regions: regions? })
}

/// `for: mimimo | momo | both` (PET_OUTFIT §1.5).
pub(crate) fn for_value(source: &str, e: &PetEntry, code: Code, errs: &mut Vec<Diagnostic>) -> Option<For> {
    let f = syntax::one(source, &e.value).and_then(|(w, _)| For::from_name(w));
    if f.is_none() {
        let names: Vec<&str> = For::ALL.iter().map(|f| f.name()).collect();
        errs.push(Diagnostic::new(code, e.value.span, "unknown `for`").expected(name_list(&names)));
    }
    f
}

pub(crate) fn unknown_keys(entries: &[PetEntry], keys: &[&str], code: Code, what: &str, errs: &mut Vec<Diagnostic>) {
    for (i, e) in entries.iter().enumerate() {
        if !keys.contains(&e.key.name.as_str()) {
            let mut d = Diagnostic::new(code, e.key.span, format!("{what} has no field `{}`", crate::diag::clip(&e.key.name)))
                .expected(name_list(keys));
            if let Some(hit) = suggest(&e.key.name, keys) {
                d = d.did_you_mean(format!("`{hit}`"));
            }
            errs.push(d);
        } else if entries[..i].iter().any(|x| x.key.name == e.key.name) {
            errs.push(Diagnostic::new(Code::ENam003, e.key.span, format!("`{}` is written twice", e.key.name)));
        }
    }
}

/// Names, counts, seams and pins: everything that does not depend on the
/// cat (§3.2, §3.6, §3.7).
fn topology(items: &Items<'_>, slot: Slot, errs: &mut Vec<Diagnostic>) -> Option<(Vec<Seam>, Vec<Pin>)> {
    let before = errs.len();
    for (i, c) in items.cloths.iter().enumerate() {
        if let Some(name) = &c.name {
            if items.cloths[..i].iter().any(|x| x.name.as_ref().is_some_and(|n| n.name == name.name)) {
                errs.push(Diagnostic::new(Code::ENam003, name.span, format!("there are two cloths `{}`", name.name)));
            }
        }
    }
    if let Some(p) = items.panels.get(limits::PATTERN_PANELS) {
        errs.push(Diagnostic::new(Code::EPat006, p.name.span, format!("a pattern has at most {} panels", limits::PATTERN_PANELS)));
    }
    for (i, p) in items.panels.iter().enumerate() {
        if items.panels[..i].iter().any(|x| x.name.name == p.name.name) {
            errs.push(Diagnostic::new(Code::ENam003, p.name.span, format!("there are two panels `{}`", p.name.name)));
        }
        if !(1..=limits::PATTERN_PANEL_EDGES).contains(&p.edges.len()) {
            errs.push(Diagnostic::new(Code::EPat006, p.name.span, format!("panel `{}` declares 1 to 24 edges", p.name.name)));
        }
        for (k, e) in p.edges.iter().enumerate() {
            if p.edges[..k].iter().any(|x| x.name == e.name) {
                errs.push(Diagnostic::new(Code::ENam003, e.span, format!("panel `{}` declares edge `{}` twice", p.name.name, e.name)));
            }
        }
    }
    if let Some((item, _)) = items.seams.get(limits::PATTERN_SEAMS) {
        errs.push(Diagnostic::new(Code::EPat006, item.span, format!("a pattern has at most {} seams", limits::PATTERN_SEAMS)));
    }
    if let Some((item, _)) = items.pins.get(limits::PATTERN_PINS) {
        errs.push(Diagnostic::new(Code::EPat006, item.span, format!("a pattern has at most {} pins", limits::PATTERN_PINS)));
    }
    let mut seams = Vec::new();
    let mut used: Vec<(EdgeAt, Span)> = Vec::new();
    for (item, s) in &items.seams {
        let (a, b) = (edge_at(items, &s.a, errs), edge_at(items, &s.b, errs));
        let gather = s.gather.as_ref().map_or(1.0, |g| g.node);
        if let Some(g) = s.gather.as_ref().filter(|g| !(GATHER.0..=GATHER.1).contains(&g.node)) {
            errs.push(Diagnostic::new(Code::EPat004, g.span, "`gather` is from 1 to 2").expected("a number in 1..2"));
        }
        let (Some(a), Some(b)) = (a, b) else { continue };
        if a == b {
            errs.push(Diagnostic::new(Code::EPat010, item.span, "a seam joins an edge to itself").fix("sew two different edges."));
            continue;
        }
        for (at, r) in [(a, &s.a), (b, &s.b)] {
            if used.iter().any(|(u, _)| *u == at) {
                errs.push(
                    Diagnostic::new(Code::EPat005, r.span(), format!("edge `{}.{}` is in two seams", r.panel.name, r.edge.name))
                        .fix("an edge belongs to one seam; split it into two edges with `path.edge` to sew it twice."),
                );
            }
            used.push((at, r.span()));
        }
        seams.push(Seam { a, b, gather, flip: s.flip });
    }
    let mut pins = Vec::new();
    for (_, p) in &items.pins {
        let Some(at) = edge_at(items, &p.edge, errs) else { continue };
        match slot.pin_bones().iter().find(|b| **b == p.bone.name) {
            Some(bone) => pins.push(Pin { at, bone }),
            None => errs.push(
                Diagnostic::new(Code::EPat003, p.bone.span, format!("a `{}` garment cannot be pinned to `{}`", slot.name(), crate::diag::clip(&p.bone.name)))
                    .expected(name_list(slot.pin_bones())),
            ),
        }
    }
    if errs.len() == before {
        connected(items, &seams, errs);
    }
    (errs.len() == before).then_some((seams, pins))
}

fn edge_at(items: &Items<'_>, r: &EdgeRef, errs: &mut Vec<Diagnostic>) -> Option<EdgeAt> {
    let Some(pi) = items.panels.iter().position(|p| p.name.name == r.panel.name) else {
        let names: Vec<&str> = items.panels.iter().map(|p| p.name.name.as_str()).collect();
        errs.push(Diagnostic::new(Code::EPat003, r.panel.span, format!("unknown panel `{}`", crate::diag::clip(&r.panel.name))).expected(name_list(&names)));
        return None;
    };
    let panel = items.panels[pi];
    let Some(ei) = panel.edges.iter().position(|e| e.name == r.edge.name) else {
        let names: Vec<&str> = panel.edges.iter().map(|e| e.name.as_str()).collect();
        errs.push(
            Diagnostic::new(Code::EPat003, r.edge.span, format!("panel `{}` has no edge `{}`", panel.name.name, crate::diag::clip(&r.edge.name)))
                .expected(name_list(&names)),
        );
        return None;
    };
    Some(EdgeAt { panel: u8::try_from(pi).ok()?, edge: u8::try_from(ei).ok()? })
}

/// Every panel is sewn, directly or not, to every other (`E-PAT-010`).
fn connected(items: &Items<'_>, seams: &[Seam], errs: &mut Vec<Diagnostic>) {
    let n = items.panels.len();
    let mut group: Vec<usize> = (0..n).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for s in seams {
        let (a, b) = (root(&mut group, usize::from(s.a.panel)), root(&mut group, usize::from(s.b.panel)));
        group[a.max(b)] = a.min(b);
    }
    if let Some(i) = (0..n).find(|&i| root(&mut group, i) != root(&mut group, 0)) {
        let p = items.panels[i];
        errs.push(
            Diagnostic::new(Code::EPat010, p.name.span, format!("panel `{}` is not sewn to the rest of the garment", p.name.name))
                .fix(format!("add a `seam` between an edge of `{}` and an edge of a panel that is sewn in.", p.name.name)),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn run_cat(
    ch: &Checked<'_>,
    params: &ParamOverrides,
    budget: Budget,
    cut: Cut,
    head: &Head,
    items: &Items<'_>,
    seams: &[Seam],
    pins: &[Pin],
) -> Result<Pattern, Vec<Diagnostic>> {
    let cat = cut.body.cat;
    let mut run = Run::new(ch, params, budget, Some(cut)).map_err(|d| vec![*d])?;
    let mut errs = Vec::new();
    let mut cloths = Vec::new();
    for b in &items.cloths {
        if let Some(c) = cloth(&mut run, b, head.slot, &mut errs)? {
            cloths.push(c);
        }
    }
    let mut panels = Vec::new();
    for p in &items.panels {
        if let Some(panel) = panel(&mut run, p, head, &items.cloths, &mut errs)? {
            panels.push(panel);
        }
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    for (s, (item, _)) in seams.iter().zip(&items.seams) {
        let la = panels[usize::from(s.a.panel)].edges[usize::from(s.a.edge)].length_cm;
        let lb = panels[usize::from(s.b.panel)].edges[usize::from(s.b.edge)].length_cm;
        let want = lb * s.gather;
        if (la - want).abs() > SEAM_TOLERANCE * want {
            let cat = cat.name();
            errs.push(
                Diagnostic::new(
                    Code::EPat004,
                    item.span,
                    format!(
                        "on {cat} the first edge is {} cm and the second {} cm{}; they differ by more than 2 %",
                        round2(la),
                        round2(lb),
                        if s.gather == 1.0 { String::new() } else { format!(" × gather {}", s.gather) }
                    ),
                )
                .fix(format!("make the edges equal, or write `gather {}` to gather the first edge onto the second.", round2(la / lb))),
            );
        }
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    Ok(Pattern {
        cat,
        name: head.name.clone(),
        slot: head.slot,
        cats: head.cats,
        regions: head.regions.clone(),
        cloths,
        panels,
        seams: seams.to_vec(),
        pins: pins.to_vec(),
    })
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// The single number a line holds, in `range` (`code` otherwise).
fn number_in(run: &mut Run<'_, '_>, e: &PetEntry, range: (f64, f64), code: Code, errs: &mut Vec<Diagnostic>) -> Result<Option<f64>, Vec<Diagnostic>> {
    let toks = run.line(&e.value).map_err(|d| vec![*d])?;
    let v = match toks.as_slice() {
        [Tok { text, .. }] => syntax::number(text),
        _ => None,
    };
    match v {
        Some(v) if (range.0..=range.1).contains(&v) => Ok(Some(v)),
        _ => {
            errs.push(
                Diagnostic::new(code, e.value.span, format!("`{}` is a number from {} to {}", e.key.name, range.0, range.1))
                    .expected(format!("{}..{}", range.0, range.1)),
            );
            Ok(None)
        }
    }
}

/// `cloth NAME { }` (§3.2, §3.4, `E-PAT-009`).
fn cloth(run: &mut Run<'_, '_>, b: &PetBlock, slot: Slot, errs: &mut Vec<Diagnostic>) -> Result<Option<Cloth>, Vec<Diagnostic>> {
    let source = run.m.ch.source;
    let before = errs.len();
    unknown_keys(&b.entries, &CLOTH_KEYS, Code::EPat009, "`cloth`", errs);
    let Some(name) = &b.name else { return Ok(None) };
    let preset = match b.entry("preset") {
        None => {
            errs.push(Diagnostic::new(Code::EPat009, name.span, format!("cloth `{}` needs `preset:`", name.name)));
            None
        }
        Some(e) => {
            let names: Vec<&str> = PRESETS.iter().map(|r| r.name).collect();
            match syntax::one(source, &e.value).and_then(|(w, _)| PRESETS.iter().find(|r| r.name == w)) {
                None => {
                    errs.push(Diagnostic::new(Code::EPat009, e.value.span, "unknown `preset`").expected(name_list(&names)));
                    None
                }
                Some(row) if !row.slots.contains(&slot) => {
                    let slots: Vec<&str> = row.slots.iter().map(|s| s.name()).collect();
                    errs.push(
                        Diagnostic::new(Code::EPat009, e.value.span, format!("`{}` cannot be used for a `{}` garment", row.name, slot.name()))
                            .expected(format!("a garment whose slot is {}", name_list(&slots))),
                    );
                    None
                }
                Some(row) => Some(row),
            }
        }
    };
    let mut get = |key: &str, range: (f64, f64)| -> Result<Option<f64>, Vec<Diagnostic>> {
        match b.entry(key) {
            Some(e) => number_in(run, e, range, Code::EPat009, errs),
            None => Ok(None),
        }
    };
    let weight = get("weight", WEIGHT_GSM)?;
    let stretch = get("stretch", (0.0, 1.0))?;
    let bend = get("bend", (0.0, 1.0))?;
    let thickness = get("thickness", THICKNESS_MM)?;
    let Some(row) = preset.filter(|_| errs.len() == before) else { return Ok(None) };
    let lerp = |(lo, hi): (f64, f64), t: f64| lo + (hi - lo) * t;
    Ok(Some(Cloth {
        name: name.name.clone(),
        preset: row.preset,
        weight_gsm: weight.unwrap_or(row.weight_gsm),
        stretch: stretch.map(|t| lerp(row.stretch, t)),
        bend: bend.map(|t| lerp(row.bend, t)),
        thickness_mm: thickness,
    }))
}

/// `panel NAME(edges…) { … }`: its lines, then its program, then its
/// outline (§3.2, `E-PAT-001`, `E-PAT-002`, `E-PAT-006`, `E-PAT-008`).
fn panel(
    run: &mut Run<'_, '_>,
    p: &PanelDecl,
    head: &Head,
    cloths: &[&PetBlock],
    errs: &mut Vec<Diagnostic>,
) -> Result<Option<Panel>, Vec<Diagnostic>> {
    let source = run.m.ch.source;
    let before = errs.len();
    let region_of = |key: &str, errs: &mut Vec<Diagnostic>| -> Option<u8> {
        let e = p.entries.iter().find(|e| e.key.name == key)?;
        let found = syntax::one(source, &e.value).and_then(|(w, _)| head.regions.iter().position(|r| r == w));
        if found.is_none() {
            errs.push(Diagnostic::new(Code::EPat008, e.value.span, format!("`{key}` names one of the garment's regions")).expected(name_list(&head.regions)));
        }
        found.and_then(|i| u8::try_from(i).ok())
    };
    let region = region_of("region", errs);
    let inside = region_of("inside", errs);
    let cloth = p.entries.iter().find(|e| e.key.name == "cloth").and_then(|e| {
        let names: Vec<&str> = cloths.iter().filter_map(|c| c.name.as_ref().map(|n| n.name.as_str())).collect();
        let found = syntax::one(source, &e.value).and_then(|(w, _)| names.iter().position(|n| *n == w));
        if found.is_none() {
            errs.push(Diagnostic::new(Code::EPat008, e.value.span, "`cloth` names a `cloth` block").expected(name_list(&names)));
        }
        found.and_then(|i| u8::try_from(i).ok())
    });
    let mut place = None;
    if let Some(e) = p.entries.iter().find(|e| e.key.name == "place") {
        let toks = run.line(&e.value).map_err(|d| vec![*d])?;
        place = placement(&toks);
        if place.is_none() {
            errs.push(
                Diagnostic::new(Code::EPat008, e.value.span, "`place` is a placement name, then `at U V turn DEG` with U and V in 0..1")
                    .expected(format!("one of {}", name_list(&MOUNTS))),
            );
        }
    }
    for key in ["region", "cloth", "place"] {
        if !p.entries.iter().any(|e| e.key.name == key) {
            errs.push(Diagnostic::new(Code::EPat008, p.name.span, format!("panel `{}` needs `{key}:`", p.name.name)));
        }
    }
    let edges: Vec<String> = p.edges.iter().map(|e| e.name.clone()).collect();
    let cut = run.m.cut.as_mut().expect("a pattern runs with a `Cut`");
    cut.cutting = Some(Cutting { panel: p.name.name.clone(), edges, verbs: Vec::new() });
    run.m.block(&p.body).map_err(|s| vec![*run.report(s)])?;
    let cutting = run.m.cut.as_mut().and_then(|c| c.cutting.take()).expect("the panel being cut is still set");
    let outline = trace(p, cutting, errs);
    let (Some(region), Some(cloth), Some(place), Some((start, edges, area))) = (region, cloth, place, outline) else {
        return Ok(None);
    };
    if area > head.slot.panel_area_cm2() {
        errs.push(Diagnostic::new(
            Code::EPat006,
            p.name.span,
            format!("panel `{}` is {} cm²; a `{}` panel is at most {} cm²", p.name.name, round2(area), head.slot.name(), head.slot.panel_area_cm2()),
        ));
    }
    if errs.len() != before {
        return Ok(None);
    }
    Ok(Some(Panel { name: p.name.name.clone(), region, inside: inside.unwrap_or(region), cloth, place, start, edges, area_cm2: area }))
}

/// `MOUNT at U V turn DEG`.
fn placement(toks: &[Tok]) -> Option<Placement> {
    let [mount, at, u, v, turn, deg] = toks else { return None };
    if at.text != "at" || turn.text != "turn" {
        return None;
    }
    let mount = u8::try_from(MOUNTS.iter().position(|m| *m == mount.text)?).ok()?;
    let (u, v) = (syntax::number(&u.text)?, syntax::number(&v.text)?);
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return None;
    }
    Some(Placement { mount, u, v, turn_deg: syntax::number(&deg.text)? })
}

/// The recorded verbs as one closed outline: the edges' segments, the
/// start point and the area.
fn trace(p: &PanelDecl, cutting: Cutting, errs: &mut Vec<Diagnostic>) -> Option<(P, Vec<Edge>, f64)> {
    let bad = |span: Span, message: String| Diagnostic::new(Code::EPat001, span, message);
    let mut verbs = cutting.verbs.into_iter();
    let start = match verbs.next() {
        Some((Verb::Move(at), _)) => at,
        Some((_, span)) => {
            errs.push(bad(span, format!("panel `{}` must start with `path.move`", p.name.name)));
            return None;
        }
        None => {
            errs.push(bad(p.name.span, format!("panel `{}` draws nothing", p.name.name)).fix("draw the outline with `path.move`, `path.edge`, segments and `path.close()`."));
            return None;
        }
    };
    let mut segs: Vec<Vec<Seg>> = vec![Vec::new(); p.edges.len()];
    let mut drawn: Vec<Seg> = Vec::new();
    let mut started = vec![false; p.edges.len()];
    let (mut at, mut current, mut closed) = (start, None::<usize>, false);
    for (verb, span) in verbs {
        if closed {
            errs.push(bad(span, "`path.close()` is the last verb of a panel".into()));
            return None;
        }
        let seg = match verb {
            Verb::Move(_) => {
                errs.push(bad(span, format!("panel `{}` has exactly one `path.move`", p.name.name)));
                return None;
            }
            Verb::Edge(i) => {
                if started[i] {
                    errs.push(bad(span, format!("edge `{}` is drawn twice; an edge is one run of segments", p.edges[i].name)));
                    return None;
                }
                started[i] = true;
                current = Some(i);
                continue;
            }
            Verb::Line(to) => Seg::Line { from: at, to },
            Verb::Quad(c, to) => Seg::Quad { from: at, c, to },
            Verb::Cubic(c1, c2, to) => Seg::Cubic { from: at, c1, c2, to },
            Verb::Close => {
                closed = true;
                if at == start {
                    continue;
                }
                Seg::Line { from: at, to: start }
            }
        };
        let Some(i) = current else {
            errs.push(bad(span, "`path.edge(NAME)` comes before the first segment".into()));
            return None;
        };
        segs[i].push(seg);
        drawn.push(seg);
        at = seg.to();
    }
    if !closed {
        errs.push(bad(p.name.span, format!("panel `{}` is not closed", p.name.name)).fix("end the outline with `path.close()`."));
        return None;
    }
    if let Some(e) = p.edges.iter().zip(&segs).find_map(|(e, s)| s.is_empty().then_some(e)) {
        errs.push(bad(e.span, format!("edge `{}` has no segments", e.name)).fix("call `path.edge` for it, then draw at least one segment."));
        return None;
    }
    let area = match geom::outline(start, &drawn) {
        Outline::Simple(area) => area,
        Outline::Degenerate => {
            errs.push(Diagnostic::new(Code::EPat002, p.name.span, format!("panel `{}` has no area", p.name.name)));
            return None;
        }
        Outline::Crosses(q) => {
            errs.push(
                Diagnostic::new(Code::EPat002, p.name.span, format!("panel `{}` crosses itself near ({}, {}) cm", p.name.name, round2(q[0]), round2(q[1])))
                    .fix("move the points so the outline does not cross or touch itself."),
            );
            return None;
        }
    };
    let edges = p
        .edges
        .iter()
        .zip(segs)
        .map(|(e, s)| Edge { name: e.name.clone(), length_cm: geom::length(&s), segs: s })
        .collect();
    Some((start, edges, area))
}
