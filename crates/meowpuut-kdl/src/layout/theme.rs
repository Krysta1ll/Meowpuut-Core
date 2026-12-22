//! What a theme says about its layout, as the solver reads it (plan C3; the `layout {}` parser that fills it is C4a,
//! the `LAYO` section that stores it is C2's container). Until C4a this is the declarative part only: cat seating,
//! glass rim, per-form heights, and explicit `place` overrides with rotation, z and a custom hit polygon.

use super::grid::CatSeating;
use super::LayoutCode;

/// One form's height (LAYOUT.md §2.5), in percent of Core's default height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeightRule {
    pub n: f32,
    pub min: f32,
    pub max: f32,
}

impl HeightRule {
    /// `height:` left out: 100 % within 80–140 %.
    pub const DEFAULT: Self = Self { n: 100.0, min: 80.0, max: 140.0 };
}

/// The height forms Core derives from `MLI1` (§2.5); the app never sends the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeightForm {
    Ime,
    NineKey,
    Panel,
    Handwriting,
    Float,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Heights {
    pub ime: HeightRule,
    pub nine_key: Option<HeightRule>,
    pub panel: Option<HeightRule>,
    pub handwriting: Option<HeightRule>,
    pub float: Option<HeightRule>,
    /// A `height` line written inside a `for …` block (the parser records it; E-LAY-015 rejects it).
    pub in_for_block: bool,
}

impl Default for Heights {
    fn default() -> Self {
        Self { ime: HeightRule::DEFAULT, nine_key: None, panel: None, handwriting: None, float: None, in_for_block: false }
    }
}

impl Heights {
    /// A form not written follows the `height:` line.
    pub fn rule(&self, form: HeightForm) -> HeightRule {
        let own = match form {
            HeightForm::Ime => None,
            HeightForm::NineKey => self.nine_key,
            HeightForm::Panel => self.panel,
            HeightForm::Handwriting => self.handwriting,
            HeightForm::Float => self.float,
        };
        own.unwrap_or(self.ime)
    }

    /// E-LAY-015: every value in 80–140 %, `min ≤ N ≤ max`, and no `height` in a `for` block.
    pub fn check(&self) -> Result<(), LayoutCode> {
        if self.in_for_block {
            return Err(LayoutCode::E015);
        }
        for r in [Some(self.ime), self.nine_key, self.panel, self.handwriting, self.float].into_iter().flatten() {
            let ok = [r.n, r.min, r.max].iter().all(|v| (80.0..=140.0).contains(v)) && r.min <= r.n && r.n <= r.max;
            if !ok {
                return Err(LayoutCode::E015);
            }
        }
        Ok(())
    }
}

/// `place <slot>: …` already turned into view points (C4a resolves the mixed units against the real width; here the
/// fold of `pivot` into the centre is done too, so the output always turns about its own centre).
#[derive(Clone, Debug, PartialEq)]
pub struct KeyPlace {
    pub slot: u16,
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    /// Clockwise radians, −π…π.
    pub angle: f32,
    pub z: u16,
    /// Custom hit outline in key-local points (centre origin, unrotated): a simple polygon of 3–64 vertices.
    pub hit: Option<Vec<[f32; 2]>>,
    pub legend_follow: bool,
    pub balloon_follow: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutTheme {
    pub seating: Option<CatSeating>,
    /// The glass's rim below the top of its rect, as a fraction of its height (`GlassOutline.contentBand`).
    pub rim: f32,
    pub heights: Heights,
    pub places: Vec<KeyPlace>,
    /// `cell …: plate N%`: unselected candidate cells get a plate.
    pub cell_plate: bool,
    /// The theme's `layout {}` rules; without them the page is the apps' own grid.
    pub spec: Option<super::spec::LayoutSpec>,
    /// What the theme's `layout keys(k)` function gave, baked over the combinations it reads (C4b); applied under the
    /// declarative rules and under any `place slot=…`.
    pub keys: Option<super::keysfn::KeysTable>,
}

impl Default for LayoutTheme {
    fn default() -> Self {
        Self { seating: Some(CatSeating::Perched), rim: 0.0, heights: Heights::default(), places: Vec::new(), cell_plate: false, spec: None, keys: None }
    }
}

/// `mkd_thm_layout_parts` bits: which parts a theme's layout rules move (I1b/A1b). 0: the apps' own layout.
pub const PART_KEYS: u32 = 1;
pub const PART_BAR: u32 = 2;
pub const PART_CELLS: u32 = 4;
pub const PART_CATS: u32 = 8;

impl LayoutTheme {
    /// Which parts the theme's rules move on a page solved over a host grid (§14.3), the only solve a host asks for:
    /// the keys (a deck other than `grid`, a non-zero `stagger`, a shape or hit outline, `key` rules that size, nudge,
    /// shape or scale the legend, `place`, the keys function), the bar (`bar:`, `chevron:`), the candidate cells
    /// (`cells:`, `cell …`) and the cats and idle items. What a host grid leaves as the host has it is none of them:
    /// `height` and `pitch` (the host's key height and spacing), `span`, `legend:`/`balloon:` with nothing turned, and
    /// the top-level `slot=` rules of the old Studio (§14.2).
    pub fn parts(&self) -> u32 {
        let mut p = if self.keys.is_some() { PART_KEYS } else { 0 };
        if let Some(spec) = &self.spec {
            let scopes = std::iter::once((true, &spec.top)).chain(spec.scoped.iter().map(|(_, s)| (false, s)));
            for (top, s) in scopes {
                let applies = |slot: &Option<(u32, u32)>| !(top && slot.is_some());
                let keys = s.deck.is_some_and(|d| d != super::spec::DeckKind::Grid)
                    || s.stagger.as_ref().is_some_and(|st| st.iter().any(|&v| v != 0.0))
                    || s.shape.is_some()
                    || s.hit_path.is_some()
                    || s.keys.iter().any(|k| applies(&k.sel.slot) && (k.shape.is_some() || k.size.is_some() || k.nudge.is_some() || k.legend.is_some()))
                    || s.places.iter().any(|pl| applies(&pl.sel.slot));
                if keys {
                    p |= PART_KEYS;
                }
                if s.bar.is_some() || s.chevron.is_some() {
                    p |= PART_BAR;
                }
                if s.cells_wrap.is_some() || s.cell_gap.is_some() || s.cell_pad.is_some() || !s.cell_rules.is_empty() || !s.cell_places.is_empty() {
                    p |= PART_CELLS;
                }
                if !s.idle.is_empty() || !s.cats.is_empty() {
                    p |= PART_CATS;
                }
            }
        }
        p
    }

