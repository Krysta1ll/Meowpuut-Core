//! The host API by name (LANGUAGE.md §6.7, §11.5, Appendix A; HOSTS.md
//! §3.1–§3.7; CANVAS.md §6.4, §7, §9.2): namespaces, host functions and the
//! snapshot values a program reads.

use super::enums::*;
use super::{Arg, Ty};
use crate::host::{Cap, Exec};

/// A namespace of the core or of a host. Its name is a reserved word (§3.3),
/// except `body` (see [`Ns::reserved_everywhere`]), and, except `L` and
/// `box`, the capability it needs.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Ns {
    Time,
    Rand,
    Device,
    Box,
    L,
    Draw,
    Pad,
    Touch,
    Sfx,
    Haptic,
    Clock,
    Date,
    Battery,
    Session,
    Kit,
    Timer,
    Asset,
    // G-08: `path.*` verbs inside `draw.path(...) { }`
    Path,
    // G-18: opt-in device motion (`CANVAS.md` §7.5).
    Motion,
    Particles,
    /// `body.*` of `pet.pattern` (PET_OUTFIT §3.3); a namespace only where
    /// the host grants `body` (`Walk::namespace`).
    Body,
    /// `thisKey.*` of `view keycap` (C6 #2): the key the view is drawn for, in the layout's points.
    ThisKey,
}

impl Ns {
    pub const ALL: [Ns; 22] = [
        Ns::Time,
        Ns::Rand,
        Ns::Device,
        Ns::Box,
        Ns::L,
        Ns::Draw,
        Ns::Pad,
        Ns::Touch,
        Ns::Sfx,
        Ns::Haptic,
        Ns::Clock,
        Ns::Date,
        Ns::Battery,
        Ns::Session,
        Ns::Kit,
        Ns::Timer,
        Ns::Asset,
        Ns::Path,
        Ns::Motion,
        Ns::Particles,
        Ns::Body,
        Ns::ThisKey,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Ns::Time => "time",
            Ns::Rand => "rand",
            Ns::Device => "device",
            Ns::Box => "box",
            Ns::ThisKey => "thisKey",
            Ns::L => "L",
            Ns::Draw => "draw",
            Ns::Pad => "pad",
            Ns::Touch => "touch",
            Ns::Sfx => "sfx",
            Ns::Haptic => "haptic",
            Ns::Clock => "clock",
            Ns::Date => "date",
            Ns::Battery => "battery",
            Ns::Session => "session",
            Ns::Kit => "kit",
            Ns::Timer => "timer",
            Ns::Asset => "asset",
            Ns::Path => "path",
            Ns::Motion => "motion",
            Ns::Particles => "particles",
            Ns::Body => "body",
        }
    }

    /// Whether the name is reserved in every host (§3.3). `body` is a
    /// namespace only where `body` is granted (`pet.pattern`); other programs
    /// keep the name, e.g. the outfit slot `wear body`.
    pub const fn reserved_everywhere(self) -> bool {
        !matches!(self, Ns::Body)
    }

    pub fn from_name(name: &str) -> Option<Ns> {
        Ns::ALL.into_iter().find(|ns| ns.name() == name)
    }

    /// The capability a use of this namespace needs (§8.2). `box`, `a11y`
    /// and the phrase table `L.*` belong to every host with `draw`.
    pub const fn cap(self) -> Cap {
        match self {
            Ns::Time | Ns::Timer => Cap::Time,
            Ns::Rand => Cap::Rand,
            Ns::Device => Cap::Device,
            Ns::Box | Ns::ThisKey | Ns::L | Ns::Draw | Ns::Path => Cap::Draw,
            Ns::Pad => Cap::Pads,
            Ns::Touch => Cap::Touch,
            Ns::Sfx => Cap::Sfx,
            Ns::Haptic => Cap::Haptic,
            Ns::Clock => Cap::Clock,
            Ns::Date => Cap::Date,
            Ns::Battery => Cap::Battery,
            Ns::Session => Cap::Session,
            Ns::Kit => Cap::Kit,
            Ns::Asset => Cap::Asset,
            Ns::Motion => Cap::Motion,
            Ns::Particles => Cap::Particles,
            Ns::Body => Cap::Body,
        }
    }
}

