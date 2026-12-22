//! `pet.outfit` (PET_OUTFIT §2): after the generic check (§2.4 step 1) the
//! lines are evaluated and checked in the order of §2.4, giving the
//! [`Outfit`] that `MOF1` encodes.

use super::gar::GarInfo;
use super::pattern::{for_value, unknown_keys};
use super::run::Run;
use super::syntax::{self, Tok};
use super::tables::{For, Garment, Slot};
use crate::ast::{ItemKind, PetBlock, PetItem};
use crate::check::{name_list, Checked, Global};
use crate::diag::{suggest, Code, Diagnostic, Sink};
use crate::fold::{Budget, ParamOverrides, Value};
use crate::lex::PetHead;
use crate::limits;
use crate::span::Span;

/// How a fabric answers the room's toon light (§2.2); the discriminant is
/// its `MOF1` byte.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Response {
    Matte,
    Satin,
    Knit,
    Felt,
    Leather,
    Vinyl,
    Lace,
}

impl Response {
    pub const ALL: [Response; 7] =
        [Response::Matte, Response::Satin, Response::Knit, Response::Felt, Response::Leather, Response::Vinyl, Response::Lace];

    pub const fn name(self) -> &'static str {
        match self {
            Response::Matte => "matte",
            Response::Satin => "satin",
            Response::Knit => "knit",
            Response::Felt => "felt",
            Response::Leather => "leather",
            Response::Vinyl => "vinyl",
            Response::Lace => "lace",
        }
    }
}

