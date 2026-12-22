//! Shared `HOST` (`0x50`) and `DRAW` (`0x60`) ABI contract between
//! `mbc::compile` and the `MBC1` runtime VM.
//!
//! For each capability `cap: Cap` (`b = cap as u8`), `ext.lo` (`fn_id: u16`) is
//! assigned deterministically:
//! 1. Non-`Act::Draws` entries of [`HOST_FNS`] with `h.ns.cap() == cap`, sorted
//!    lexicographically by `h.display()` (`0..K`).
//! 2. Entries of [`SNAPSHOTS`] with `s.ns.cap() == cap`, sorted
//!    lexicographically by `"{ns}.{name}"` (`K..K+S`; `SnapTy::Const` keeps its
//!    slot in the table even when the compiler folds it to `LOADK`/`LOADI`).
//! 3. Names in [`LATE`] (added after the 8.0 ABI shipped), in that list's order
//!    (`K+S..`). They are left out of steps 1 and 2, so a new name never moves an
//!    existing `fn_id`; `tests/host_abi_frozen.rs` locks the 8.0 tables.
//! 4. Special tables:
//!    - `Cap::Kit`: `fn_id = index in KIT_TOKENS` (`0..20`), `0` args, `4` rets
//!      for `KitType::Color` (`0..14`) and `1` ret for scalar/handle tokens
//!      (`14..20`).
//!    - `Cap::Draw`: `L.<phrase>` uses `fn_id = 100 + index in PHRASES`
//!      (`100..120`), `0` args, `1` ret (`Str` handle).

use super::format::draw_arity;
use crate::check::sig::enums::PHRASES;
use crate::check::sig::host::{Act, HostFn, Ns, Snap, SnapTy, HOST_FNS, SNAPSHOTS};
use crate::check::sig::{Arg, Ty};
use crate::host::{Cap, KitToken, KitType, KIT_TOKENS};

/// Base `fn_id` offset under `Cap::Draw` for localized `L.<phrase>` lookups.
pub const PHRASE_FN_BASE: u16 = 100;
/// Stable `fn_id` under `Cap::Draw` for `draw.textMetrics` (preserves 0=textWidth, 1=box.h, 2=box.w).
pub const DRAW_TEXT_METRICS_FN_ID: u16 = 3;

/// `HOST` functions and snapshots added after the 8.0 ABI shipped, as `"{ns}.{name}"`, in
/// `fn_id` order within each capability. Append only: a name added here takes the next id
/// after its capability's 8.0 table, and nothing already shipped moves.
pub const LATE: &[&str] = &["touch.force", "touch.hasForce", "haptic.level", "sfx.synthSeed"];