/// What a call does besides giving its value (§6.2, §11.5).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Act {
    Pure,
    /// Appends to the draw list: effect `draws`.
    Draws,
    /// Appends a verb inside `draw.path(...) { }`: effect `draws(path)` (C§8.9, L§6.2).
    DrawsPath,
    /// Effect `acts`.
    Rand,
    Sfx,
    Haptic,
    /// Schedules or cancels a timer (`timer.after`, `every`, `cancel`, `clear`).
    Timer,
    /// Rewrites a particle pool (`particles.emit`, `step`): effect `acts`.
    Pool,
    /// Pure, but reads the clock of the tick (`time.every`, `timer.active`,
    /// `timer.remaining`).
    ReadsTime,
    /// Pure, but reads a data namespace (`pad.*`, `touch.*`, `clock.at`).
    ReadsData,
}

/// A host function.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HostFn {
    pub ns: Ns,
    /// The name after the namespace; `a11y` stands alone.
    pub name: &'static str,
    pub args: &'static [Arg],
    pub ret: Ty,
    pub act: Act,
    /// Only on `BakeViews` hosts (HOSTS.md §3.2, §3.5); elsewhere `E-CAP-001`.
    pub bake_views_only: bool,
}

impl HostFn {
    /// The documented positional arguments and optional final record.
    pub(crate) fn signature(&self) -> String {
        let args: Vec<_> = self.args.iter().map(super::arg_text).collect();
        format!("{}({})", self.display(), args.join(", "))
    }

    /// `draw.rect`, `a11y`.
    pub fn display(&self) -> String {
        if self.name == "a11y" {
            "a11y".to_string()
        } else {
            format!("{}.{}", self.ns.name(), self.name)
        }
    }

    /// The capabilities a call needs: the namespace's, plus `cats` for
    /// `draw.cat`, `asset` for `draw.image` and `particles` for
    /// `draw.particles` (§8.2, §9.5).
    pub fn caps(&self) -> [Option<Cap>; 2] {
        let extra = match (self.ns, self.name) {
            (Ns::Draw, "cat") => Some(Cap::Cats),
            (Ns::Draw, "image") => Some(Cap::Asset),
            (Ns::Draw, "particles") => Some(Cap::Particles),
            _ => None,
        };
        [Some(self.ns.cap()), extra]
    }

    /// [`HostFn::caps`] on a host that runs programs by `exec`: in the panels
    /// of `pet.pattern` the `path.*` verbs cut cloth rather than draw, and
    /// need `path`, which only that host grants (PET_OUTFIT §1.1).
    pub fn caps_on(&self, exec: Exec) -> [Option<Cap>; 2] {
        if self.ns == Ns::Path && exec == Exec::Pattern {
            return [Some(Cap::Path), None];
        }
        self.caps()
    }

    /// Whether the `MBC1` VM runs this call: every non-drawing host function
    /// is an ABI entry (`mbc::host_abi`), a drawing one only when it is in
    /// [`VM_DRAW`].
    pub fn in_vm(&self) -> bool {
        (self.act != Act::Draws && !self.theme_only()) || VM_DRAW.contains(&self.name)
    }

    /// The calls only a `keyboard.theme` has; like `thisKey.*` they are never an `MBC1` entry.
    pub fn theme_only(&self) -> bool {
        matches!((self.ns, self.name), (Ns::Draw, "follow" | "legend") | (Ns::Date, "span"))
    }

