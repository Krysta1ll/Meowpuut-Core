//! Operational safety (plan O1): the deny list, op-class disabling, the crash ledger and the
//! fallback order live → still → default (`THM.md` §4, `MDL1.md` §3.5 rule 4, `OPS.md`).
//!
//! Everything here is pure: the host reads the deny file and persists the ledger bytes, Core decides.
//! A rejected list is never partially replayed — each tier is whole or skipped.

use meowpuut_script::drawlist::validate::{validate_with_max_version, OpIter, ValidateError};
use meowpuut_script::drawlist::{
    VERSION_V2, VERSION_V4, OP_ANIM_AMBIENT, OP_ANIM_ENTRY, OP_ANIM_KEY, OP_ANIM_TELEMETRY, OP_BLUR_GROUP, OP_CLIP_PATH,
    OP_EMITTER, OP_GLYPH_RUN, OP_GRAD_CONIC, OP_IMAGE, OP_IMAGE_DEF, OP_KEY_FX, OP_MATERIAL_BACKDROP, OP_PARTICLES,
    OP_PATH_BEZIER, OP_PATH_EX, OP_PIXEL_BITS, OP_FIELD, OP_POSE, OP_RIG, OP_REACT, OP_SHADE, OP_SHADER_DEF, OP_SHADE_KEYS, OP_SHADE_RECT,
    OP_TEXT_BOX, OP_TIMELINE, OP_TRANSITION,
};

/// A family of "powerful" ops a remote switch can turn off. Basic fills, text, icons, cats and the
/// accessibility op are never disableable: without them there is nothing left to fall back to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpClass {
    Shader = 0,
    Particle = 1,
    Animation = 2,
    Path = 3,
    Image = 4,
    Material = 5,
    Glyph = 6,
}

impl OpClass {
    pub const ALL: [Self; 7] =
        [Self::Shader, Self::Particle, Self::Animation, Self::Path, Self::Image, Self::Material, Self::Glyph];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shader => "shader",
            Self::Particle => "particle",
            Self::Animation => "animation",
            Self::Path => "path",
            Self::Image => "image",
            Self::Material => "material",
            Self::Glyph => "glyph",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == s)
    }

    const fn bit(self) -> u16 {
        1 << self as u16
    }

    /// The class an opcode belongs to; `None` = always allowed.
    #[must_use]
    pub const fn of(opcode: u8) -> Option<Self> {
        Some(match opcode {
            OP_SHADE | OP_SHADE_RECT | OP_SHADER_DEF | OP_SHADE_KEYS | OP_FIELD => Self::Shader,
            OP_PARTICLES | OP_EMITTER => Self::Particle,
            OP_ANIM_KEY | OP_ANIM_AMBIENT | OP_ANIM_TELEMETRY | OP_ANIM_ENTRY | OP_KEY_FX | OP_TIMELINE | OP_REACT
            | OP_TRANSITION | OP_POSE | OP_RIG => Self::Animation,
            OP_PATH_BEZIER | OP_PATH_EX | OP_CLIP_PATH => Self::Path,
            OP_IMAGE | OP_IMAGE_DEF => Self::Image,
            OP_MATERIAL_BACKDROP | OP_BLUR_GROUP | OP_GRAD_CONIC => Self::Material,
            OP_GLYPH_RUN | OP_PIXEL_BITS | OP_TEXT_BOX => Self::Glyph,
            _ => return None,
        })
    }
}

/// Disabled op classes, one bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassMask(u16);

impl ClassMask {
    pub const NONE: Self = Self(0);

    #[must_use]
    pub const fn with(self, c: OpClass) -> Self {
        Self(self.0 | c.bit())
    }

    #[must_use]
    pub const fn contains(self, c: OpClass) -> bool {
        self.0 & c.bit() != 0
    }

    #[must_use]
    pub const fn bits(self) -> u16 {
        self.0
    }
}

/// Parsed deny list. Text format (`OPS.md` §2): first line `mew-deny 1`, then `serial N`, `theme <64 hex>`
/// (a THM `content_hash`), `class <name>`; blank lines and `#` comments are skipped. Anything else is an
/// error — a half-understood kill switch must not be applied as if it were whole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DenyList {
    pub serial: u32,
    pub themes: Vec<[u8; 32]>,
    pub classes: ClassMask,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DenyError {
    Header,
    Line { line: usize },
}

impl DenyList {
    pub const MAX_THEMES: usize = 4096;

