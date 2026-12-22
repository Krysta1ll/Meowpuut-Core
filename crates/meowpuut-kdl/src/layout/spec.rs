//! The declarative `layout { … }` block (LAYOUT.md §2) as typed rules, and its parser (plan C4a).
//!
//! Every line is `head: value…`; lines are separated by newlines or `;`. `for <form> { … }` scopes lines to a page
//! form, `for page <id> { … }` to one page (§2.4). `layout keys(k) { … }` (the pure function of C4b) is not here. The parser takes only what is between the
//! braces; the language front end that finds the block in a `.meow` file hands it over (until it does, tests and the
//! studio feed the text directly).

use super::{HeightRule, Heights};

/// A length with its unit (LAYOUT.md §2.1); resolved against the real width when a page is solved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Len {
    /// Points.
    Pt(f32),
    /// Percent of the view's width (of the usable height for `y` and `h`).
    Pct(f32),
    /// Reference key widths.
    U(f32),
    /// Reference row heights.
    Row(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeckKind {
    Grid,
    /// Two halves about the middle; `gap` is the share of the width left empty, `tilt` turns each half (degrees).
    Split { gap_pct: f32, tilt_deg: f32 },
    /// Rows on concentric arcs of this radius (pt) and sweep (degrees).
    Arc { radius: f32, sweep_deg: f32 },
    Hex,
    /// Equal cells in equal rows, whatever the slots' units.
    Keypad,
}

/// A path verb of `shape path …` / `bar: path …` / `hit: path …` (key-local points; `bar` ones in bar coordinates).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verb {
    M(f32, f32),
    L(f32, f32),
    Q(f32, f32, f32, f32),
    C(f32, f32, f32, f32, f32, f32),
    Z,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShapeSpec {
    Rect,
    RRect(f32),
    Squircle(f32),
    Pill,
    Circle,
    Hex,
    Ticket,
    Path(Vec<Verb>),
}

/// An index list or parity: `row=2`, `row=odd`, `col=4|5`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Is(Vec<u32>),
    Odd,
    Even,
}

impl Pick {
    pub fn matches(&self, n: u32) -> bool {
        match self {
            Self::Is(v) => v.contains(&n),
            Self::Odd => n % 2 == 1,
            Self::Even => n % 2 == 0,
        }
    }
}

/// A key selector (LAYOUT.md §2.2); every field present must match.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeySel {
    pub role: Option<Vec<String>>,
    pub class: Option<Vec<String>>,
    pub row: Option<Pick>,
    pub col: Option<Pick>,
    pub slot: Option<(u32, u32)>,
    pub edge: Option<Vec<String>>,
    pub half: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyRule {
    pub sel: KeySel,
    pub shape: Option<ShapeSpec>,
    pub size: Option<(Len, Len)>,
    pub span: Option<f32>,
    pub nudge: Option<(Len, Len)>,
    pub legend: Option<f32>,
    pub fill: Option<String>,
    pub ink: Option<String>,
}

