//! The kit tokens of LANGUAGE.md §9.3: the role names components share.
//!
//! This is the specification's `host::kit_map`, the single copy of the table.
//! Only the names and types are here; how a token resolves against a theme's
//! baked palette or an official skin is the bake's business (out of scope for
//! L1's Rust part), and the two right-hand columns of the §9.3 table are kept
//! as data for it.

/// The type of a kit token.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum KitType {
    /// A light/dark pair, resolved by appearance when read.
    Color,
    /// A length in points.
    Points,
    /// `surface.material`: a closed enum owned by the legacy schema.
    Material,
    /// The first motif name, a `str`.
    Motif,
    /// `"system" | "rounded" | "serif" | "mono" | "pixel"`
    Font,
    /// The current appearance, a `bool`.
    Dark,
}

/// The values of `kit.font`.
pub const KIT_FONTS: [&str; 5] = ["system", "rounded", "serif", "mono", "pixel"];

/// One row of the §9.3 table.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct KitToken {
    /// The name after `kit.`.
    pub name: &'static str,
    pub ty: KitType,
    /// The UGC palette field it reads.
    pub ugc: &'static str,
    /// The official skin token it reads, with the table's fallbacks.
    pub official: &'static str,
}

const fn token(
    name: &'static str,
    ty: KitType,
    ugc: &'static str,
    official: &'static str,
) -> KitToken {
    KitToken { name, ty, ugc, official }
}

/// Every kit token. Only these names may appear after `kit.` (`E-KIT-001`)
/// and as keys of a `kit { }` block.
pub const KIT_TOKENS: [KitToken; 20] = [
    token("deck", KitType::Color, "deck[0]", "paper"),
    token("deck2", KitType::Color, "deck[1] (else deck[0])", "paper2"),
    token("bar", KitType::Color, "barBg", "paper2"),
    token("ink", KitType::Color, "ink", "ink"),
    token("inkSoft", KitType::Color, "inkSecondary", "inkSecondary"),
    token("pill", KitType::Color, "pill[0]", "pill[0]"),
    token("pill2", KitType::Color, "pill[1]", "pill[1]"),
    token("pillText", KitType::Color, "pillText", "pillText"),
    token("accent", KitType::Color, "accent", "accent"),
    token("accent2", KitType::Color, "(none; accent)", "stamp"),
    token("key", KitType::Color, "keyChar", "(none; paper2)"),
    token("keyUtil", KitType::Color, "keyUtility", "(none; paper2)"),
    token("keyText", KitType::Color, "keyText", "(none; ink)"),
    token("border", KitType::Color, "keyBorder", "(none; inkSecondary)"),
    token("radius", KitType::Points, "keycap r", ""),
    token("stroke", KitType::Points, "keycap border", ""),
    token("material", KitType::Material, "surface.material", ""),
    token("motif", KitType::Motif, "first motif name", ""),
    token("font", KitType::Font, "type.font", ""),
    token("dark", KitType::Dark, "current appearance", ""),
];

/// The token with this name.
pub fn kit_token(name: &str) -> Option<&'static KitToken> {
    KIT_TOKENS.iter().find(|t| t.name == name)
}