    /// What the compiler must already have refused (E-LAY-015, a hit outline that is not 3–64 finite vertices, a
    /// non-finite place): reaching Core it means the theme is not trusted and the page falls back to the plain grid.
    pub fn check(&self) -> Result<(), &'static str> {
        self.heights.check().map_err(|_| "height rule")?;
        if let Some(spec) = &self.spec {
            // `cells: wrap 2` is for a line bar (§7): anywhere else the theme is wrong, not quietly one line.
            let scopes = std::iter::once(&spec.top).chain(spec.scoped.iter().map(|(_, s)| s));
            for sc in scopes {
                if sc.cells_wrap == Some(2) && !matches!(sc.bar, None | Some(super::spec::BarKind::Line { .. })) {
                    return Err("`cells: wrap 2` on a bar that is not a line");
                }
            }
        }
        for p in &self.places {
            if ![p.cx, p.cy, p.w, p.h, p.angle].iter().all(|v| v.is_finite()) || p.w <= 0.0 || p.h <= 0.0 {
                return Err("place is not finite");
            }
            if let Some(poly) = &p.hit {
                if !(3..=64).contains(&poly.len()) || !poly.iter().flatten().all(|v| v.is_finite()) {
                    return Err("hit outline is not 3-64 finite vertices");
                }
            }
        }
        Ok(())
    }

    /// Bytes that change whenever the solve would: part of the `layout_id` key.
    pub fn fingerprint(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(32 + self.places.len() * 40);
        if let Some(spec) = &self.spec {
            out.extend_from_slice(format!("{spec:?}").as_bytes());
        }
        if let Some(table) = &self.keys {
            out.extend_from_slice(&table.encode());
        }
        out.push(match self.seating {
            None => 0,
            Some(CatSeating::Perched) => 1,
            Some(CatSeating::Edges) => 2,
        });
        out.push(u8::from(self.cell_plate) | u8::from(self.heights.in_for_block) << 1);
        out.extend_from_slice(&self.rim.to_le_bytes());
        let h = &self.heights;
        for r in [Some(h.ime), h.nine_key, h.panel, h.handwriting, h.float] {
            match r {
                None => out.push(0),
                Some(r) => {
                    out.push(1);
                    for v in [r.n, r.min, r.max] {
                        out.extend_from_slice(&v.to_le_bytes());
                    }
                }
            }
        }
        for p in &self.places {
            out.extend_from_slice(&p.slot.to_le_bytes());
            out.extend_from_slice(&p.z.to_le_bytes());
            for v in [p.cx, p.cy, p.w, p.h, p.angle] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.push(u8::from(p.legend_follow) | u8::from(p.balloon_follow) << 1);
            if let Some(poly) = &p.hit {
                out.extend_from_slice(&(poly.len() as u16).to_le_bytes());
                for v in poly.iter().flatten() {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
        out
    }
}