/// A compiled outfit: every value already in its `MOF1` integer form.
#[derive(Clone, Debug, PartialEq)]
pub struct Outfit {
    pub name: String,
    pub cats: For,
    /// `cart { set }`, a wardrobe set id 128..191.
    pub set: Option<u16>,
    /// One per `wear`, by slot id.
    pub layers: Vec<Layer>,
    /// In source order; [`Layer::fabrics`] indexes them.
    pub fabrics: Vec<Fabric>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Base {
    /// A `GARMENTS.toml` row.
    Id(u16),
    /// A baked `pet.pattern` garment: its `MGA1` SHA-256.
    Gar([u8; 32]),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layer {
    pub slot: Slot,
    pub base: Base,
    /// Blend-shape weights in the garment's param order, 0..1 as
    /// 0..=65535; unwritten params at their rest value, zero past the last.
    pub weights: [u16; 6],
    /// The fabric of each region, in the garment's region order.
    pub fabrics: Vec<u8>,
    /// 0..1 as 0..=65535; `None` when not written (the room keeps the
    /// garment's own stiffness).
    pub sway: Option<u16>,
    pub print: Option<Print>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Print {
    /// The `img:` content hash.
    pub image: [u8; 32],
    /// Index into the garment's regions.
    pub region: u8,
    /// cm × 100.
    pub scale: u16,
    /// cm × 100.
    pub offset: [i16; 2],
    /// degrees × 10.
    pub rotate: i16,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fabric {
    pub name: String,
    pub response: Response,
    /// 0..1 as 0..=65535.
    pub shade: u16,
    /// `None`: the room derives it from the mean colour (§2.2).
    pub edge: Option<[u8; 4]>,
    /// Relief depth in µm; 0 without `relief`.
    pub depth: u16,
    /// The bound functions, by index into the checked program's functions.
    pub color_fn: usize,
    pub relief_fn: Option<usize>,
    /// Godot shading-language text (§2.5). Empty until the `Target::Godot`
    /// emitter lands (mew-outfit-godot); the room then has no fabric.
    pub godot: String,
}

const SHADE: (f64, f64) = (0.35, 0.9);
const DEPTH_MM: (f64, f64) = (0.1, 1.5);
const UNIT: (f64, f64) = (0.0, 1.0);
// The print transform's ranges are not in PET_OUTFIT §2.2; these keep it on
// a cat-sized garment and inside the `MOF1` integer fields.
const PRINT_SCALE_CM: (f64, f64) = (0.5, 20.0);
const PRINT_OFFSET_CM: (f64, f64) = (-30.0, 30.0);
const PRINT_ROTATE_DEG: (f64, f64) = (-180.0, 180.0);
/// Per-item budget of a baked garment (§2.7); first-party rows passed the
/// gate already.
const ITEM_TRIS: u32 = 4000;
const SMALL_ITEM_TRIS: u32 = 1500;
const ITEM_VERTS: u32 = 3000;
const ITEM_SPRINGS: u8 = 4;
const ITEM_SPRING_BONES: u8 = 4;
const ITEM_BYTES: u32 = 1024 * 1024;

const OUTFIT_KEYS: [&str; 2] = ["name", "for"];
const FABRIC_KEYS: [&str; 5] = ["color", "relief", "response", "shade", "edge"];
const WEAR_KEYS: [&str; 4] = ["base", "shape", "sway", "print"];

/// What a `wear` stands on: a library row or a baked garment.
enum Worn<'g> {
    Row(&'static Garment),
    Gar(&'g GarInfo),
}

impl Worn<'_> {
    fn slot(&self) -> Slot {
        match self {
            Worn::Row(g) => g.slot,
            Worn::Gar(g) => g.slot,
        }
    }

    fn regions(&self) -> Vec<(&str, bool)> {
        match self {
            Worn::Row(g) => g.regions.iter().map(|r| (r.name, r.print)).collect(),
            Worn::Gar(g) => g.regions.iter().map(|r| (r.as_str(), true)).collect(),
        }
    }
}

/// The outfit; `None` when an error was reported.
pub(crate) fn build(ch: &Checked<'_>, params: &ParamOverrides, gars: &[GarInfo], sink: &mut Sink) -> Option<Outfit> {
    let mut errs = Vec::new();
    let outfit = match Run::new(ch, params, Budget::COMPILE, None) {
        Ok(mut run) => build_in(&mut run, gars, &mut errs),
        Err(d) => {
            errs.push(*d);
            None
        }
    };
    for d in errs {
        sink.push(d);
    }
    outfit
}

fn blocks<'a>(ch: &Checked<'a>, head: PetHead) -> Vec<(Span, &'a PetBlock)> {
    ch.file
        .items
        .iter()
        .filter_map(|item| match &item.kind {
            ItemKind::Pet(PetItem::Block(b)) if b.head.node == head => Some((item.span, b)),
            _ => None,
        })
        .collect()
}

fn build_in(run: &mut Run<'_, '_>, gars: &[GarInfo], errs: &mut Vec<Diagnostic>) -> Option<Outfit> {
    let ch = run.m.ch;
    let source = ch.source;
    // §2.4 step 2.
    let head = match blocks(ch, PetHead::Outfit).as_slice() {
        [(_, b)] => Some(*b),
        [] => {
            errs.push(
                Diagnostic::new(Code::EOut009, ch.file.header.span, "an outfit needs its `outfit { }` block")
                    .fix("add `outfit { name: \"…\"  for: both }`."),
            );
            None
        }
        [_, (span, _), ..] => {
            errs.push(Diagnostic::new(Code::EOut009, *span, "an outfit has exactly one `outfit { }` block"));
            None
        }
    };
    let (mut name, mut cats) = (None, None);
    if let Some(b) = head {
        unknown_keys(&b.entries, &OUTFIT_KEYS, Code::EOut009, "`outfit`", errs);
        match b.entry("name") {
            Some(e) => {
                name = syntax::quoted(source, &e.value).filter(|t| t.chars().count() <= limits::OUTFIT_NAME_GLYPHS);
                if name.is_none() {
                    errs.push(Diagnostic::new(Code::EOut009, e.value.span, "`name` is a string of at most 16 glyphs").expected("`\"…\"`"));
                }
            }
            None => errs.push(Diagnostic::new(Code::EOut009, b.head.span, "`outfit` needs `name:`")),
        }
        match b.entry("for") {
            Some(e) => cats = for_value(source, e, Code::EOut009, errs),
            None => errs.push(Diagnostic::new(Code::EOut009, b.head.span, "`outfit` needs `for:`")),
        }
    }
    let fabrics = fabrics(run, errs);
    let fabric_names: Vec<&str> = fabrics.iter().map(|f| f.name.as_str()).collect();
    // §2.4 steps 3, 4 and 6.
    let wears = blocks(ch, PetHead::Wear);
    if !(1..=limits::OUTFIT_WEARS).contains(&wears.len()) {
        let span = wears.get(limits::OUTFIT_WEARS).map_or(ch.file.header.span, |(s, _)| *s);
        errs.push(Diagnostic::new(Code::EOut009, span, format!("an outfit has 1 to 6 `wear` blocks, found {}", wears.len())));
    }
    let mut layers: Vec<(Layer, Worn<'_>, Span)> = Vec::new();
    let mut prints = 0usize;
    for (span, b) in &wears {
        let Some(layer) = wear(run, b, cats, gars, &fabric_names, &mut prints, errs) else { continue };
        if layers.iter().any(|(l, _, _)| l.slot == layer.0.slot) {
            errs.push(
                Diagnostic::new(Code::EOut004, b.head.span, format!("two garments in the `{}` slot", layer.0.slot.name()))
                    .fix("wear one garment per slot; remove one of the two `wear` blocks."),
            );
            continue;
        }
        layers.push((layer.0, layer.1, *span));
    }
    stacks(&layers, errs);
    if !errs.is_empty() {
        return None;
    }
    let mut layers: Vec<Layer> = layers.into_iter().map(|(l, _, _)| l).collect();
    layers.sort_by_key(|l| l.slot);
    Some(Outfit { name: name?, cats: cats?, set: ch.cart.set, layers, fabrics })
}

/// §2.4 step 4: `outer` over `body` and `neck` over `outer` must be listed
/// as compatible by the gate. A stack with a baked garment is not in the
/// table; the baker's band check keeps it clip-free (§1.5).
fn stacks(layers: &[(Layer, Worn<'_>, Span)], errs: &mut Vec<Diagnostic>) {
    let row = |slot: Slot| {
        layers.iter().find_map(|(l, w, span)| match w {
            Worn::Row(g) if l.slot == slot => Some((*g, *span)),
            _ => None,
        })
    };
    for (under, over) in [(Slot::Body, Slot::Outer), (Slot::Outer, Slot::Neck)] {
        let (Some((a, _)), Some((b, span))) = (row(under), row(over)) else { continue };
        if a.compatible.contains(&b.id) || b.compatible.contains(&a.id) {
            continue;
        }
        let fits: Vec<&str> = b.compatible.iter().filter_map(|id| Garment::by_id(*id)).filter(|g| g.slot == under).map(|g| g.name).collect();
        errs.push(
            Diagnostic::new(Code::EOut004, span, format!("`{}` is not tested over `{}`", b.name, a.name))
                .expected(if fits.is_empty() { format!("no `{}` garment is tested under `{}`", under.name(), b.name) } else { name_list(&fits) }),
        );
    }
}

/// §2.4 step 5: every `fabric`, in source order.
fn fabrics(run: &mut Run<'_, '_>, errs: &mut Vec<Diagnostic>) -> Vec<Fabric> {
    let ch = run.m.ch;
    let mut out = Vec::new();
    for (i, (_, b)) in blocks(ch, PetHead::Fabric).into_iter().enumerate() {
        let Some(name) = &b.name else { continue };
        if i == limits::OUTFIT_FABRICS {
            errs.push(Diagnostic::new(Code::EOut008, name.span, "an outfit has at most 4 fabrics").fix("reuse a fabric in several regions."));
        }
        if out.iter().any(|f: &Fabric| f.name == name.name) {
            errs.push(Diagnostic::new(Code::ENam003, name.span, format!("there are two fabrics `{}`", name.name)));
            continue;
        }
        if let Some(f) = fabric(run, b, &name.name, errs) {
            out.push(f);
        }
    }
    out
}

fn fabric(run: &mut Run<'_, '_>, b: &PetBlock, name: &str, errs: &mut Vec<Diagnostic>) -> Option<Fabric> {
    let ch = run.m.ch;
    let before = errs.len();
    unknown_keys(&b.entries, &FABRIC_KEYS, Code::EOut009, "`fabric`", errs);
    let function = |toks: &[Tok]| match toks.get(1).map(|t| ch.globals.names.get(&t.text)) {
        Some(Some(Global::Fn(i))) => Some(*i),
        _ => None,
    };
    let mut color_fn = None;
    match b.entry("color") {
        Some(e) => {
            let toks = line(run, &e.value, errs)?;
            color_fn = match toks.as_slice() {
                [u, _] if u.text == "use" => function(&toks),
                _ => None,
            };
            if color_fn.is_none() {
                errs.push(Diagnostic::new(Code::EOut009, e.value.span, "`color` binds a function").expected("`use FN`"));
            }
        }
        None => errs.push(Diagnostic::new(Code::EOut009, b.head.span, format!("fabric `{name}` needs `color: use FN`"))),
    }
    let (mut relief_fn, mut depth) = (None, 0u16);
    if let Some(e) = b.entry("relief") {
        let toks = line(run, &e.value, errs)?;
        match toks.as_slice() {
            [u, _, d, mm] if u.text == "use" && d.text == "depth" => {
                relief_fn = function(&toks);
                match syntax::number(&mm.text).filter(|v| in_range(*v, DEPTH_MM)) {
                    Some(v) => depth = (v * 1000.0).round() as u16,
                    None => errs.push(out_of_range(mm.span, "`depth`", DEPTH_MM, "mm")),
                }
            }
            _ => {}
        }
        if relief_fn.is_none() {
            errs.push(Diagnostic::new(Code::EOut009, e.value.span, "`relief` binds a function and a depth").expected("`use FN depth MM`"));
        }
    }
    let response = match b.entry("response") {
        Some(e) => {
            let r = syntax::one(ch.source, &e.value).and_then(|(w, _)| Response::ALL.into_iter().find(|r| r.name() == w));
            if r.is_none() {
                let names: Vec<&str> = Response::ALL.iter().map(|r| r.name()).collect();
                errs.push(Diagnostic::new(Code::EOut009, e.value.span, "unknown `response`").expected(name_list(&names)));
            }
            r
        }
        None => {
            errs.push(Diagnostic::new(Code::EOut009, b.head.span, format!("fabric `{name}` needs `response:`")));
            None
        }
    };
    let shade = match b.entry("shade") {
        Some(e) => single(run, e, SHADE, "", errs)?.map(q16),
        None => {
            errs.push(Diagnostic::new(Code::EOut009, b.head.span, format!("fabric `{name}` needs `shade:`")));
            None
        }
    };
    let mut edge = None;
    if let Some(e) = b.entry("edge") {
        let toks = line(run, &e.value, errs)?;
        edge = match toks.as_slice() {
            [t] => syntax::colour(&t.text),
            _ => None,
        };
        if edge.is_none() {
            errs.push(Diagnostic::new(Code::EOut006, e.value.span, "`edge` is one colour").expected("`#RRGGBB` or `#RRGGBBAA`"));
        }
    }
    if let Some(color) = color_fn {
        fuel(ch, b, name, color, relief_fn, errs);
    }
    if errs.len() != before {
        return None;
    }
    Some(Fabric {
        name: name.to_string(),
        response: response?,
        shade: shade?,
        edge,
        depth,
        color_fn: color_fn?,
        relief_fn,
        godot: String::new(),
    })
}

/// `E-OUT-007`: a fabric's two functions run for every pixel of it.
fn fuel(ch: &Checked<'_>, b: &PetBlock, name: &str, color: usize, relief: Option<usize>, errs: &mut Vec<Diagnostic>) {
    let (mut fuel, mut iters) = (0u64, 0u64);
    for f in std::iter::once(color).chain(relief) {
        let Some((f, i)) = crate::bound::shader_cost(ch, f) else { return };
        fuel = fuel.saturating_add(f);
        iters = iters.saturating_add(i);
    }
    if fuel > limits::FABRIC_FUEL || iters > limits::FABRIC_ITERATIONS {
        errs.push(
            Diagnostic::new(
                Code::EOut007,
                b.name.as_ref().map_or(b.head.span, |n| n.span),
                format!(
                    "fabric `{name}` worst case is {fuel} fuel and {iters} loop iterations per pixel; the limits are {} and {}",
                    limits::FABRIC_FUEL,
                    limits::FABRIC_ITERATIONS
                ),
            )
            .fix("lower the loop bounds or call fewer helpers in `color` and `relief`."),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn wear<'g>(
    run: &mut Run<'_, '_>,
    b: &PetBlock,
    cats: Option<For>,
    gars: &'g [GarInfo],
    fabrics: &[&str],
    prints: &mut usize,
    errs: &mut Vec<Diagnostic>,
) -> Option<(Layer, Worn<'g>)> {
    let ch = run.m.ch;
    let before = errs.len();
    let slot_name = b.name.as_ref()?;
    let Some(slot) = Slot::from_name(&slot_name.name) else {
        let names: Vec<&str> = Slot::ALL.iter().map(|s| s.name()).collect();
        errs.push(Diagnostic::new(Code::EOut002, slot_name.span, format!("unknown slot `{}`", crate::diag::clip(&slot_name.name))).expected(name_list(&names)));
        return None;
    };
    for (i, e) in b.entries.iter().enumerate() {
        if b.entries[..i].iter().any(|x| x.key.name == e.key.name) {
            errs.push(Diagnostic::new(Code::ENam003, e.key.span, format!("`{}` is written twice", e.key.name)));
        }
    }
    let Some(base) = b.entry("base") else {
        errs.push(Diagnostic::new(Code::EOut009, b.head.span, format!("`wear {}` needs `base:`", slot.name())));
        return None;
    };
    let worn = worn(ch.source, base, slot, gars, errs)?;
    if worn.slot() != slot {
        errs.push(
            Diagnostic::new(Code::EOut002, base.value.span, format!("this garment is worn in the `{}` slot, not `{}`", worn.slot().name(), slot.name()))
                .expected(format!("`wear {}`", worn.slot().name())),
        );
        return None;
    }
    let misfit = cats.filter(|&f| match &worn {
        Worn::Row(g) => !g.fits(f),
        Worn::Gar(g) => g.cats != For::Both && g.cats != f,
    });
    if let Some(f) = misfit {
        let rigs = match &worn {
            Worn::Row(g) => g.rigs.iter().map(|c| c.name()).collect::<Vec<_>>(),
            Worn::Gar(g) => g.cats.cats().iter().map(|c| c.name()).collect(),
        };
        errs.push(
            Diagnostic::new(Code::EOut002, base.value.span, format!("this garment does not fit every cat `for: {}` names", f.name()))
                .expected(format!("an outfit for {}", name_list(&rigs))),
        );
    }
    let weights = shape(run, b, &worn, errs)?;
    let sway = match b.entry("sway") {
        Some(e) => {
            let springs = match &worn {
                Worn::Row(g) => g.springs.len(),
                Worn::Gar(g) => usize::from(g.springs),
            };
            if springs == 0 {
                errs.push(Diagnostic::new(Code::EOut006, e.key.span, "this garment has no spring chains to sway").fix("remove `sway`."));
            }
            single(run, e, UNIT, "", errs)?.map(q16)
        }
        None => None,
    };
    let regions = worn.regions();
    let mut print = None;
    if let Some(e) = b.entry("print") {
        *prints += 1;
        if *prints > 1 {
            errs.push(Diagnostic::new(Code::EOut011, e.key.span, "an outfit has at most one `print`"));
        }
        print = print_of(run, e, &regions, errs)?;
    }
    let mut chosen = vec![None; regions.len()];
    for e in b.entries.iter().filter(|e| !WEAR_KEYS.contains(&e.key.name.as_str())) {
        let Some(r) = regions.iter().position(|(n, _)| *n == e.key.name) else {
            let names: Vec<&str> = regions.iter().map(|(n, _)| *n).collect();
            let mut d = Diagnostic::new(Code::EOut005, e.key.span, format!("this garment has no region `{}`", crate::diag::clip(&e.key.name)))
                .expected(name_list(&names));
            if let Some(hit) = suggest(&e.key.name, &names) {
                d = d.did_you_mean(format!("`{hit}`"));
            }
            errs.push(d);
            continue;
        };
        match syntax::one(ch.source, &e.value).and_then(|(w, _)| fabrics.iter().position(|f| *f == w)) {
            Some(f) => chosen[r] = u8::try_from(f).ok(),
            None => errs.push(Diagnostic::new(Code::EOut005, e.value.span, "a region takes the name of a `fabric`").expected(name_list(fabrics))),
        }
    }
    for ((name, _), f) in regions.iter().zip(&chosen) {
        if f.is_none() && b.entry(name).is_none() {
            let names: Vec<&str> = regions.iter().map(|(n, _)| *n).collect();
            errs.push(
                Diagnostic::new(Code::EOut005, b.head.span, format!("region `{name}` has no fabric"))
                    .expected(format!("a fabric for every region: {}", name_list(&names))),
            );
        }
    }
    if errs.len() != before {
        return None;
    }
    let base = match &worn {
        Worn::Row(g) => Base::Id(g.id),
        Worn::Gar(g) => Base::Gar(g.hash),
    };
    let fabrics = chosen.into_iter().collect::<Option<Vec<u8>>>()?;
    Some((Layer { slot, base, weights, fabrics, sway, print }, worn))
}

/// `base:` (`E-OUT-001`, `E-OUT-010`).
fn worn<'g>(source: &str, base: &crate::ast::PetEntry, slot: Slot, gars: &'g [GarInfo], errs: &mut Vec<Diagnostic>) -> Option<Worn<'g>> {
    let word = syntax::one(source, &base.value).map(|(w, _)| w);
    if let Some(hex) = word.and_then(|w| w.strip_prefix("gar:")) {
        let Some(g) = syntax::hash32(hex).and_then(|h| gars.iter().find(|g| g.hash == h)) else {
            errs.push(
                Diagnostic::new(Code::EOut001, base.value.span, "this baked garment is not on this device")
                    .fix("bake its `pet.pattern` first, then use the hash the bake gives."),
            );
            return None;
        };
        over_budget(g, base.value.span, errs);
        return Some(Worn::Gar(g));
    }
    if let Some(g) = word.and_then(|w| Garment::wearable().find(|g| g.name == w)) {
        return Some(Worn::Row(g));
    }
    let names: Vec<&str> = Garment::wearable().filter(|g| g.slot == slot).map(|g| g.name).collect();
    let mut d = Diagnostic::new(Code::EOut001, base.value.span, format!("unknown base garment `{}`", crate::diag::clip(base.value.span.slice(source).trim())))
        .expected(format!("a `{}` garment: {}", slot.name(), name_list(&names)));
    if let Some(hit) = word.and_then(|w| suggest(w, &names)) {
        d = d.did_you_mean(format!("`{hit}`"));
    }
    errs.push(d);
    None
}

/// The per-item budget of §2.7 for a baked garment.
fn over_budget(g: &GarInfo, span: Span, errs: &mut Vec<Diagnostic>) {
    let tris = if matches!(g.slot, Slot::Head | Slot::Tail | Slot::Feet) { SMALL_ITEM_TRIS } else { ITEM_TRIS };
    let checks = [
        ("LOD0 triangles", u64::from(g.tris), u64::from(tris)),
        ("LOD0 vertices", u64::from(g.verts), u64::from(ITEM_VERTS)),
        ("spring chains", u64::from(g.springs), u64::from(ITEM_SPRINGS)),
        ("bones in one spring chain", u64::from(g.spring_bones), u64::from(ITEM_SPRING_BONES)),
        ("resident bytes", u64::from(g.bytes), u64::from(ITEM_BYTES)),
    ];
    for (what, got, max) in checks {
        if got > max {
            errs.push(
                Diagnostic::new(Code::EOut010, span, format!("this baked garment has {got} {what}; one item may have {max}"))
                    .fix("simplify the pattern and bake it again."),
            );
        }
    }
}

/// `shape: NAME V NAME V …` (`E-OUT-003`): the weights in table order.
fn shape(run: &mut Run<'_, '_>, b: &PetBlock, worn: &Worn<'_>, errs: &mut Vec<Diagnostic>) -> Option<[u16; 6]> {
    let mut weights = [0u16; 6];
    let row = match worn {
        Worn::Row(g) => Some(*g),
        Worn::Gar(_) => None,
    };
    let params = row.map_or(&[][..], |g| g.params);
    let listed = || params.iter().map(|p| format!("{} (rest {})", p.name, p.rest)).collect::<Vec<_>>();
    let mut written: Vec<(&str, f64)> = Vec::new();
    if let Some(e) = b.entry("shape") {
        let toks = line(run, &e.value, errs)?;
        if row.is_none() {
            errs.push(
                Diagnostic::new(Code::EOut003, e.key.span, "a baked garment has no shape parameters")
                    .fix("change the pattern and bake it again instead."),
            );
            return None;
        }
        if toks.len() % 2 != 0 {
            errs.push(Diagnostic::new(Code::EOut003, e.value.span, "`shape` is pairs of a parameter and a value").expected(name_list(&listed())));
            return None;
        }
        for pair in toks.chunks(2) {
            let [name, value] = pair else { continue };
            let Some(p) = params.iter().find(|p| p.name == name.text) else {
                errs.push(Diagnostic::new(Code::EOut003, name.span, format!("unknown shape parameter `{}`", crate::diag::clip(&name.text))).expected(name_list(&listed())));
                continue;
            };
            if written.iter().any(|(n, _)| *n == p.name) {
                errs.push(Diagnostic::new(Code::EOut003, name.span, format!("`{}` is written twice", p.name)));
                continue;
            }
            match syntax::number(&value.text).filter(|v| in_range(*v, UNIT)) {
                Some(v) => written.push((p.name, v)),
                None => errs.push(Diagnostic::new(Code::EOut003, value.span, format!("`{}` takes a value from 0 to 1", p.name)).expected(name_list(&listed()))),
            }
        }
    }
    for (w, p) in weights.iter_mut().zip(params) {
        *w = q16(written.iter().find(|(n, _)| *n == p.name).map_or(p.rest, |(_, v)| *v));
    }
    Some(weights)
}

/// `print: IMAGE at REGION scale CM offset X Y rotate DEG` (`E-OUT-011`,
/// `E-OUT-006`).
fn print_of(run: &mut Run<'_, '_>, e: &crate::ast::PetEntry, regions: &[(&str, bool)], errs: &mut Vec<Diagnostic>) -> Option<Option<Print>> {
    let ch = run.m.ch;
    let toks = line(run, &e.value, errs)?;
    let [img, at, region, scale_w, scale, offset_w, x, y, rotate_w, rotate] = toks.as_slice() else {
        errs.push(Diagnostic::new(Code::EOut011, e.value.span, "`print` is an image and where it goes").expected("`IMAGE at REGION scale CM offset X Y rotate DEG`"));
        return Some(None);
    };
    if at.text != "at" || scale_w.text != "scale" || offset_w.text != "offset" || rotate_w.text != "rotate" {
        errs.push(Diagnostic::new(Code::EOut011, e.value.span, "`print` is an image and where it goes").expected("`IMAGE at REGION scale CM offset X Y rotate DEG`"));
        return Some(None);
    }
    let image = match ch.globals.names.get(&img.text) {
        Some(Global::Let(i)) => match run.m.lets.get(*i) {
            Some(Some(Value::Image(slot))) => ch.images.get(usize::from(*slot)).and_then(|id| id.strip_prefix("img:")).and_then(syntax::hash32),
            _ => None,
        },
        _ => None,
    };
    if image.is_none() {
        errs.push(
            Diagnostic::new(Code::EOut011, img.span, "a print is a top-level `let` bound to a picked image")
                .expected("`let photo = asset.image(\"img:…\")`, then `print: photo at …`"),
        );
    }
    let place = regions.iter().position(|(n, _)| *n == region.text);
    if !place.is_some_and(|r| regions[r].1) {
        let names: Vec<&str> = regions.iter().filter(|(_, p)| *p).map(|(n, _)| *n).collect();
        errs.push(Diagnostic::new(Code::EOut011, region.span, format!("region `{}` takes no print", crate::diag::clip(&region.text))).expected(name_list(&names)));
    }
    let mut num = |t: &Tok, range: (f64, f64), what: &str, unit: &str| {
        let v = syntax::number(&t.text).filter(|v| in_range(*v, range));
        if v.is_none() {
            errs.push(out_of_range(t.span, what, range, unit));
        }
        v
    };
    let scale = num(scale, PRINT_SCALE_CM, "the print `scale`", "cm");
    let (x, y) = (num(x, PRINT_OFFSET_CM, "the print `offset`", "cm"), num(y, PRINT_OFFSET_CM, "the print `offset`", "cm"));
    let rotate = num(rotate, PRINT_ROTATE_DEG, "the print `rotate`", "deg");
    Some((|| {
        Some(Print {
            image: image?,
            region: u8::try_from(place?).ok()?,
            scale: (scale? * 100.0).round() as u16,
            offset: [(x? * 100.0).round() as i16, (y? * 100.0).round() as i16],
            rotate: (rotate? * 10.0).round() as i16,
        })
    })())
}

fn line(run: &mut Run<'_, '_>, value: &crate::ast::DeclLine, errs: &mut Vec<Diagnostic>) -> Option<Vec<Tok>> {
    match run.line(value) {
        Ok(toks) => Some(toks),
        Err(d) => {
            errs.push(*d);
            None
        }
    }
}

/// A line holding one number in `range` (`E-OUT-006`); the outer `None`
/// is an evaluation error, the inner one a reported value error.
fn single(run: &mut Run<'_, '_>, e: &crate::ast::PetEntry, range: (f64, f64), unit: &str, errs: &mut Vec<Diagnostic>) -> Option<Option<f64>> {
    let toks = line(run, &e.value, errs)?;
    let v = match toks.as_slice() {
        [t] => syntax::number(&t.text).filter(|v| in_range(*v, range)),
        _ => None,
    };
    if v.is_none() {
        errs.push(out_of_range(e.value.span, &format!("`{}`", e.key.name), range, unit));
    }
    Some(v)
}

fn in_range(v: f64, (lo, hi): (f64, f64)) -> bool {
    (lo..=hi).contains(&v)
}

fn out_of_range(span: Span, what: &str, (lo, hi): (f64, f64), unit: &str) -> Diagnostic {
    let unit = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    Diagnostic::new(Code::EOut006, span, format!("{what} is a number from {lo} to {hi}{unit}")).expected(format!("{lo}..{hi}"))
}

/// 0..1 as 0..=65535.
fn q16(v: f64) -> u16 {
    (v * 65535.0).round() as u16
}
