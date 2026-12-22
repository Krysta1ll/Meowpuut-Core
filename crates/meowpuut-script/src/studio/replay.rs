//! Replay capability check (CORE_API C21): how a theme is drawn on a given
//! extension, so the author sees what the user sees. The rules are PLAN §1
//! ("相容與退路") and §8 item 11: a replayer that meets an opcode it does
//! not know refuses the whole list.

/// What the extension can do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Replayer {
    /// Highest `MDL1` version the replayer draws (2, 3 or 4).
    pub mdl1: u8,
    /// Highest `THM1` format the extension opens; 0 = none (a pre-THM build).
    pub thm_format: u16,
}

/// What the theme needs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ThemeNeeds {
    pub mdl1: u8,
    pub thm_format: u16,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Situation {
    pub full_access: bool,
    pub secure_field: bool,
    /// The layout failed validation at run time (E-LAY-…).
    pub layout_invalid: bool,
}

impl Situation {
    pub const NORMAL: Situation = Situation { full_access: true, secure_field: false, layout_invalid: false };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Playback {
    /// Drawn as written.
    Full,
    /// Drawn as written; the theme's sounds fall back to the system's.
    FullSystemSound,
    /// The static snapshot (MDL1 v2): the palette on the default grid.
    StaticSnapshot,
    /// The theme's own declarative rules failed; colours and keycaps stay on
    /// `deck: grid` + `bar: line` (PLAN §2.8).
    KeepStyleOnGrid,
    /// The built-in default look.
    BuiltinDefault,
}

/// How `needs` is drawn by `replayer` in `now`. Reasons are listed by
/// [`reasons`]; this is the single verdict.
pub fn playback(needs: ThemeNeeds, replayer: Replayer, now: Situation) -> Playback {
    if now.secure_field || replayer.thm_format < needs.thm_format.min(1) {
        return Playback::BuiltinDefault;
    }
    if replayer.mdl1 < needs.mdl1 {
        return if replayer.mdl1 >= 2 { Playback::StaticSnapshot } else { Playback::BuiltinDefault };
    }
    if now.layout_invalid {
        return Playback::KeepStyleOnGrid;
    }
    if !now.full_access {
        return Playback::FullSystemSound;
    }
    Playback::Full
}

/// A sentence per cause, for the preview's note.
pub fn reasons(needs: ThemeNeeds, replayer: Replayer, now: Situation) -> Vec<&'static str> {
    let mut out = Vec::new();
    if now.secure_field {
        out.push("a secure field: the keyboard shows its built-in look");
    }
    if replayer.thm_format < needs.thm_format.min(1) {
        out.push("this keyboard version does not open this theme format");
    }
    if replayer.mdl1 < needs.mdl1 {
        out.push("this keyboard version cannot draw the theme's newer drawing commands");
    }
    if now.layout_invalid {
        out.push("the layout failed a check on this screen; colours stay, positions fall back to the grid");
    }
    if !now.full_access {
        out.push("full access is off: sounds fall back to the system's");
    }
    out
}