    pub fn parse(text: &str) -> Result<Self, DenyError> {
        let mut lines = text.lines().enumerate();
        match lines.next() {
            Some((_, l)) if l.trim() == "mew-deny 1" => {}
            _ => return Err(DenyError::Header),
        }
        let mut out = Self::default();
        for (i, raw) in lines {
            let l = raw.split('#').next().unwrap_or("").trim();
            if l.is_empty() {
                continue;
            }
            let bad = DenyError::Line { line: i + 1 };
            let (key, val) = l.split_once(' ').ok_or_else(|| bad.clone())?;
            match key {
                "serial" => out.serial = val.trim().parse().map_err(|_| bad)?,
                "theme" => {
                    let h = hex32(val.trim()).ok_or_else(|| bad.clone())?;
                    if out.themes.len() >= Self::MAX_THEMES {
                        return Err(bad);
                    }
                    out.themes.push(h);
                }
                "class" => out.classes = out.classes.with(OpClass::parse(val.trim()).ok_or(bad)?),
                _ => return Err(bad),
            }
        }
        Ok(out)
    }

    #[must_use]
    pub fn blocks_theme(&self, content_hash: &[u8; 32]) -> bool {
        self.themes.contains(content_hash)
    }
}

fn hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListFault {
    Invalid(ValidateError),
    /// The list uses an op class the deny list turned off.
    Denied { opcode: u8, class: OpClass },
}

/// The validate/replay hook: `MDL1` validation plus the deny mask, over the whole list. `max_version`
/// is the highest header version this replayer reads (`VERSION_V2` for the static snapshot).
pub fn check_list(
    bytes: &[u8],
    max_bytes: usize,
    max_ops: u16,
    max_version: u16,
    mask: ClassMask,
) -> Result<(), ListFault> {
    validate_with_max_version(bytes, max_bytes, max_ops, max_version).map_err(ListFault::Invalid)?;
    if mask == ClassMask::NONE {
        return Ok(());
    }
    let (_, ops) = OpIter::new_checked_max(bytes, max_bytes, max_ops, max_version).map_err(ListFault::Invalid)?;
    for op in ops {
        if let Some(class) = OpClass::of(op.opcode) {
            if mask.contains(class) {
                return Err(ListFault::Denied { opcode: op.opcode, class });
            }
        }
    }
    Ok(())
}

/// One theme's crash record. `n` counts starts that died before `confirm`; `streak` counts survived starts since
/// the theme was degraded; `level` stretches the live retry; `trial` marks a live start made only to test recovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    key: [u8; 32],
    n: u8,
    streak: u8,
    level: u8,
    trial: bool,
}

/// Crash counter per theme. The host calls [`begin`](Self::begin) before it loads a theme and
/// [`confirm`](Self::confirm) once the keyboard has taken a touch or been dismissed cleanly; a process that dies in
/// between leaves the count standing. Bounded (LRU) so it cannot grow.
///
/// Recovery (`OPS.md` §3): a degraded theme (`n ≥ STILL_AT`) earns one live trial after `RETRY_AFTER[level]`
/// survived starts. A trial that dies raises `level` (the next trial comes later); a trial that survives clears the
/// record. A theme that always crashes live therefore costs one crash per 4, 7, then every 13 starts (the trial plus the
/// survived starts before it), not one per summon, and a theme degraded by outside kills (memory pressure) or
/// healed by an update comes back by itself. There is deliberately no build-id salt on the key: the workspace
/// version never moves, and a build script that needs git would break source-only builds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CrashLedger {
    /// Oldest first.
    entries: Vec<Entry>,
}

impl CrashLedger {
    /// 7 × 34 + 1 = 239 bytes: inside the 265 bytes the hosts reserve.
    pub const MAX_ENTRIES: usize = 7;
    /// Unconfirmed starts after which a theme goes to its still.
    pub const STILL_AT: u8 = 2;
    /// Unconfirmed starts after which even the still is dropped for the default.
    pub const DEFAULT_AT: u8 = 4;
    /// Survived degraded starts before a live trial, by `level` (a failed trial raises the level, capped at 2).
    pub const RETRY_AFTER: [u8; 3] = [3, 6, 12];
    const ENTRY_LEN: usize = 34;

    /// Records a start and returns the number of earlier unconfirmed starts to give `choose` (a live trial returns 0).
    pub fn begin(&mut self, key: [u8; 32]) -> u8 {
        let mut e = match self.entries.iter().position(|e| e.key == key) {
            Some(i) => self.entries.remove(i),
            None => Entry { key, n: 0, streak: 0, level: 0, trial: false },
        };
        if e.trial {
            // The previous trial never confirmed: it died.
            e.trial = false;
            e.streak = 0;
            e.level = (e.level + 1).min(2);
        }
        let prior = if e.n >= Self::STILL_AT && e.streak >= Self::RETRY_AFTER[usize::from(e.level)] {
            e.trial = true;
            0
        } else {
            let p = e.n;
            e.n = e.n.saturating_add(1);
            p
        };
        if self.entries.len() >= Self::MAX_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push(e);
        prior
    }