/// `place <selector>: x y w h [rot deg] [pivot cx cy] [z n]`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceRule {
    pub sel: KeySel,
    pub x: Len,
    pub y: Len,
    pub w: Len,
    pub h: Len,
    pub rot_deg: f32,
    pub pivot: Option<(Len, Len)>,
    pub z: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BarKind {
    Line { h: f32 },
    Arc { radius: f32, sweep_deg: f32 },
    Column { side: Side, w: f32 },
    /// A floating bar, `pct` of the usable view width. `x` (its left edge, % of the usable width from its left side),
    /// `y` (its top) and `h` (its height, both % of the bar band: the keyboard's top edge down to the keys) move and
    /// size it; `None` keeps the default (centred, the host's glass top and height).
    Float { pct: f32, x: Option<f32>, y: Option<f32>, h: Option<f32> },
    /// Up to 16 cubic segments in bar coordinates.
    Path(Vec<Verb>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chevron {
    End,
    Start,
    Top,
    Cat,
    None,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellSel {
    pub selected: bool,
    pub first: bool,
    pub n: Option<u32>,
    pub odd: bool,
}

impl CellSel {
    /// Whether request cell `i` (0-based) is picked: every part written must hold (`odd` is the 1st, 3rd, … cell).
    pub fn matches(&self, i: usize, selected: bool) -> bool {
        (!self.selected || selected) && (!self.first || i == 0) && self.n.is_none_or(|n| n as usize == i + 1) && (!self.odd || i % 2 == 0)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellRule {
    pub sel: CellSel,
    pub shape: Option<ShapeSpec>,
    /// `plate N%`: the unselected cells' plate, 0–100.
    pub plate_pct: Option<f32>,
    pub rot_deg: Option<f32>,
    pub tangent: bool,
    /// `cell …: none`: no outline of its own.
    pub none: bool,
    pub fill: Option<String>,
    pub ink: Option<String>,
}

/// `cell n=K: place x y w h [rot deg]`, in bar coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct CellPlace {
    pub n: u32,
    pub x: Len,
    pub y: Len,
    pub w: Len,
    pub h: Len,
    pub rot_deg: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IdleRule {
    /// 0 mark, 1 status, 2 undo, 3 toggle.
    pub item: u8,
    pub shape: Option<ShapeSpec>,
    pub size: f32,
    pub place: Option<(Len, Len, Len, Len, f32)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CatRule {
    /// 0 米米莫, 1 莫莫.
    pub cat: u8,
    pub place: Option<(Len, Len, Len, f32)>,
    pub anchor: Option<CatAnchor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatAnchor {
    Key(u32, u32),
    Cell(u32),
    BarStart,
    BarEnd,
    BarTop,
}

/// What `for <form> { … }` scopes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Zhuyin,
    Keypad,
    Symbols,
    Numpad,
    Pad,
    Landscape,
    Float,
    /// `for page <id> { … }`: exactly the page with this `MLI1.page_id` (§2.4). The Studio writes the keys it moves
    /// here, on the page it edited, so a rule picked by `slot=r.c` never reaches another page's r.c.
    Page(u16),
}

/// The rules of one scope (the top level or one `for` block), in source order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scope {
    pub deck: Option<DeckKind>,
    pub gap: Option<f32>,
    pub row_pitch: Option<f32>,
    pub margin: Option<f32>,
    pub top: Option<f32>,
    pub bottom: Option<f32>,
    /// In reference key widths per row, repeating.
    pub stagger: Option<Vec<f32>>,
    pub shape: Option<ShapeSpec>,
    pub hit_nearest: bool,
    pub hit_path: Option<Vec<Verb>>,
    pub legend_follow: Option<bool>,
    pub balloon: Option<String>,
    pub keys: Vec<KeyRule>,
    pub places: Vec<PlaceRule>,
    pub bar: Option<BarKind>,
    pub cells_wrap: Option<u8>,
    pub cell_gap: Option<f32>,
    pub cell_pad: Option<f32>,
    pub cell_rules: Vec<CellRule>,
    pub cell_places: Vec<CellPlace>,
    pub chevron: Option<Chevron>,
    pub idle: Vec<IdleRule>,
    pub cats: Vec<CatRule>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayoutSpec {
    pub top: Scope,
    pub scoped: Vec<(Form, Scope)>,
    pub heights: Heights,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecError {
    pub line: usize,
    pub what: String,
}

impl std::fmt::Display for SpecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "layout line {}: {}", self.line, self.what)
    }
}

type R<T> = Result<T, String>;

/// The largest magnitude any number of a layout line may have. A theme is text a stranger wrote and shared: with
/// every length, coordinate and angle inside ±10 000 nothing downstream (a unit of 30 pt, a row of 50, an arc's
/// trigonometry, a 0.5 pt raster) can reach infinity or a size no machine can hold.
pub const MAX_MAG: f32 = 10_000.0;

fn num(t: &str) -> R<f32> {
    let v: f32 = t.parse().map_err(|_| format!("`{t}` is not a number"))?;
    if !v.is_finite() {
        Err(format!("`{t}` is not finite"))
    } else if v.abs() > MAX_MAG {
        Err(format!("`{t}` is beyond ±{MAX_MAG}"))
    } else {
        Ok(v)
    }
}

/// `v` within `lo…hi`, or what the line said wrong.
fn within(v: f32, lo: f32, hi: f32, what: &str) -> R<f32> {
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{what} is {lo}…{hi}, not {v}"))
    }
}

/// An index (`n=K`, `slot=r.c`, a `row=`/`col=` pick): a whole number up to `hi`.
fn index(t: &str, hi: u32, what: &str) -> R<u32> {
    let v: u32 = t.parse().map_err(|_| format!("`{t}` is not a whole number ({what})"))?;
    if v > hi {
        return Err(format!("{what} is 0…{hi}, not {v}"));
    }
    Ok(v)
}

/// No words left over after the ones a line used.
fn done(w: &[&str], used: usize, head: &str) -> R<()> {
    match w.get(used) {
        Some(extra) => Err(format!("`{extra}` is left over after `{head}`")),
        None => Ok(()),
    }
}

fn len(t: &str) -> R<Len> {
    if let Some(v) = t.strip_suffix('%') {
        Ok(Len::Pct(num(v)?))
    } else if let Some(v) = t.strip_suffix("row") {
        Ok(Len::Row(num(v)?))
    } else if let Some(v) = t.strip_suffix('u') {
        Ok(Len::U(num(v)?))
    } else if let Some(v) = t.strip_suffix("pt") {
        Ok(Len::Pt(num(v)?))
    } else {
        Ok(Len::Pt(num(t)?))
    }
}

fn deg(t: &str) -> R<f32> {
    num(t.strip_suffix("deg").unwrap_or(t))
}

fn pt(t: &str) -> R<f32> {
    num(t.strip_suffix("pt").unwrap_or(t))
}

fn pct(t: &str) -> R<f32> {
    num(t.strip_suffix('%').unwrap_or(t))
}

fn unit(t: &str) -> R<f32> {
    num(t.strip_suffix('u').unwrap_or(t))
}

/// Splits a line into words, keeping `path` verbs' numbers as words.
fn words(s: &str) -> Vec<&str> {
    s.split_whitespace().collect()
}

fn verbs(w: &[&str]) -> R<Vec<Verb>> {
    let mut out = Vec::new();
    let mut i = 0;
    let arg = |i: usize, n: usize| -> R<Vec<f32>> {
        (0..n).map(|k| w.get(i + 1 + k).ok_or_else(|| "path verb is missing numbers".to_string()).and_then(|t| num(t))).collect()
    };
    while i < w.len() {
        match w[i] {
            "M" => {
                let a = arg(i, 2)?;
                out.push(Verb::M(a[0], a[1]));
                i += 3;
            }
            "L" => {
                let a = arg(i, 2)?;
                out.push(Verb::L(a[0], a[1]));
                i += 3;
            }
            "Q" => {
                let a = arg(i, 4)?;
                out.push(Verb::Q(a[0], a[1], a[2], a[3]));
                i += 5;
            }
            "C" => {
                let a = arg(i, 6)?;
                out.push(Verb::C(a[0], a[1], a[2], a[3], a[4], a[5]));
                i += 7;
            }
            "Z" => {
                out.push(Verb::Z);
                i += 1;
            }
            other => return Err(format!("`{other}` is not a path verb (M L Q C Z)")),
        }
    }
    if out.len() > 32 {
        return Err("a path has at most 32 verbs".into());
    }
    Ok(out)
}

fn shape(w: &[&str]) -> R<(ShapeSpec, usize)> {
    let name = *w.first().ok_or("shape needs a name")?;
    let one = |f: fn(f32) -> ShapeSpec| -> R<(ShapeSpec, usize)> {
        match w.get(1).filter(|t| num(t).is_ok() || t.parse::<f32>().is_ok()) {
            Some(t) => Ok((f(within(num(t)?, 0.0, 500.0, "a corner radius")?), 2)),
            None => Ok((f(0.0), 1)),
        }
    };
    Ok(match name {
        "rect" => (ShapeSpec::Rect, 1),
        "rrect" => one(ShapeSpec::RRect)?,
        "squircle" => one(ShapeSpec::Squircle)?,
        "pill" => (ShapeSpec::Pill, 1),
        "circle" => (ShapeSpec::Circle, 1),
        "hex" => (ShapeSpec::Hex, 1),
        "ticket" => (ShapeSpec::Ticket, 1),
        "path" => {
            // The verbs run to the end of the words or to the next attribute keyword.
            let end = w.iter().skip(1).position(|t| !matches!(*t, "M" | "L" | "Q" | "C" | "Z") && num(t).is_err()).map_or(w.len(), |p| p + 1);
            (ShapeSpec::Path(verbs(&w[1..end])?), end)
        }
        other => return Err(format!("`{other}` is not a shape")),
    })
}

fn pick(v: &str) -> R<Pick> {
    match v {
        "odd" => Ok(Pick::Odd),
        "even" => Ok(Pick::Even),
        _ => Ok(Pick::Is(v.split('|').map(|n| index(n, 255, "a row or column")).collect::<R<_>>()?)),
    }
}

/// Every name of `v` is one of `names`.
fn known(v: Vec<String>, names: &[&str], what: &str) -> R<Vec<String>> {
    for n in &v {
        if !names.contains(&n.as_str()) {
            return Err(format!("`{n}` is not {what} ({})", names.join(" ")));
        }
    }
    Ok(v)
}

fn key_sel(w: &[&str]) -> R<KeySel> {
    let mut s = KeySel::default();
    for t in w {
        let (k, v) = t.split_once('=').ok_or_else(|| format!("`{t}` is not a selector (name=value)"))?;
        let list = || v.split('|').map(str::to_owned).collect::<Vec<_>>();
        match k {
            "role" => s.role = Some(known(list(), &["character", "utility", "accent", "space"], "a role")?),
            "class" => s.class = Some(known(list(), &["space", "return", "delete", "shift", "lang", "page", "emoji", "punct"], "a class")?),
            "row" => s.row = Some(pick(v)?),
            "col" => s.col = Some(pick(v)?),
            "slot" => {
                let (r, c) = v.split_once('.').ok_or("slot=r.c")?;
                s.slot = Some((index(r, 7, "a slot's row")?, index(c, 31, "a slot's column")?));
            }
            "edge" => s.edge = Some(known(list(), &["first", "last"], "an edge")?),
            "half" => s.half = Some(known(vec![v.to_owned()], &["left", "right"], "a half")?.remove(0)),
            other => return Err(format!("`{other}` is not a key selector (role class row col slot edge half)")),
        }
    }
    Ok(s)
}

fn cell_sel(w: &[&str]) -> R<CellSel> {
    let mut s = CellSel::default();
    for t in w {
        match *t {
            "selected" => s.selected = true,
            "first" => s.first = true,
            "odd" => s.odd = true,
            x if x.starts_with("n=") => {
                let n = index(&x[2..], 16, "a cell's n")?;
                if n == 0 {
                    return Err("a cell's n starts at 1".into());
                }
                s.n = Some(n);
            }
            // Kind and flag selectors only narrow what the apps draw; the geometry ignores them.
            x if x.starts_with("kind=") || matches!(x, "japanese" | "continuation") => {}
            other => return Err(format!("`{other}` is not a cell selector")),
        }
    }
    Ok(s)
}

fn parse_scope_line(scope: &mut Scope, heights: &mut Heights, head: &str, rest: &str) -> R<()> {
    let w = words(rest);
    let (name, sel_words) = {
        let hw = words(head);
        (hw.first().copied().unwrap_or(""), hw[1.min(hw.len())..].to_vec())
    };
    match name {
        // The legacy lines the apps' own grid still answers (`LAYOUT.md` §2 keeps them): not rules, not errors.
        "metrics" | "row" | "marks" => {}
        "deck" => {
            scope.deck = Some(match *w.first().ok_or("deck needs a kind")? {
                "grid" => {
                    done(&w, 1, "deck: grid")?;
                    DeckKind::Grid
                }
                "hex" => {
                    done(&w, 1, "deck: hex")?;
                    DeckKind::Hex
                }
                "keypad" => {
                    done(&w, 1, "deck: keypad")?;
                    DeckKind::Keypad
                }
                "split" => {
                    // `split [gap%] [tilt deg]`
                    let (gap_pct, mut used) = match w.get(1).filter(|t| **t != "tilt") {
                        Some(t) => (within(pct(t)?, 0.0, 90.0, "a split's gap")?, 2),
                        None => (20.0, 1),
                    };
                    let mut tilt_deg = 0.0;
                    if w.get(used) == Some(&"tilt") {
                        tilt_deg = within(deg(w.get(used + 1).ok_or("tilt needs degrees")?)?, -90.0, 90.0, "a tilt")?;
                        used += 2;
                    }
                    done(&w, used, "deck: split")?;
                    DeckKind::Split { gap_pct, tilt_deg }
                }
                "arc" => {
                    let radius = within(pt(w.get(1).ok_or("arc needs a radius")?)?, 20.0, 5000.0, "an arc's radius")?;
                    let sweep_deg = within(deg(w.get(2).ok_or("arc needs a sweep")?)?, 1.0, 360.0, "an arc's sweep")?;
                    done(&w, 3, "deck: arc")?;
                    DeckKind::Arc { radius, sweep_deg }
                }
                other => return Err(format!("`{other}` is not a deck (grid split arc hex keypad)")),
            });
        }
        "pitch" => {
            let mut i = 0;
            while i < w.len() {
                let v = within(pt(w.get(i + 1).ok_or("pitch needs name value pairs")?)?, 0.0, 500.0, "a pitch")?;
                match w[i] {
                    "gap" => scope.gap = Some(v),
                    "row" => scope.row_pitch = Some(v),
                    "margin" => scope.margin = Some(v),
                    "top" => scope.top = Some(v),
                    "bottom" => scope.bottom = Some(v),
                    other => return Err(format!("`{other}` is not a pitch name (gap row margin top bottom)")),
                }
                i += 2;
            }
        }
        "stagger" => {
            if w.is_empty() || w.len() > 16 {
                return Err("stagger lists 1–16 offsets".into());
            }
            scope.stagger = Some(w.iter().map(|t| within(unit(t)?, -20.0, 20.0, "a stagger offset")).collect::<R<_>>()?)
        }
        "shape" => {
            let (s, used) = shape(&w)?;
            done(&w, used, "shape")?;
            scope.shape = Some(s);
        }
        "hit" => match w.first().copied() {
            Some("nearest") => {
                done(&w, 1, "hit: nearest")?;
                scope.hit_nearest = true
            }
            Some("path") => scope.hit_path = Some(verbs(&w[1..])?),
            _ => return Err("hit: nearest | path …".into()),
        },
        "legend" => {
            scope.legend_follow = Some(match w.first().copied() {
                Some("follow") => true,
                Some("upright") => false,
                _ => return Err("legend: upright | follow".into()),
            });
            done(&w, 1, "legend")?;
        }
        "balloon" => {
            let mode = *w.first().ok_or("balloon needs a mode")?;
            if !["upright", "follow", "above", "inset", "none"].contains(&mode) {
                return Err(format!("`{mode}` is not a balloon (upright follow above inset none)"));
            }
            done(&w, 1, "balloon")?;
            scope.balloon = Some(mode.to_owned());
        }
        "height" => {
            // `height: N% min a% max b%` or `height <form>: …`
            let rule = height_rule(&w)?;
            match sel_words.first().copied() {
                None => heights.ime = rule,
                Some("nineKey") => heights.nine_key = Some(rule),
                Some("panel") => heights.panel = Some(rule),
                Some("handwriting") => heights.handwriting = Some(rule),
                Some("float") => heights.float = Some(rule),
                Some(other) => return Err(format!("`{other}` is not a height form")),
            }
        }
        "key" => {
            let mut rule = KeyRule { sel: key_sel(&sel_words)?, ..KeyRule::default() };
            let mut i = 0;
            while i < w.len() {
                match w[i] {
                    "shape" => {
                        let (s, n) = shape(&w[i + 1..])?;
                        rule.shape = Some(s);
                        i += 1 + n;
                    }
                    "size" => {
                        // `size 0.9u x 1row`
                        if w.get(i + 2) != Some(&"x") {
                            return Err("size W x H".into());
                        }
                        rule.size = Some((len(w.get(i + 1).ok_or("size")?)?, len(w.get(i + 3).ok_or("size")?)?));
                        i += 4;
                    }
                    "span" => {
                        rule.span = Some(within(unit(w.get(i + 1).ok_or("span needs a width")?)?, 0.0, 64.0, "a span")?);
                        i += 2;
                    }
                    "nudge" => {
                        rule.nudge = Some((len(w.get(i + 1).ok_or("nudge")?)?, len(w.get(i + 2).ok_or("nudge")?)?));
                        i += 3;
                    }
                    "legend" => {
                        rule.legend = Some(within(num(w.get(i + 1).ok_or("legend needs a scale")?)?, 0.0, 2.0, "a legend scale")?);
                        i += 2;
                    }
                    "fill" => {
                        rule.fill = Some((*w.get(i + 1).ok_or("fill needs a token")?).to_owned());
                        i += 2;
                    }
                    "ink" => {
                        rule.ink = Some((*w.get(i + 1).ok_or("ink needs a token")?).to_owned());
                        i += 2;
                    }
                    other => return Err(format!("`{other}` is not a key attribute")),
                }
            }
            scope.keys.push(rule);
        }
        "place" => {
            if w.len() < 4 {
                return Err("place x y w h [rot d] [pivot x y] [z n]".into());
            }
            let mut p = PlaceRule {
                sel: key_sel(&sel_words)?,
                x: len(w[0])?,
                y: len(w[1])?,
                w: len(w[2])?,
                h: len(w[3])?,
                rot_deg: 0.0,
                pivot: None,
                z: 0,
            };
            let mut i = 4;
            while i < w.len() {
                match w[i] {
                    "rot" => {
                        p.rot_deg = deg(w.get(i + 1).ok_or("rot needs degrees")?)?;
                        i += 2;
                    }
                    "pivot" => {
                        p.pivot = Some((len(w.get(i + 1).ok_or("pivot")?)?, len(w.get(i + 2).ok_or("pivot")?)?));
                        i += 3;
                    }
                    "z" => {
                        p.z = w.get(i + 1).ok_or("z needs a number")?.parse().map_err(|_| "z is 0–65535")?;
                        i += 2;
                    }
                    other => return Err(format!("`{other}` is not a place attribute")),
                }
            }
            within(p.rot_deg, -180.0, 180.0, "rot")?;
            scope.places.push(p);
        }
        "bar" => {
            scope.bar = Some(match *w.first().ok_or("bar needs a kind")? {
                "line" => {
                    done(&w, 2, "bar: line")?;
                    BarKind::Line { h: within(pt(w.get(1).ok_or("line needs a height")?)?, 8.0, 400.0, "a bar's height")? }
                }
                "arc" => {
                    done(&w, 3, "bar: arc")?;
                    let radius = within(pt(w.get(1).ok_or("arc needs a radius")?)?, 20.0, 5000.0, "an arc's radius")?;
                    let sweep_deg = within(deg(w.get(2).ok_or("arc needs a sweep")?)?, 1.0, 360.0, "an arc's sweep")?;
                    // The solver draws at most a half circle (the arc must fit its chord in the view), and §8's E-LAY-006
                    // wants a track of 120 pt: an arc that cannot reach it on any view is the theme's mistake.
                    if radius * sweep_deg.min(180.0).to_radians() < 120.0 {
                        return Err(format!("an arc bar is at least 120 pt long: radius {radius} over {} degrees is not", sweep_deg.min(180.0)));
                    }
                    BarKind::Arc { radius, sweep_deg }
                }
                "column" => BarKind::Column {
                    side: match w.get(1).copied() {
                        Some("left") => Side::Left,
                        Some("right") => Side::Right,
                        _ => return Err("column left|right <w>".into()),
                    },
                    w: {
                        done(&w, 3, "bar: column")?;
                        within(pt(w.get(2).ok_or("column needs a width")?)?, 16.0, 400.0, "a column's width")?
                    },
                },
                "float" => {
                    // `bar: float W% [x X%] [y Y%] [h H%]`, each attribute at most once.
                    let width = within(pct(w.get(1).ok_or("float needs a width")?)?, 10.0, 100.0, "a float bar's width")?;
                    let (mut x, mut y, mut h) = (None, None, None);
                    let mut i = 2;
                    while i < w.len() {
                        let v = pct(w.get(i + 1).ok_or_else(|| format!("`{}` needs a percent", w[i]))?)?;
                        let slot = match w[i] {
                            "x" => {
                                within(v, 0.0, 100.0, "a float bar's x")?;
                                &mut x
                            }
                            "y" => {
                                within(v, 0.0, 100.0, "a float bar's y")?;
                                &mut y
                            }
                            "h" => {
                                within(v, 10.0, 100.0, "a float bar's height")?;
                                &mut h
                            }
                            other => return Err(format!("`{other}` is not a float bar attribute (x y h)")),
                        };
                        if slot.replace(v).is_some() {
                            return Err(format!("`{}` is written twice", w[i]));
                        }
                        i += 2;
                    }
                    BarKind::Float { pct: width, x, y, h }
                }
                "path" => {
                    let v = verbs(&w[1..])?;
                    if v.iter().filter(|x| matches!(x, Verb::C(..) | Verb::L(..) | Verb::Q(..))).count() > 16 {
                        return Err("a bar path has at most 16 segments".into());
                    }
                    BarKind::Path(v)
                }
                other => return Err(format!("`{other}` is not a bar (line arc column float path)")),
            });
        }
        "cells" => {
            // `cells: single | wrap 2 ; gap 4 ; pad 9` — the `;` parts arrive as their own lines `gap 4`.
            match w.first().copied() {
                Some("single") => {
                    done(&w, 1, "cells: single")?;
                    scope.cells_wrap = Some(1)
                }
                Some("wrap") => {
                    let n: u8 = w.get(1).ok_or("wrap needs a count")?.parse().map_err(|_| "wrap 2")?;
                    if n != 2 {
                        return Err("`wrap 2` is the only wrap".into());
                    }
                    done(&w, 2, "cells: wrap 2")?;
                    scope.cells_wrap = Some(2);
                }
                _ => return Err("cells: single | wrap 2".into()),
            }
        }
        "cell" => {
            // `cell n=K: place x y w h [rot d]` or `cell <selector>: shape plate fill ink rot tangent`
            if w.first() == Some(&"place") {
                let n = index(sel_words.iter().find_map(|t| t.strip_prefix("n=")).ok_or("cell place needs n=K")?, 16, "a cell's n")?;
                if n == 0 {
                    return Err("a cell's n starts at 1".into());
                }
                if w.len() < 5 {
                    return Err("cell n=K: place x y w h [rot d]".into());
                }
                let rot_deg = match w.iter().position(|t| *t == "rot") {
                    Some(i) => within(deg(w.get(i + 1).ok_or("rot needs degrees")?)?, -180.0, 180.0, "rot")?,
                    None => 0.0,
                };
                scope.cell_places.push(CellPlace { n, x: len(w[1])?, y: len(w[2])?, w: len(w[3])?, h: len(w[4])?, rot_deg });
            } else {
                let mut rule = CellRule { sel: cell_sel(&sel_words)?, ..CellRule::default() };
                let mut i = 0;
                while i < w.len() {
                    match w[i] {
                        "plate" => {
                            rule.plate_pct = Some(within(pct(w.get(i + 1).ok_or("plate needs a percent")?)?, 0.0, 100.0, "a plate")?);
                            i += 2;
                        }
                        "rot" => {
                            rule.rot_deg = Some(within(deg(w.get(i + 1).ok_or("rot needs degrees")?)?, -180.0, 180.0, "rot")?);
                            i += 2;
                        }
                        "tangent" => {
                            rule.tangent = true;
                            i += 1;
                        }
                        "fill" => {
                            rule.fill = Some((*w.get(i + 1).ok_or("fill needs a token")?).to_owned());
                            i += 2;
                        }
                        "ink" => {
                            rule.ink = Some((*w.get(i + 1).ok_or("ink needs a token")?).to_owned());
                            i += 2;
                        }
                        "gap" => {
                            // `cell: ticket gap 1` — the example's spelling of the cell gap.
                            scope.cell_gap = Some(within(pt(w.get(i + 1).ok_or("gap needs points")?)?, 0.0, 100.0, "a cell gap")?);
                            i += 2;
                        }
                        "none" => {
                            // `cell: none`: the cell draws no outline of its own (the text alone).
                            rule.none = true;
                            i += 1;
                        }
                        _ => {
                            let (s, n) = shape(&w[i..])?;
                            // §2: a cell is a pill, rrect, rect, circle, hex, ticket or none; MLC1 has no outline for a path.
                            if matches!(s, ShapeSpec::Path(_)) {
                                return Err("`path` is not a cell shape (pill rrect rect circle hex ticket none)".into());
                            }
                            rule.shape = Some(s);
                            i += n;
                        }
                    }
                }
                scope.cell_rules.push(rule);
            }
        }
        "gap" => {
            scope.cell_gap = Some(within(pt(w.first().ok_or("gap needs points")?)?, 0.0, 100.0, "a cell gap")?);
            done(&w, 1, "gap")?;
        }
        "pad" => {
            scope.cell_pad = Some(within(pt(w.first().ok_or("pad needs points")?)?, 0.0, 100.0, "a cell pad")?);
            done(&w, 1, "pad")?;
        }
        "chevron" => {
            scope.chevron = Some(match w.first().copied() {
                Some("end") => Chevron::End,
                Some("start") => Chevron::Start,
                Some("top") => Chevron::Top,
                Some("cat") => Chevron::Cat,
                Some("none") => Chevron::None,
                _ => return Err("chevron: end | start | top | cat | none [size]".into()),
            });
            // The contract's optional size (`chevron: end 34`) is read and checked; the solver keeps the apps' 34 pt.
            if let Some(size) = w.get(1) {
                within(num(size)?, 20.0, 100.0, "a chevron's size")?;
                done(&w, 2, "chevron")?;
            }
        }
        "idle" => {
            let item = match sel_words.first().copied() {
                Some("mark") => 0,
                Some("status") => 1,
                Some("undo") => 2,
                Some("toggle") => 3,
                _ => return Err("idle mark|status|undo|toggle".into()),
            };
            if w.first() == Some(&"place") {
                if w.len() < 5 {
                    return Err("idle X: place x y w h [rot d]".into());
                }
                let rot = match w.iter().position(|t| *t == "rot") {
                    Some(i) => within(deg(w.get(i + 1).ok_or("rot needs degrees")?)?, -180.0, 180.0, "rot")?,
                    None => 0.0,
                };
                scope.idle.push(IdleRule { item, shape: None, size: 0.0, place: Some((len(w[1])?, len(w[2])?, len(w[3])?, len(w[4])?, rot)) });
            } else {
                let (s, n) = shape(&w)?;
                let size = within(pt(w.get(n).ok_or("idle needs a size")?)?, 8.0, 400.0, "an idle item's size")?;
                done(&w, n + 1, "idle")?;
                scope.idle.push(IdleRule { item, shape: Some(s), size, place: None });
            }
        }
        "cat" => {
            let who = match sel_words.first().copied() {
                Some("米米莫") => 0,
                Some("莫莫") => 1,
                _ => return Err("cat 米米莫|莫莫".into()),
            };
            let mut rule = CatRule { cat: who, place: None, anchor: None };
            match w.first().copied() {
                Some("place") => {
                    let rot = match w.iter().position(|t| *t == "rot") {
                        Some(i) => within(deg(w.get(i + 1).ok_or("rot needs degrees")?)?, -180.0, 180.0, "rot")?,
                        None => 0.0,
                    };
                    if w.len() < 4 {
                        return Err("cat X: place x y h [rot d]".into());
                    }
                    let h = len(w[3])?;
                    if matches!(h, Len::Pt(v) | Len::Pct(v) | Len::U(v) | Len::Row(v) if v <= 0.0) {
                        return Err("a cat's height must be above 0".into());
                    }
                    rule.place = Some((len(w[1])?, len(w[2])?, h, rot));
                }
                Some("anchor") => {
                    let a = *w.get(1).ok_or("anchor needs a target")?;
                    rule.anchor = Some(if let Some(k) = a.strip_prefix("key=") {
                        let (r, c) = k.split_once('.').ok_or("key=r.c")?;
                        CatAnchor::Key(index(r, 7, "a key's row")?, index(c, 31, "a key's column")?)
                    } else if let Some(c) = a.strip_prefix("cell=") {
                        CatAnchor::Cell(index(c, 16, "a cell's n")?)
                    } else if a == "bar" {
                        match w.get(2).copied() {
                            Some("start") => CatAnchor::BarStart,
                            Some("end") => CatAnchor::BarEnd,
                            Some("top") => CatAnchor::BarTop,
                            _ => return Err("anchor bar start|end|top".into()),
                        }
                    } else {
                        return Err("anchor key=r.c | cell=n | bar start|end|top".into());
                    });
                }
                _ => return Err("cat X: place … | anchor …".into()),
            }
            scope.cats.push(rule);
        }
        other => return Err(format!("`{other}` is not a layout line")),
    }
    Ok(())
}

fn height_rule(w: &[&str]) -> R<HeightRule> {
    let n = pct(w.first().ok_or("height needs a percent")?)?;
    let find = |k: &str, default: f32| -> R<f32> {
        match w.iter().position(|t| *t == k) {
            Some(i) => pct(w.get(i + 1).ok_or("min/max need a percent")?),
            None => Ok(default),
        }
    };
    let (min, max) = (find("min", 80.0)?, find("max", 140.0)?);
    // Out-of-range values are kept: E-LAY-015 (`Heights::check`) reports them with the rest of the theme's checks.
    Ok(HeightRule { n, min, max })
}

/// A page id of §2.4, in decimal or `0x` hex.
fn page_id(t: &str) -> R<u16> {
    let v = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(hex) => u16::from_str_radix(hex, 16),
        None => t.parse(),
    }
    .map_err(|_| format!("`{t}` is not a page id"))?;
    match v {
        0x0000..=0x0005 | 0x0010..=0x001F | 0x0020 | 0x0021 | 0x0080..=0x00BF => Ok(v),
        _ => Err(format!("`{t}` is not a page id of LAYOUT.md §2.4")),
    }
}

fn form(name: &str) -> R<Form> {
    let w: Vec<&str> = name.split_whitespace().collect();
    if w.first() == Some(&"page") {
        return match w.as_slice() {
            [_, id] => Ok(Form::Page(page_id(id)?)),
            _ => Err("for page <id> { … }: one page id, decimal or 0x hex".into()),
        };
    }
    Ok(match name {
        "zhuyin" => Form::Zhuyin,
        "keypad" => Form::Keypad,
        "symbols" => Form::Symbols,
        "numpad" => Form::Numpad,
        "pad" => Form::Pad,
        "landscape" => Form::Landscape,
        "float" => Form::Float,
        other => return Err(format!("`{other}` is not a form (zhuyin keypad symbols numpad pad landscape float, page <id>)")),
    })
}

/// A line that starts with `//` and this (after spaces and tabs only) is live (LAYOUT.md §14.5): a rule an older Core
/// cannot parse (it refuses the whole theme then) is written behind it, so an older Core reads a comment and a newer
/// one reads the rule. After other text on its line it is an ordinary comment, as both apps' Studios read it.
pub const LIVE_COMMENT: &str = "@mew ";

/// Splits a block body into `(line_number, head, rest)` statements, with `for X { … }` kept as one `for` statement.
fn statements(body: &str) -> Result<Vec<(usize, String)>, SpecError> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    let mut line = 1usize;
    let mut start = 1usize;
    let mut chars = body.chars().peekable();
    let flush = |cur: &mut String, start: usize, out: &mut Vec<(usize, String)>| {
        let t = cur.trim();
        if !t.is_empty() {
            out.push((start, t.to_owned()));
        }
        cur.clear();
    };
    // Only spaces and tabs so far on this line.
    let mut line_start = true;
    while let Some(c) = chars.next() {
        let at_line_start = line_start;
        line_start = c == '\n' || (line_start && matches!(c, ' ' | '\t'));
        match c {
            '/' if chars.peek() == Some(&'/') => {
                chars.next();
                if at_line_start && chars.clone().take(LIVE_COMMENT.len()).eq(LIVE_COMMENT.chars()) {
                    chars.nth(LIVE_COMMENT.len() - 1);
                    continue;
                }
                // A comment runs to the end of the line.
                for d in chars.by_ref() {
                    if d == '\n' {
                        line_start = true;
                        line += 1;
                        if depth == 0 {
                            flush(&mut cur, start, &mut out);
                            start = line;
                        } else {
                            cur.push('\n');
                        }
                        break;
                    }
                }
            }
            '{' => {
                depth += 1;
                cur.push(c);
            }
            '}' => {
                depth = depth.checked_sub(1).ok_or(SpecError { line, what: "`}` without `{`".into() })?;
                cur.push(c);
            }
            ';' | '\n' if depth == 0 => {
                if c == '\n' {
                    line += 1;
                }
                flush(&mut cur, start, &mut out);
                start = line;
            }
            '\n' => {
                // Inside braces the line breaks stay: the block is parsed again as a body of its own.
                line += 1;
                cur.push('\n');
            }
            _ => {
                if cur.trim().is_empty() {
                    start = line;
                }
                cur.push(c);
            }
        }
    }
    if depth != 0 {
        return Err(SpecError { line, what: "`{` is not closed".into() });
    }
    flush(&mut cur, start, &mut out);
    Ok(out)
}

fn parse_body(body: &str, scope: &mut Scope, heights: &mut Heights, scoped: Option<&mut Vec<(Form, Scope)>>) -> Result<(), SpecError> {
    let mut scoped = scoped;
    let mut after_cells = false;
    for (line, stmt) in statements(body)? {
        let err = |what: String| SpecError { line, what };
        if !stmt.starts_with("gap") && !stmt.starts_with("pad") {
            after_cells = false;
        }
        if let Some(rest) = stmt.strip_prefix("for ") {
            let Some(scoped) = scoped.as_deref_mut() else { return Err(err("`for` blocks do not nest".into())) };
            let (name, block) = rest.split_once('{').ok_or_else(|| err("for <form> { … }".into()))?;
            let block = block.trim_end().strip_suffix('}').ok_or_else(|| err("`for` block is not closed".into()))?;
            let f = form(name.trim()).map_err(err)?;
            let mut inner = Scope::default();
            let mut inner_heights = Heights::default();
            parse_body(block, &mut inner, &mut inner_heights, None).map_err(|e| SpecError { line: line + e.line - 1, what: e.what })?;
            // §2.5: a `height` line inside a `for` block is E-LAY-015 (the grammar keeps one height per form).
            if inner_heights != Heights::default() {
                heights.in_for_block = true;
            }
            scoped.push((f, inner));
            continue;
        }
        // A scope line is `head: rest`; `cells:` may carry `; gap 4 ; pad 9` as further statements.
        if let Some((head, rest)) = stmt.split_once(':') {
            parse_scope_line(scope, heights, head.trim(), rest.trim()).map_err(err)?;
            after_cells = head.trim() == "cells";
        } else if after_cells && matches!(stmt.split_whitespace().next(), Some("gap" | "pad")) {
            let (head, rest) = stmt.split_once(char::is_whitespace).unwrap_or((stmt.as_str(), ""));
            parse_scope_line(scope, heights, head, rest.trim()).map_err(err)?;
        } else {
            return Err(err(format!("`{stmt}` is not `head: value`")));
        }
    }
    Ok(())
}

impl LayoutSpec {
    /// Parses the text between a `layout {` and its `}`.
    pub fn parse(body: &str) -> Result<Self, SpecError> {
        let mut spec = Self::default();
        let (mut top, mut heights, mut scoped) = (Scope::default(), Heights::default(), Vec::new());
        parse_body(body, &mut top, &mut heights, Some(&mut scoped))?;
        spec.top = top;
        spec.heights = heights;
        spec.scoped = scoped;
        Ok(spec)
    }

    /// The rules in force for a page form: the top-level rules, then the matching `for` blocks over them. A top-level
    /// rule that picks a key by `slot=r.c` never applies (LAYOUT.md §14.2): it is the old Studio's output, in units
    /// of a grid the host does not have and for no page in particular, and it is never guessed. A `for page <id>` or
    /// `for <form>` block's `slot=` rules always reach their own page.
    pub fn scope_for(&self, forms: &[Form]) -> Scope {
        let mut s = self.top.clone();
        s.keys.retain(|k| k.sel.slot.is_none());
        s.places.retain(|p| p.sel.slot.is_none());
        for (f, inner) in &self.scoped {
            if forms.contains(f) {
                s.overlay(inner);
            }
        }
        s
    }
}

impl Scope {
    /// Lines of `over` replace what this scope says; rule lists add (later rules win, as in source order).
    fn overlay(&mut self, over: &Scope) {
        macro_rules! take {
            ($($f:ident),*) => { $( if over.$f.is_some() { self.$f = over.$f.clone(); } )* };
        }
        take!(deck, gap, row_pitch, margin, top, bottom, stagger, shape, hit_path, legend_follow, balloon, bar, cells_wrap, cell_gap, cell_pad, chevron);
        self.hit_nearest |= over.hit_nearest;
        self.keys.extend(over.keys.iter().cloned());
        self.places.extend(over.places.iter().cloned());
        self.cell_rules.extend(over.cell_rules.iter().cloned());
        self.cell_places.extend(over.cell_places.iter().cloned());
        self.idle.extend(over.idle.iter().cloned());
        self.cats.extend(over.cats.iter().cloned());
    }
}