    /// Why `host` cannot call this canvas-only drawing call ([`CANVAS_ONLY`]); `None` when it can.
    pub fn unavailable_on_host(&self, host: crate::host::HostId) -> Option<String> {
        (self.ns == Ns::Draw && CANVAS_ONLY.contains(&self.name) && !crate::limits::sprite_caps(host).fixed_colors)
            .then(|| format!("`{}` exists only on `keyboard.canvas` and `web.playground`", self.display()))
    }

    /// Why a host that runs programs by `exec` cannot call this function, as
    /// the checker's `E-CAP-001` message and fix; `None` when it can.
    /// `mpl_prompt` reads the same rule, so the prompt never offers a call
    /// the checker rejects.
    pub fn unavailable_on(&self, exec: Exec) -> Option<(String, &'static str)> {
        if self.bake_views_only && exec != Exec::BakeViews {
            return Some((
                format!("`{}` exists only on hosts that bake views", self.display()),
                "read `clock.*` and draw it with `draw.number` instead.",
            ));
        }
        if self.ns == Ns::Path && self.name == "edge" && exec != Exec::Pattern {
            return Some((
                "`path.edge` exists only in the `panel`s of `pet.pattern`".to_string(),
                "a drawn path has no named edges; remove the call.",
            ));
        }
        if self.theme_only() && exec != Exec::BakeTheme {
            return Some((format!("`{}` exists only on `keyboard.theme`", self.display()), "animate it from the program's own state instead."));
        }
        if self.ns == Ns::Draw && self.name == "ambient" && exec == Exec::BakeViews {
            return Some((
                "`draw.ambient` is unavailable on baked view hosts".to_string(),
                "use `draw.clock`, `draw.timer` or `draw.progress` for self-updating elements.",
            ));
        }
        None
    }
}

/// The drawing calls `MBC1` has an opcode for (`mbc::compile`, its
/// `compile_draw_call`; any other is `E-CAP-001` there). Core's view
/// evaluator draws them all, so the checker allows them on every host that
/// has `draw`; a program compiled for the VM can use only these. A new
/// opcode adds its name here.
pub const VM_DRAW: &[&str] = &[
    "push", "pop", "clear", "rect", "rrect", "circle", "ellipse", "tri", "poly", "line", "arc", "text", "number",
    "sprite", "cat", "icon", "shade", "shadeShape", "translate", "scale", "rotate", "alpha", "clip", "clock", "timer", "progress",
    "a11y", "blend", "path", "image", "textBox", "particles", "zjCat", "zjStamp", "glyphRow",
];

/// Drawing calls only the canvas hosts have (CANVAS-LIMITS G-4, G-5): the hosts whose
/// [`crate::limits::sprite_caps`] allow fixed colours.
pub const CANVAS_ONLY: &[&str] = &["zjCat", "zjStamp", "glyphRow"];

const N: Ty = Ty::Num;
const C: Ty = Ty::Color;

const fn f(ns: Ns, name: &'static str, args: &'static [Arg], ret: Ty, act: Act) -> HostFn {
    HostFn { ns, name, args, ret, act, bake_views_only: false }
}

const fn live(ns: Ns, name: &'static str, args: &'static [Arg], ret: Ty, act: Act) -> HostFn {
    HostFn { ns, name, args, ret, act, bake_views_only: true }
}

const fn v(name: &'static str, ty: Ty) -> Arg {
    Arg::Val(name, ty)
}

