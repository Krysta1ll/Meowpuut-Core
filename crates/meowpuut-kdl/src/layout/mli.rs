//! `MLI1`, the app's layout request (LAYOUT.md §3.1): parsed once at the boundary into [`LayoutInput`].
//!
//! One addition to the frozen table, reported to the plan: slot byte 5 (`reserved[0]` in C0) carries the row's
//! alignment, because the app's row specs (`RowSpec.alignment`, iOS `KeyRowSpec.alignment`) are geometry the
//! app owns today and nothing else in `MLI1` says how a row of 1-unit keys is packed (Zhuyin's dynamic tone row
//! is justified, its initials row is centred, with the same units). 0 keeps the old meaning of a zero byte: Core
//! picks (justified when the row has a flexible key, centred otherwise).

use super::wire::{Reader, Writer};
use super::LayoutError;

pub const MLI1_HEADER: usize = 56;
pub const MLI1_SLOT: usize = 12;
pub const MAX_SLOTS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Idiom {
    Phone = 0,
    Landscape = 1,
    WidePhone = 2,
    Pad = 3,
    Float = 4,
}

impl Idiom {
    fn from_u8(v: u8) -> Result<Self, LayoutError> {
        Ok(match v {
            0 => Self::Phone,
            1 => Self::Landscape,
            2 => Self::WidePhone,
            3 => Self::Pad,
            4 => Self::Float,
            _ => return Err(LayoutError::Input("idiom")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckPlan {
    Default = 0,
    Split = 1,
    Merged = 2,
}

/// How a row's keys are packed (the app's `RowAlignment`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAlign {
    /// Wire 0: justified when the row has a flexible key (units 0), centred otherwise.
    Auto = 0,
    /// Keys keep the unit width and are centred (letters row 2).
    Centered = 1,
    /// Keys stretch to fill; a unit of 0 is the flexible key (space).
    Justified = 2,
    /// First and last keys at the edges, the rest centred (shift … delete).
    SplitEdges = 3,
}

impl RowAlign {
    fn from_u8(v: u8) -> Result<Self, LayoutError> {
        Ok(match v {
            0 => Self::Auto,
            1 => Self::Centered,
            2 => Self::Justified,
            3 => Self::SplitEdges,
            _ => return Err(LayoutError::Input("slot align")),
        })
    }
}

/// `MKDKeyMetric.role`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotRole {
    Character = 0,
    Utility = 1,
    Accent = 2,
    Space = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotClass {
    Plain = 0,
    Space = 1,
    Return = 2,
    Delete = 3,
    Shift = 4,
    Lang = 5,
    Page = 6,
    Emoji = 7,
    Punct = 8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub row: u8,
    pub col: u8,
    pub role: SlotRole,
    pub class: SlotClass,
    pub required: bool,
    pub enabled: bool,
    pub has_menu: bool,
    pub align: RowAlign,
    /// Default width in reference key widths; 0 = the row's flexible key.
    pub units: f32,
}

pub const FLAG_SENSITIVE: u8 = 1;
pub const FLAG_MIMIMO: u8 = 2;
pub const FLAG_MOMO: u8 = 4;
pub const FLAG_STUDIO_DECLARATIVE: u8 = 8;
pub const FLAG_STUDIO_GRID: u8 = 16;
/// Bits 5–6 of `flags`: the user's glass shape (0 the theme's own, 1 capsule, 2 wave, 3 cloud), so the solve's rim
/// and the drawn bar agree (`MKDBuildInput.glass_shape_override` is the same value).
pub const GLASS_SHIFT: u8 = 5;
/// Bit 7 of `flags`: the host grid table follows the slots ([`HostGrid`]).
pub const FLAG_HOST_GRID: u8 = 0x80;
/// The host grid table's head (`deck`, `glass`) and each slot's record (`frame`, `hit`).
pub const HOST_GRID_HEAD: usize = 32;
pub const HOST_GRID_SLOT: usize = 32;

/// The host's own laid-out page (I1b/A1b, `MLI1.flags` bit7): where the host draws and hits every key, its keys area
/// and its bar's glass, in keyboard view points. A theme's rules are solved over this instead of Core's copy of the
/// apps' grid, so the host's spacing sliders, key height and every page it lays out stay exactly as the host has them.
#[derive(Clone, Debug, PartialEq)]
pub struct HostGrid {
    /// The keys area `x, y, w, h` (`place` is relative to its top-left; `%` to its size).
    pub deck: [f32; 4],
    /// The bar's glass `x, y, w, h`.
    pub glass: [f32; 4],
    /// Each slot's drawn frame `x, y, w, h`, in slot order.
    pub frames: Vec<[f32; 4]>,
    /// Each slot's touch rectangle `x, y, w, h` (it holds its frame's centre).
    pub hits: Vec<[f32; 4]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutInput {
    pub view_w: f32,
    pub avail_h: f32,
    pub scale: f32,
    pub text_scale: f32,
    pub height_pref: f32,
    pub safe_left: f32,
    pub safe_right: f32,
    pub safe_bottom: f32,
    pub page_id: u16,
    pub idiom: Idiom,
    pub deck_plan: DeckPlan,
    pub rows: u8,
    pub base_rows: u8,
    pub reference_columns: u8,
    pub flags: u8,
    pub slots: Vec<Slot>,
    /// `flags` bit7: the host's own grid, which the solve takes as its deck.
    pub host: Option<HostGrid>,
}

impl LayoutInput {
    /// The user's glass shape override, 0–3.
    pub fn glass_override(&self) -> u8 {
        (self.flags >> GLASS_SHIFT) & 3
    }

    pub fn cats(&self) -> bool {
        self.flags & (FLAG_MIMIMO | FLAG_MOMO) != 0
    }

    /// Parses an untrusted `MLI1` (`MKD_E_LAYOUT_INPUT` on any violation).
    pub fn parse(b: &[u8]) -> Result<Self, LayoutError> {
        let mut r = Reader::at(b, 0);
        r.magic(b"MLI1")?;
        if r.u16()? != 1 {
            return Err(LayoutError::Version);
        }
        if r.u16()? as usize != MLI1_HEADER {
            return Err(LayoutError::StructSize);
        }
        let byte_len = r.u32()? as usize;
        let slot_count = r.u16()? as usize;
        if r.u16()? as usize != MLI1_SLOT {
            return Err(LayoutError::StructSize);
        }
        // The host grid's length is checked once `flags` is read.
        let plain_len = MLI1_HEADER + MLI1_SLOT * slot_count;
        let grid_len = plain_len + HOST_GRID_HEAD + HOST_GRID_SLOT * slot_count;
        if slot_count == 0 || slot_count > MAX_SLOTS || !(byte_len == plain_len || byte_len == grid_len) || b.len() != byte_len {
            return Err(LayoutError::Input("slot_count / byte_len"));
        }
        let view_w = r.f32()?;
        let avail_h = r.f32()?;
        let scale = r.f32()?;
        let text_scale = r.f32()?;
        let height_pref = r.f32()?;
        let safe_left = r.f32()?;
        let safe_right = r.f32()?;
        let safe_bottom = r.f32()?;
        let page_id = r.u16()?;
        let idiom = Idiom::from_u8(r.u8()?)?;
        let deck_plan = match r.u8()? {
            0 => DeckPlan::Default,
            1 => DeckPlan::Split,
            2 => DeckPlan::Merged,
            _ => return Err(LayoutError::Input("deck_plan")),
        };
        let rows = r.u8()?;
        let base_rows = r.u8()?;
        let reference_columns = r.u8()?;
        let flags = r.u8()?;
        if !(1.0..=4096.0).contains(&view_w) || !(1.0..=4096.0).contains(&avail_h) || !(1.0..=4.0).contains(&scale) {
            return Err(LayoutError::Input("view size / scale"));
        }
        // Below 1: the apps' 最小 (0.72) and 較小 (0.85) candidate text.
        if !(0.5..=3.0).contains(&text_scale) {
            return Err(LayoutError::Input("text_scale"));
        }
        // LAYOUT.md §2.5: a preference outside 0.8–1.4 is the app's bug, not a theme's.
        if !(0.8..=1.4).contains(&height_pref) {
            return Err(LayoutError::Input("height_pref"));
        }
        if safe_left < 0.0 || safe_right < 0.0 || safe_bottom < 0.0 || safe_left + safe_right >= view_w {
            return Err(LayoutError::Input("safe area"));
        }
        if !(1..=8).contains(&rows) || !(1..=8).contains(&base_rows) || !(1..=16).contains(&reference_columns) {
            return Err(LayoutError::Input("rows / base_rows / reference_columns"));
        }
        if (byte_len == grid_len) != (flags & FLAG_HOST_GRID != 0) {
            return Err(LayoutError::Input("host grid flag / byte_len"));
        }
        let mut slots = Vec::with_capacity(slot_count);
        for _ in 0..slot_count {
            let row = r.u8()?;
            let col = r.u8()?;
            let role = match r.u8()? {
                0 => SlotRole::Character,
                1 => SlotRole::Utility,
                2 => SlotRole::Accent,
                3 => SlotRole::Space,
                _ => return Err(LayoutError::Input("slot role")),
            };
            let class = match r.u8()? {
                0 => SlotClass::Plain,
                1 => SlotClass::Space,
                2 => SlotClass::Return,
                3 => SlotClass::Delete,
                4 => SlotClass::Shift,
                5 => SlotClass::Lang,
                6 => SlotClass::Page,
                7 => SlotClass::Emoji,
                8 => SlotClass::Punct,
                _ => return Err(LayoutError::Input("slot class")),
            };
            let sflags = r.u8()?;
            if sflags & !0x07 != 0 {
                return Err(LayoutError::Input("slot flags"));
            }
            let align = RowAlign::from_u8(r.u8()?)?;
            r.zero_u16()?;
            let units = r.f32()?;
            if row >= rows || col > 31 || !(units == 0.0 || (0.25..=12.0).contains(&units)) {
                return Err(LayoutError::Input("slot row / col / units"));
            }
            slots.push(Slot {
                row,
                col,
                role,
                class,
                required: sflags & 1 != 0,
                enabled: sflags & 2 != 0,
                has_menu: sflags & 4 != 0,
                align,
                units,
            });
        }
        // Row-major and dense: the slot order is the reading order (§3.1), and each row's columns run 0, 1, 2 …
        let mut prev: Option<(u8, u8)> = None;
        for s in &slots {
            let ok = match prev {
                None => s.row == 0 && s.col == 0,
                Some((pr, pc)) => (s.row == pr && s.col == pc + 1) || (s.row == pr + 1 && s.col == 0),
            };
            if !ok {
                return Err(LayoutError::Input("slots not row-major"));
            }
            prev = Some((s.row, s.col));
        }
        if prev.map(|(r, _)| r + 1) != Some(rows) {
            return Err(LayoutError::Input("rows"));
        }
        for row in 0..rows {
            let aligns: Vec<RowAlign> = slots.iter().filter(|s| s.row == row).map(|s| s.align).collect();
            if aligns.windows(2).any(|w| w[0] != w[1]) {
                return Err(LayoutError::Input("row align differs within a row"));
            }
        }
        let host = if flags & FLAG_HOST_GRID != 0 { Some(HostGrid::parse(&mut r, slot_count, view_w)?) } else { None };
        Ok(Self {
            host,
            view_w,
            avail_h,
            scale,
            text_scale,
            height_pref,
            safe_left,
            safe_right,
            safe_bottom,
            page_id,
            idiom,
            deck_plan,
            rows,
            base_rows,
            reference_columns,
            // Bit7 is said by `host`: `flags` keeps the request's own bits, so a parse and an encode agree.
            flags: flags & !FLAG_HOST_GRID,
            slots,
        })
    }

    /// The `MLI1` bytes for this request (hosts' tests and the studio build them the same way).
    pub fn encode(&self) -> Vec<u8> {
        let n = self.slots.len();
        let len = MLI1_HEADER + MLI1_SLOT * n + self.host.as_ref().map_or(0, |_| HOST_GRID_HEAD + HOST_GRID_SLOT * n);
        let mut w = Writer::with_capacity(len);
        w.bytes(b"MLI1");
        w.u16(1);
        w.u16(MLI1_HEADER as u16);
        w.u32(len as u32);
        w.u16(self.slots.len() as u16);
        w.u16(MLI1_SLOT as u16);
        w.f32s(&[
            self.view_w,
            self.avail_h,
            self.scale,
            self.text_scale,
            self.height_pref,
            self.safe_left,
            self.safe_right,
            self.safe_bottom,
        ]);
        w.u16(self.page_id);
        w.u8(self.idiom as u8);
        w.u8(self.deck_plan as u8);
        w.u8(self.rows);
        w.u8(self.base_rows);
        w.u8(self.reference_columns);
        w.u8(if self.host.is_some() { self.flags | FLAG_HOST_GRID } else { self.flags & !FLAG_HOST_GRID });
        for s in &self.slots {
            w.u8(s.row);
            w.u8(s.col);
            w.u8(s.role as u8);
            w.u8(s.class as u8);
            w.u8(u8::from(s.required) | u8::from(s.enabled) << 1 | u8::from(s.has_menu) << 2);
            w.u8(s.align as u8);
            w.u16(0);
            w.f32(s.units);
        }
        if let Some(g) = &self.host {
            w.f32s(&g.deck);
            w.f32s(&g.glass);
            for (f, h) in g.frames.iter().zip(&g.hits) {
                w.f32s(f);
                w.f32s(h);
            }
        }
        w.buf
    }
}

impl HostGrid {
    /// Reads the table after the slots. Every rectangle is finite, inside a generous bound of the view, and not empty;
    /// each touch rectangle holds its frame's centre (the `MLY1` hit rule).
    fn parse(r: &mut Reader<'_>, n: usize, view_w: f32) -> Result<Self, LayoutError> {
        let lim = 4.0 * view_w.max(4096.0);
        let mut rect = |what: &'static str| -> Result<[f32; 4], LayoutError> {
            let v = [r.f32()?, r.f32()?, r.f32()?, r.f32()?];
            let ok = v.iter().all(|x| x.is_finite() && x.abs() <= lim) && v[2] > 0.0 && v[3] > 0.0;
            if ok { Ok(v) } else { Err(LayoutError::Input(what)) }
        };
        let deck = rect("host deck")?;
        let glass = rect("host glass")?;
        let (mut frames, mut hits) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for _ in 0..n {
            let f = rect("host frame")?;
            let h = rect("host hit")?;
            let (cx, cy) = (f[0] + f[2] / 2.0, f[1] + f[3] / 2.0);
            if !(h[0] < cx && cx < h[0] + h[2] && h[1] < cy && cy < h[1] + h[3]) {
                return Err(LayoutError::Input("host hit misses its frame's centre"));
            }
            frames.push(f);
            hits.push(h);
        }
        Ok(Self { deck, glass, frames, hits })
    }
}