/// What a `(Cap, fn_id)` pair names in the `HOST` (`0x50`) ABI.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostTarget {
    Fn(&'static HostFn),
    Snap(&'static Snap),
    Kit { index: usize, token: &'static KitToken },
    Phrase { index: usize, name: &'static str },
}

/// Register signature of one `HOST` (`0x50`) call (`c = args`, `ext.hi = rets`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HostAbiEntry {
    pub cap: Cap,
    pub fn_id: u16,
    pub args: u8,
    pub rets: u8,
    pub target: HostTarget,
}

impl HostAbiEntry {
    /// Checks whether the instruction's `(args, rets)` matches this entry.
    pub fn matches_arity(&self, args: u8, rets: u16) -> bool {
        if args != self.args {
            return false;
        }
        if rets == u16::from(self.rets) {
            return true;
        }
        matches!(self.target, HostTarget::Kit { token, .. } if token.ty != KitType::Color && rets == 4)
            || matches!(self.target, HostTarget::Phrase { .. } if rets == 5)
    }
}

/// Flattened register count read by a non-`Draws` [`HostFn`] (`Arg::Opts`
/// fields appended in signature order with defaults filled by the compiler).
pub fn host_fn_args(h: &HostFn) -> u8 {
    let mut n = 0u32;
    for arg in h.args {
        match arg {
            // G-15: `haptic.pattern` lowers its constant pattern into `ext_table.fx_table`
            // and passes a single scalar `fx_index` register at run time.
            Arg::Val(_, Ty::HapticPattern) => n += 1,
            Arg::Val(_, ty) => n += ty.to_type().slots(),
            Arg::Opts(fields) => {
                for f in *fields {
                    n += f.ty.to_type().slots();
                }
            }
            Arg::RefSprite(_) | Arg::RefFn(_) | Arg::RefEdge(_) | Arg::ConstSynth(_) => n += 1,
        }
    }
    n as u8
}

/// Flattened register count written by a non-`Draws` [`HostFn`].
pub fn host_fn_rets(h: &HostFn) -> u8 {
    h.ret.to_type().slots() as u8
}

/// Flattened register count written by a [`Snap`] read.
pub fn snap_rets(s: &Snap) -> u8 {
    match s.ty {
        SnapTy::Ty(ty) => ty.to_type().slots() as u8,
        SnapTy::Const(_) | SnapTy::SessionState => 1,
    }
}

/// Flattened register count written by a `kit.<token>` read (`4` for colours,
/// `1` for points/str/enum/bool).
pub const fn kit_rets(ty: KitType) -> u8 {
    match ty {
        KitType::Color => 4,
        KitType::Points | KitType::Material | KitType::Motif | KitType::Font | KitType::Dark => 1,
    }
}

/// Ordered `HOST` table for one capability (`0..K` fns, `K..K+S` snapshots,
/// plus `Cap::Kit` / `Cap::Draw` special entries).
pub fn entries_for_cap(cap: Cap) -> Vec<HostAbiEntry> {
    let fns: Vec<(String, &'static HostFn)> = HOST_FNS
        .iter()
        // `timer.*` lowers to `TIMER`, `draw.textMetrics` to its own opcode and
        // `particles.emit`/`step` to `PEMIT`/`PSTEP`, not to `HOST`.
        .filter(|h| {
            !matches!(h.act, Act::Draws | Act::DrawsPath | Act::Pool)
                && h.ns != Ns::Timer
                && !h.theme_only()
                && h.ns.cap() == cap
                && !(h.ns == Ns::Draw && h.name == "textMetrics")
        })
        .map(|h| (h.display(), h))
        .collect();
    let late_rank = |name: &str| LATE.iter().position(|l| *l == name);
    let (late_fns, mut fns): (Vec<_>, Vec<_>) = fns.into_iter().partition(|(n, _)| late_rank(n).is_some());
    fns.sort_by(|a, b| a.0.cmp(&b.0));

    let snaps: Vec<(String, &'static Snap)> = SNAPSHOTS
        .iter()
        // `thisKey.*` is T1 `keyboard.theme`-only and never lowered to MBC1; keeping it shifts `Cap::Draw` fn_ids into `DRAW_TEXT_METRICS_FN_ID`.
        .filter(|s| s.ns.cap() == cap && s.ns != Ns::ThisKey && !matches!((s.ns, s.name), (Ns::Box, "barX" | "barY" | "barW" | "barH" | "typing")))
        .map(|s| (format!("{}.{}", s.ns.name(), s.name), s))
        .collect();
    let (late_snaps, mut snaps): (Vec<_>, Vec<_>) = snaps.into_iter().partition(|(n, _)| late_rank(n).is_some());
    snaps.sort_by(|a, b| a.0.cmp(&b.0));
    let mut late: Vec<(String, HostTarget)> = late_fns
        .into_iter()
        .map(|(n, h)| (n, HostTarget::Fn(h)))
        .chain(late_snaps.into_iter().map(|(n, s)| (n, HostTarget::Snap(s))))
        .collect();
    late.sort_by_key(|(n, _)| late_rank(n));

    let mut out = Vec::with_capacity(fns.len() + snaps.len() + late.len());
    for (_, h) in fns {
        let fn_id = out.len() as u16;
        out.push(HostAbiEntry {
            cap,
            fn_id,
            args: host_fn_args(h),
            rets: host_fn_rets(h),
            target: HostTarget::Fn(h),
        });
    }
    for (_, s) in snaps {
        let fn_id = out.len() as u16;
        out.push(HostAbiEntry {
            cap,
            fn_id,
            args: 0,
            rets: snap_rets(s),
            target: HostTarget::Snap(s),
        });
    }
    for (_, target) in late {
        let fn_id = out.len() as u16;
        let (args, rets) = match target {
            HostTarget::Fn(h) => (host_fn_args(h), host_fn_rets(h)),
            HostTarget::Snap(s) => (0, snap_rets(s)),
            HostTarget::Kit { .. } | HostTarget::Phrase { .. } => unreachable!("LATE names only fns and snapshots"),
        };
        out.push(HostAbiEntry { cap, fn_id, args, rets, target });
    }
    match cap {
        Cap::Kit => {
            for (i, tok) in KIT_TOKENS.iter().enumerate() {
                out.push(HostAbiEntry {
                    cap,
                    fn_id: i as u16,
                    args: 0,
                    rets: kit_rets(tok.ty),
                    target: HostTarget::Kit { index: i, token: tok },
                });
            }
        }
        Cap::Draw => {
            if let Some(tm) = HOST_FNS.iter().find(|h| h.ns == Ns::Draw && h.name == "textMetrics") {
                out.push(HostAbiEntry {
                    cap,
                    fn_id: DRAW_TEXT_METRICS_FN_ID,
                    args: host_fn_args(tm),
                    rets: host_fn_rets(tm),
                    target: HostTarget::Fn(tm),
                });
            }
            for (i, &phrase) in PHRASES.iter().enumerate() {
                out.push(HostAbiEntry {
                    cap,
                    fn_id: PHRASE_FN_BASE + i as u16,
                    args: 0,
                    rets: 1,
                    target: HostTarget::Phrase { index: i, name: phrase },
                });
            }
        }
        _ => {}
    }
    out
}

/// Resolves `(cap, fn_id)` for VM `create`-time validation and dispatch.
pub fn resolve_host(cap: Cap, fn_id: u16) -> Option<HostAbiEntry> {
    entries_for_cap(cap).into_iter().find(|e| e.fn_id == fn_id)
}

/// `fn_id` of `haptic.pattern` under `Cap::Haptic` (G-15).
pub fn haptic_pattern_fn_id() -> u16 {
    entries_for_cap(Cap::Haptic)
        .into_iter()
        .find_map(|e| match e.target {
            HostTarget::Fn(h) if h.ns == Ns::Haptic && h.name == "pattern" => Some(e.fn_id),
            _ => None,
        })
        .expect("haptic.pattern in Cap::Haptic ABI")
}

/// `fn_id` of `sfx.synth` under `Cap::Sfx` (G-16).
pub fn synth_fn_id() -> u16 {
    entries_for_cap(Cap::Sfx)
        .into_iter()
        .find_map(|e| match e.target {
            HostTarget::Fn(h) if h.ns == Ns::Sfx && h.name == "synth" => Some(e.fn_id),
            _ => None,
        })
        .expect("sfx.synth in Cap::Sfx ABI")
}

/// `fn_id` of `sfx.synthSeed` under `Cap::Sfx` (CANVAS-LIMITS G-7).
pub fn synth_seed_fn_id() -> u16 {
    entries_for_cap(Cap::Sfx)
        .into_iter()
        .find_map(|e| match e.target {
            HostTarget::Fn(h) if h.ns == Ns::Sfx && h.name == "synthSeed" => Some(e.fn_id),
            _ => None,
        })
        .expect("sfx.synthSeed in Cap::Sfx ABI")
}

/// Looks up the `(Cap, fn_id, args, rets)` of a non-`Draws` [`HostFn`].
pub fn lookup_fn(target: &HostFn) -> Option<HostAbiEntry> {
    if matches!(target.act, Act::Draws | Act::DrawsPath) {
        return None;
    }
    entries_for_cap(target.ns.cap())
        .into_iter()
        .find(|e| matches!(e.target, HostTarget::Fn(h) if h.ns == target.ns && h.name == target.name))
}

/// Looks up the `(Cap, fn_id, 0, rets)` of a [`Snap`] (`ns.name`).
pub fn lookup_snap(ns: Ns, name: &str) -> Option<HostAbiEntry> {
    entries_for_cap(ns.cap())
        .into_iter()
        .find(|e| matches!(e.target, HostTarget::Snap(s) if s.ns == ns && s.name == name))
}

/// Looks up `(Cap::Kit, fn_id, 0, rets)` for `kit.<name>`.
pub fn lookup_kit(name: &str) -> Option<HostAbiEntry> {
    let idx = KIT_TOKENS.iter().position(|t| t.name == name)?;
    let tok = &KIT_TOKENS[idx];
    Some(HostAbiEntry {
        cap: Cap::Kit,
        fn_id: idx as u16,
        args: 0,
        rets: kit_rets(tok.ty),
        target: HostTarget::Kit { index: idx, token: tok },
    })
}

/// Looks up `(Cap::Draw, 100 + idx, 0, 1)` for `L.<phrase>`.
pub fn lookup_phrase(name: &str) -> Option<HostAbiEntry> {
    let idx = PHRASES.iter().position(|&p| p == name)?;
    Some(HostAbiEntry {
        cap: Cap::Draw,
        fn_id: PHRASE_FN_BASE + idx as u16,
        args: 0,
        rets: 1,
        target: HostTarget::Phrase { index: idx, name: PHRASES[idx] },
    })
}

/// Total register count read by `DRAW` (`0x60`) including trailing `MDL1`
/// `Fill` extension registers on `0x02..=0x05` and `0x07` when `c` (`flags`)
/// sets bit 0 (`+1` reg: `outline_width`) and/or bit 1 (`+5` regs:
/// `to_r, to_g, to_b, to_a, angle_rad`).
pub const fn draw_total_arity(op: u8, c: u8) -> Option<u32> {
    let Some(base) = draw_arity(op, c) else {
        return None;
    };
    match op {
        0x02 | 0x04 | 0x05 | 0x07 => {
            if c & !0x03 != 0 {
                return None;
            }
            let ext = (if c & 0x01 != 0 { 1 } else { 0 }) + (if c & 0x02 != 0 { 5 } else { 0 });
            Some(base + ext)
        }
        0x03 => {
            if c & !0x07 != 0 {
                return None;
            }
            let ext = (if c & 0x01 != 0 { 1 } else { 0 }) + (if c & 0x02 != 0 { 5 } else { 0 });
            Some(base + ext)
        }
        0x08 | 0x46 | 0x4B | 0x4C => Some(base),
        0x0A | 0x20 | 0x21 => {
            if c & !0x3F != 0 {
                None
            } else {
                Some(base)
            }
        }
        _ => {
            if c != 0 {
                None
            } else {
                Some(base)
            }
        }
    }
}

/// Localized phrase table (`HOSTS.md` §3.4) for `locale` (`0 = zh-Hant`, `1 = en`, `2 = ja`).
pub const fn phrase_text(phrase_idx: usize, locale: u8) -> &'static str {
    const TABLE: [[&str; 3]; 20] = [
        ["準備", "Ready", "準備"],
        ["新紀錄", "New", "新記録"],
        ["點一下開始", "Tap to start", "タップして開始"],
        ["隨便彈一顆", "Play any key", "どれでも弾いて"],
        ["再點一下重來", "Tap to retry", "タップで再挑戦"],
        ["用手指畫畫看", "Draw here", "指で描いてみよう"],
        ["開始", "Go", "スタート"],
        ["電量", "Battery", "バッテリー"],
        ["暫停中", "Paused", "一時停止"],
        ["充電中", "Charging", "充電中"],
        ["結束了", "Game over", "終了"],
        ["專注", "Focus", "集中"],
        ["過關", "Clear", "クリア"],
        ["休息", "Rest", "休憩"],
        ["分數", "Score", "スコア"],
        ["完成", "Done", "完了"],
        ["最佳", "Best", "ベスト"],
        ["今天", "Today", "今日"],
        ["關卡", "Level", "レベル"],
        ["小貓", "Cat", "こねこ"],
    ];
    let loc = if locale <= 2 { locale as usize } else { 0 };
    if phrase_idx < TABLE.len() {
        TABLE[phrase_idx][loc]
    } else {
        ""
    }
}