/// Every host function, `a11y` included.
pub const HOST_FNS: &[HostFn] = &[
    f(Ns::Draw, "clear", &[v("c", C)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "rect", &[v("x", N), v("y", N), v("w", N), v("h", N), v("c", C), Arg::Opts(FILL)], Ty::Unit, Act::Draws),
    f(
        Ns::Draw,
        "rrect",
        &[v("x", N), v("y", N), v("w", N), v("h", N), v("r", N), v("c", C), Arg::Opts(FILL)],
        Ty::Unit,
        Act::Draws,
    ),
    f(Ns::Draw, "circle", &[v("cx", N), v("cy", N), v("r", N), v("c", C), Arg::Opts(FILL)], Ty::Unit, Act::Draws),
    f(
        Ns::Draw,
        "ellipse",
        &[v("cx", N), v("cy", N), v("rx", N), v("ry", N), v("c", C), Arg::Opts(FILL)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "tri",
        &[v("x0", N), v("y0", N), v("x1", N), v("y1", N), v("x2", N), v("y2", N), v("c", C), Arg::Opts(FILL)],
        Ty::Unit,
        Act::Draws,
    ),
    f(Ns::Draw, "poly", &[v("points", Ty::Points), v("c", C), Arg::Opts(FILL)], Ty::Unit, Act::Draws),
    f(
        Ns::Draw,
        "line",
        &[v("x0", N), v("y0", N), v("x1", N), v("y1", N), v("c", C), Arg::Opts(LINE_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "arc",
        &[v("cx", N), v("cy", N), v("r", N), v("a0", N), v("a1", N), v("c", C), Arg::Opts(LINE_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "bezier",
        &[v("p0", Ty::Vec2), v("c1", Ty::Vec2), v("p1", Ty::Vec2), v("c", C), Arg::Opts(BEZ_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "linearGrad",
        &[v("x", N), v("y", N), v("w", N), v("h", N), v("c0", C), v("c1", C), Arg::Opts(GRAD_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "radialGrad",
        &[v("cx", N), v("cy", N), v("rx", N), v("ry", N), v("c0", C), v("c1", C), Arg::Opts(RAD_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "silhouette",
        &[v("x", N), v("y", N), v("w", N), v("h", N), v("shape", Ty::Enum(OUTLINE)), v("c", C), Arg::Opts(SIL_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "shadow",
        &[v("x", N), v("y", N), v("w", N), v("h", N), v("c", C), Arg::Opts(SHAD_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "backdrop",
        &[v("x", N), v("y", N), v("w", N), v("h", N), v("m", Ty::Enum(BACKDROP_MAT)), v("c", C), Arg::Opts(BACK_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(Ns::Draw, "text", &[v("t", Ty::Text), v("x", N), v("y", N), Arg::Opts(TEXT_OPTS)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "number", &[v("n", N), v("x", N), v("y", N), Arg::Opts(TEXT_OPTS)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "textWidth", &[v("t", Ty::Text), v("size", N)], N, Act::Pure),
    // G-10: Rich multi-line text (`CANVAS.md` §8.10)
    f(
        Ns::Draw,
        "textBox",
        &[v("t", Ty::Text), v("x", N), v("y", N), v("w", N), v("h", N), Arg::Opts(TEXT_BOX_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "textMetrics",
        &[v("t", Ty::Text), v("w", N), Arg::Opts(TEXT_METRICS_OPTS)],
        Ty::Vec3,
        Act::Pure,
    ),
    f(Ns::Draw, "glyphRun", &[v("t", Ty::Text), v("x", N), v("y", N), Arg::Opts(RUN_OPTS)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "pixelText", &[v("t", Ty::Text), v("x", N), v("y", N), v("c", C), Arg::Opts(PIX_OPTS)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "sprite", &[Arg::RefSprite("s"), v("cx", N), v("cy", N), Arg::Opts(SPRITE_OPTS)], Ty::Unit, Act::Draws),
    f(
        Ns::Draw,
        "cat",
        &[v("who", Ty::Enum(CAT)), v("pose", Ty::Enum(POSE)), v("cx", N), v("cy", N), v("size", N), Arg::Opts(CAT_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "zjCat",
        &[
            v("who", Ty::Enum(CAT)),
            v("pose", Ty::Enum(ZJ_POSE)),
            v("face", Ty::Enum(ZJ_FACE)),
            v("cx", N),
            v("cy", N),
            Arg::Opts(ZJ_CAT_OPTS),
        ],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "glyphRow",
        &[v("pool", Ty::Enum(ZJ_POOL)), v("x", N), v("y", N), v("n", N), Arg::Opts(GLYPH_ROW_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(Ns::Draw, "zjStamp", &[v("name", Ty::Enum(ZJ_STAMP)), v("cx", N), v("cy", N), Arg::Opts(ZJ_STAMP_OPTS)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "icon", &[v("name", Ty::Enum(ICON)), v("cx", N), v("cy", N), v("size", N), v("c", C)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "shade", &[v("x", N), v("y", N), v("w", N), v("h", N), Arg::RefFn("f")], Ty::Unit, Act::Draws),
    f(
        Ns::Draw,
        "shadeShape",
        &[v("x", N), v("y", N), v("w", N), v("h", N), Arg::RefFn("f"), Arg::Opts(SHADE_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(
        Ns::Draw,
        "field",
        &[v("scene", Ty::Enum(FIELD_SCENE)), v("x", N), v("y", N), v("w", N), v("h", N), Arg::Opts(FIELD_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(Ns::Draw, "push", &[], Ty::Unit, Act::Draws),
    f(Ns::Draw, "pop", &[], Ty::Unit, Act::Draws),
    f(Ns::Draw, "translate", &[v("dx", N), v("dy", N)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "rotate", &[v("a", N)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "scale", &[v("sx", N), v("sy", N)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "alpha", &[v("a", N)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "clip", &[v("x", N), v("y", N), v("w", N), v("h", N)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "clipRound", &[v("x", N), v("y", N), v("w", N), v("h", N), v("r", N)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "blend", &[v("mode", Ty::Enum(BLEND_MODE))], Ty::Unit, Act::Draws),
    // G-07: one instanced `PARTICLES` op for a whole pool.
    f(Ns::Draw, "particles", &[v("pool", Ty::Pool), Arg::Opts(PARTICLE_OPTS)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "follow", &[v("what", Ty::Enum(FOLLOW)), Arg::Opts(FOLLOW_OPTS)], Ty::Unit, Act::Draws),
    // What the key says, centred at `x`, `y`: the theme places it, and only Core knows it.
    f(Ns::Draw, "legend", &[v("x", N), v("y", N), v("c", C)], Ty::Unit, Act::Draws),
    f(Ns::Draw, "ambient", &[v("kind", Ty::Enum(AMBIENT_KIND)), Arg::Opts(AMB_OPTS)], Ty::Unit, Act::Draws),
    live(Ns::Draw, "clock", &[v("x", N), v("y", N), Arg::Opts(CLOCK_OPTS)], Ty::Unit, Act::Draws),
    live(Ns::Draw, "timer", &[v("x", N), v("y", N), Arg::Opts(TIMER_OPTS)], Ty::Unit, Act::Draws),
    live(
        Ns::Draw,
        "progress",
        &[v("x", N), v("y", N), v("w", N), v("h", N), v("c", C), Arg::Opts(PROGRESS_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    f(Ns::Draw, "a11y", &[v("t", Ty::Text), Arg::Opts(A11Y_OPTS)], Ty::Unit, Act::Draws),
    f(Ns::Rand, "next", &[], N, Act::Rand),
    f(Ns::Rand, "range", &[v("lo", N), v("hi", N)], N, Act::Rand),
    f(Ns::Rand, "int", &[v("lo", N), v("hi", N)], N, Act::Rand),
    f(Ns::Rand, "chance", &[v("p", N)], Ty::Bool, Act::Rand),
    f(Ns::Time, "every", &[v("seconds", N)], Ty::Bool, Act::ReadsTime),
    f(Ns::Timer, "after", &[v("tag", Ty::TimerTag), v("seconds", N)], Ty::Unit, Act::Timer),
    f(Ns::Timer, "every", &[v("tag", Ty::TimerTag), v("seconds", N)], Ty::Unit, Act::Timer),
    f(Ns::Timer, "cancel", &[v("tag", Ty::TimerTag)], Ty::Unit, Act::Timer),
    f(Ns::Timer, "clear", &[], Ty::Unit, Act::Timer),
    f(Ns::Timer, "active", &[v("tag", Ty::TimerTag)], Ty::Bool, Act::ReadsTime),
    f(Ns::Timer, "remaining", &[v("tag", Ty::TimerTag)], N, Act::ReadsTime),
    live(Ns::Clock, "at", &[v("hour", N), v("minute", N)], N, Act::ReadsData),
    // How far now lies between two days, each from its midnight: 0 before the first, 1 from the second on.
    f(Ns::Date, "span", &[v("year", N), v("month", N), v("day", N), v("toYear", N), v("toMonth", N), v("toDay", N)], N, Act::ReadsData),
    f(Ns::Pad, "cols", &[v("row", N)], N, Act::ReadsData),
    f(Ns::Pad, "rect", &[v("i", N)], Ty::Rect, Act::ReadsData),
    f(Ns::Pad, "center", &[v("i", N)], Ty::Vec2, Act::ReadsData),
    f(Ns::Pad, "row", &[v("i", N)], N, Act::ReadsData),
    f(Ns::Pad, "col", &[v("i", N)], N, Act::ReadsData),
    f(Ns::Pad, "index", &[v("row", N), v("col", N)], N, Act::ReadsData),
    f(Ns::Pad, "at", &[v("x", N), v("y", N)], N, Act::ReadsData),
    f(Ns::Pad, "down", &[v("i", N)], Ty::Bool, Act::ReadsData),
    f(Ns::Pad, "held", &[v("i", N)], N, Act::ReadsData),
    f(Ns::Touch, "down", &[v("id", N)], Ty::Bool, Act::ReadsData),
    f(Ns::Touch, "pos", &[v("id", N)], Ty::Vec2, Act::ReadsData),
    f(Ns::Sfx, "play", &[v("name", Ty::Enum(SOUND)), Arg::Opts(PLAY_OPTS)], Ty::Unit, Act::Sfx),
    f(Ns::Sfx, "note", &[v("degree", N), Arg::Opts(NOTE_OPTS)], Ty::Unit, Act::Sfx),
    // --- G-16: sfx.synth (CANVAS.md §9.2) ---
    f(Ns::Sfx, "synth", &[Arg::ConstSynth("patch"), Arg::Opts(SYNTH_OPTS)], Ty::Unit, Act::Sfx),
    f(Ns::Haptic, "tap", &[v("strength", Ty::Enum(HAPTIC))], Ty::Unit, Act::Haptic),
    // G-13: the VM pool builtins (CANVAS.md §8.12).
    f(
        Ns::Particles,
        "emit",
        &[v("pool", Ty::Pool), v("n", N), v("x", N), v("y", N), Arg::Opts(EMIT_OPTS)],
        Ty::Unit,
        Act::Pool,
    ),
    f(Ns::Particles, "step", &[v("pool", Ty::Pool), Arg::Opts(STEP_OPTS)], Ty::Unit, Act::Pool),
    // `asset.image` has placement and id rules of its own (§9.5, `E-AST-*`).
    f(Ns::Asset, "image", &[v("id", Ty::Str)], Ty::Image, Act::Pure),
    f(Ns::Asset, "width", &[v("i", Ty::Image)], N, Act::Pure),
    f(Ns::Asset, "height", &[v("i", Ty::Image)], N, Act::Pure),
    // --- G-08: Paths (`draw.path` + `path.*`, CANVAS.md §8.9) ---
    f(Ns::Draw, "path", &[v("c", C), Arg::Opts(PATH_OPTS)], Ty::Unit, Act::Draws),
    f(Ns::Path, "move", &[v("x", N), v("y", N)], Ty::Unit, Act::DrawsPath),
    f(Ns::Path, "line", &[v("x", N), v("y", N)], Ty::Unit, Act::DrawsPath),
    f(Ns::Path, "quad", &[v("cx", N), v("cy", N), v("x", N), v("y", N)], Ty::Unit, Act::DrawsPath),
    f(
        Ns::Path,
        "cubic",
        &[v("c1x", N), v("c1y", N), v("c2x", N), v("c2y", N), v("x", N), v("y", N)],
        Ty::Unit,
        Act::DrawsPath,
    ),
    f(Ns::Path, "close", &[], Ty::Unit, Act::DrawsPath),
    // The segments after it belong to this edge of the panel (PET_OUTFIT §3.2).
    f(Ns::Path, "edge", &[Arg::RefEdge("edge")], Ty::Unit, Act::DrawsPath),
    f(
        Ns::Draw,
        "image",
        &[v("i", Ty::Image), v("x", N), v("y", N), v("w", N), v("h", N), Arg::Opts(IMAGE_OPTS)],
        Ty::Unit,
        Act::Draws,
    ),
    // G-15: structured constant haptic pattern (CANVAS.md §9.2).
    f(Ns::Haptic, "pattern", &[v("segs", Ty::HapticPattern)], Ty::Unit, Act::Haptic),
    // G-17: multi-touch gestures (CANVAS.md §7.3)
    f(Ns::Touch, "delta", &[v("id", N)], Ty::Vec2, Act::ReadsData),
    // CANVAS-LIMITS G-9: pressure. Listed in `host_abi::LATE`, so it never renumbers a shipped `fn_id`.
    f(Ns::Touch, "force", &[v("id", N)], N, Act::ReadsData),
    // CANVAS-LIMITS G-8: continuous haptic level; `host_abi::LATE` pins its fn_id.
    // CANVAS-LIMITS G-7: `sfx.synth` with a per-call LFSR seed (a new fn: `sfx.synth`'s arity is frozen).
    f(Ns::Sfx, "synthSeed", &[Arg::ConstSynth("patch"), v("seed", N), Arg::Opts(SYNTH_OPTS)], Ty::Unit, Act::Sfx),
    f(Ns::Haptic, "level", &[v("strength", N), Arg::Opts(HAPTIC_LEVEL_OPTS)], Ty::Unit, Act::Haptic),
];

/// The host function `ns.name`, or the bare `a11y`.
pub fn host_fn(ns: Ns, name: &str) -> Option<&'static HostFn> {
    if name == "a11y" {
        return None;
    }
    HOST_FNS.iter().find(|h| h.ns == ns && h.name == name)
}

/// `a11y(t, {value})`, the one host function without a namespace prefix.
pub fn a11y() -> Option<&'static HostFn> {
    HOST_FNS.iter().find(|h| h.name == "a11y")
}

/// A host constant folded from `cart` (§6.1, §6.3).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum HostConst {
    PadCount,
    PadRows,
    SessionSteps,
}

/// The type of a snapshot value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SnapTy {
    Ty(Ty),
    /// A number known at check time.
    Const(HostConst),
    /// `session.state`: the enum of `cart.states`.
    SessionState,
}

/// A value read from a namespace: `time.dt`, `box.w`, `battery.level`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Snap {
    pub ns: Ns,
    pub name: &'static str,
    pub ty: SnapTy,
}

const fn s(ns: Ns, name: &'static str, ty: Ty) -> Snap {
    Snap { ns, name, ty: SnapTy::Ty(ty) }
}

/// Every snapshot value except `kit.*` (the kit table) and `L.*` (the phrases).
pub const SNAPSHOTS: &[Snap] = &[
    s(Ns::Time, "tick", N),
    s(Ns::Time, "dt", N),
    s(Ns::Time, "t", N),
    s(Ns::Time, "rate", N),
    s(Ns::Device, "scheme", Ty::Enum(APPEARANCE)),
    s(Ns::Device, "reduceMotion", Ty::Bool),
    s(Ns::Device, "lowPower", Ty::Bool),
    s(Ns::Device, "locale", Ty::Enum(LOCALE)),
    s(Ns::Box, "w", N),
    s(Ns::Box, "h", N),
    s(Ns::Box, "barY", N),
    s(Ns::Box, "barH", N),
    s(Ns::Box, "typing", Ty::Bool),
    s(Ns::Box, "barX", N),
    s(Ns::Box, "barW", N),
    s(Ns::ThisKey, "x", N),
    s(Ns::ThisKey, "y", N),
    s(Ns::ThisKey, "w", N),
    s(Ns::ThisKey, "h", N),
    s(Ns::ThisKey, "row", N),
    s(Ns::ThisKey, "col", N),
    s(Ns::ThisKey, "role", N),
    s(Ns::ThisKey, "index", N),
    s(Ns::ThisKey, "count", N),
    s(Ns::ThisKey, "dimmed", Ty::Bool),
    s(Ns::ThisKey, "name", Ty::Enum(KEY_NAME)),
    // Whether the key has a mark in its corner.
    s(Ns::ThisKey, "hint", Ty::Bool),
    s(Ns::ThisKey, "headX", N),
    s(Ns::ThisKey, "headY", N),
    s(Ns::ThisKey, "headW", N),
    s(Ns::ThisKey, "headH", N),
    s(Ns::Clock, "hour", N),
    s(Ns::Clock, "minute", N),
    s(Ns::Clock, "dayFrac", N),
    s(Ns::Date, "year", N),
    s(Ns::Date, "month", N),
    s(Ns::Date, "day", N),
    s(Ns::Date, "weekday", N),
    s(Ns::Date, "dayOfYear", N),
    s(Ns::Battery, "level", N),
    s(Ns::Battery, "charging", Ty::Bool),
    Snap { ns: Ns::Session, name: "state", ty: SnapTy::SessionState },
    s(Ns::Session, "step", N),
    Snap { ns: Ns::Session, name: "steps", ty: SnapTy::Const(HostConst::SessionSteps) },
    s(Ns::Session, "kind", Ty::Enum(SESSION_KIND)),
    s(Ns::Session, "startedAt", N),
    s(Ns::Session, "endsAt", N),
    s(Ns::Session, "minutes", N),
    Snap { ns: Ns::Pad, name: "count", ty: SnapTy::Const(HostConst::PadCount) },
    Snap { ns: Ns::Pad, name: "rows", ty: SnapTy::Const(HostConst::PadRows) },
    s(Ns::Pad, "anyDown", Ty::Bool),
    s(Ns::Touch, "count", N),
    // G-17: multi-touch gestures (CANVAS.md §7.3)
    s(Ns::Touch, "pinch", N),
    s(Ns::Touch, "rotate", N),
    s(Ns::Touch, "swipe", Ty::Enum(TOUCH_SWIPE)),
    s(Ns::Touch, "hasForce", Ty::Bool),
    // G-18: opt-in device motion (`CANVAS.md` §7.5).
    s(Ns::Motion, "available", Ty::Bool),
    s(Ns::Motion, "gravity", Ty::Vec3),
    s(Ns::Motion, "tilt", Ty::Vec2),
];

pub fn snapshot(ns: Ns, name: &str) -> Option<&'static Snap> {
    SNAPSHOTS.iter().find(|s| s.ns == ns && s.name == name)
}

/// Every name that may follow `ns.`, for did-you-mean.
pub fn members(ns: Ns) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = SNAPSHOTS.iter().filter(|s| s.ns == ns).map(|s| s.name).collect();
    out.extend(HOST_FNS.iter().filter(|h| h.ns == ns && h.name != "a11y").map(|h| h.name));
    match ns {
        Ns::Kit => out.extend(crate::host::KIT_TOKENS.iter().map(|t| t.name)),
        Ns::L => out.extend(PHRASES),
        _ => {}
    }
    out
}