    /// Marks the start that drew `tier` as survived. A live start clears the theme's record (after a trial that is
    /// the recovery). A still or default start undoes its own `begin` and, while the theme is degraded, counts
    /// toward the next live trial; the earlier live crashes stay on record so the theme does not bounce back.
    pub fn confirm(&mut self, key: &[u8; 32], tier: Tier) {
        let Some(i) = self.entries.iter().position(|e| &e.key == key) else { return };
        if tier == Tier::Live {
            self.entries.remove(i);
            return;
        }
        let e = &mut self.entries[i];
        if e.trial {
            // The trial start itself was rejected before drawing live (bad list, deny list): not a crash, no credit.
            e.trial = false;
            e.streak = 0;
            return;
        }
        e.n = e.n.saturating_sub(1);
        if e.n >= Self::STILL_AT {
            e.streak = (e.streak + 1).min(15);
        } else if e.n == 0 {
            self.entries.remove(i);
        }
    }

    /// `u8 count` then `count × (32 B key, u8 n, u8 packed)`; packed = streak (bits 0–3) | level (4–5) | trial (6).
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = vec![self.entries.len() as u8];
        for e in &self.entries {
            v.extend_from_slice(&e.key);
            v.push(e.n);
            v.push(e.streak | e.level << 4 | u8::from(e.trial) << 6);
        }
        v
    }

    /// A damaged ledger reads as empty: losing the count only delays a fallback, it never blocks typing.
    #[must_use]
    pub fn from_bytes(b: &[u8]) -> Self {
        let Some((&count, rest)) = b.split_first() else { return Self::default() };
        let count = usize::from(count);
        if count > Self::MAX_ENTRIES || rest.len() != count * Self::ENTRY_LEN {
            return Self::default();
        }
        let mut entries = Vec::with_capacity(count);
        for c in rest.chunks_exact(Self::ENTRY_LEN) {
            let p = c[33];
            if p & 0x80 != 0 || (p >> 4) & 3 > 2 {
                return Self::default();
            }
            entries.push(Entry {
                key: <[u8; 32]>::try_from(&c[..32]).expect("34-byte chunk"),
                n: c[32],
                streak: p & 15,
                level: (p >> 4) & 3,
                trial: p & 0x40 != 0,
            });
        }
        Self { entries }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Live,
    Still,
    Default,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Ok,
    ThemeUnreadable,
    ThemeBlocked,
    CrashLoop,
    ListRejected(ListFault),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub tier: Tier,
    pub reason: Reason,
}

pub struct Inputs<'a> {
    pub deny: &'a DenyList,
    /// The THM `content_hash`; `None` = the file could not be opened (bad format/version/hash).
    pub theme: Option<[u8; 32]>,
    /// The list the builder produced for this theme (`None` = the build itself failed).
    pub live: Option<&'a [u8]>,
    /// The `MODL` static snapshot (MDL1 ≤ v2), when the host could extract it.
    pub still: Option<&'a [u8]>,
    /// [`CrashLedger::begin`]'s return value for this theme.
    pub unconfirmed: u8,
    pub max_bytes: usize,
    pub max_ops: u16,
}

/// Picks the tier. A blocked theme goes straight to the default (the block is about the theme, and the
/// still is the same theme's colours); every other failure steps down one tier at a time.
#[must_use]
pub fn choose(i: &Inputs<'_>) -> Choice {
    let Some(theme) = i.theme else { return Choice { tier: Tier::Default, reason: Reason::ThemeUnreadable } };
    if i.deny.blocks_theme(&theme) {
        return Choice { tier: Tier::Default, reason: Reason::ThemeBlocked };
    }
    if i.unconfirmed >= CrashLedger::DEFAULT_AT {
        return Choice { tier: Tier::Default, reason: Reason::CrashLoop };
    }
    let mask = i.deny.classes;
    let mut reason = Reason::CrashLoop;
    if i.unconfirmed < CrashLedger::STILL_AT {
        match i.live {
            Some(b) => match check_list(b, i.max_bytes, i.max_ops, VERSION_V4, mask) {
                Ok(()) => return Choice { tier: Tier::Live, reason: Reason::Ok },
                Err(f) => reason = Reason::ListRejected(f),
            },
            None => reason = Reason::ThemeUnreadable,
        }
    }
    if let Some(b) = i.still {
        if check_list(b, i.max_bytes, i.max_ops, VERSION_V2, mask).is_ok() {
            return Choice { tier: Tier::Still, reason };
        }
    }
    Choice { tier: Tier::Default, reason }
}
