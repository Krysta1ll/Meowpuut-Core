//! Lexical units of the program layer (LANGUAGE.md §3.2, §3.3).
//!
//! The declaration layer is line-based and the sprite layer has two units of
//! its own; neither produces [`Token`]s (see [`super`]).

use crate::span::Span;

/// A unit suffix glued to a number (§3.2). There are exactly five.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Unit {
    /// Degrees; the value is converted to radians.
    Deg,
    /// Milliseconds; converted to seconds.
    Ms,
    /// Seconds.
    S,
    /// Minutes; converted to seconds.
    Min,
    /// Points; not converted.
    Pt,
}

impl Unit {
    pub const ALL: [Unit; 5] = [Unit::Deg, Unit::Ms, Unit::S, Unit::Min, Unit::Pt];

    pub const fn suffix(self) -> &'static str {
        match self {
            Unit::Deg => "deg",
            Unit::Ms => "ms",
            Unit::S => "s",
            Unit::Min => "min",
            Unit::Pt => "pt",
        }
    }

    pub fn from_suffix(text: &str) -> Option<Unit> {
        Unit::ALL.into_iter().find(|u| u.suffix() == text)
    }

    /// The value in the language's base unit (radians, seconds, points).
    pub fn to_base(self, value: f64) -> f64 {
        match self {
            Unit::Deg => value * (std::f64::consts::PI / 180.0),
            Unit::Ms => value / 1000.0,
            Unit::Min => value * 60.0,
            Unit::S | Unit::Pt => value,
        }
    }
}

/// A colour literal, `0xRRGGBBAA`, straight alpha. `#RGB` and `#RRGGBB` are
/// opaque.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Rgba(pub u32);

macro_rules! keywords {
    ($( $variant:ident = $text:literal, )*) => {
        /// A reserved word (§3.3), including the four that 8.0 only reserves
        /// and the type names.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Keyword { $( $variant, )* }

        impl Keyword {
            pub const ALL: &'static [Keyword] = &[ $( Keyword::$variant, )* ];

            pub const fn as_str(self) -> &'static str {
                match self { $( Keyword::$variant => $text, )* }
            }

            pub fn from_text(text: &str) -> Option<Keyword> {
                Keyword::ALL.iter().copied().find(|k| k.as_str() == text)
            }
        }
    };
}

keywords! {
    Let = "let", Var = "var", Fn = "fn", On = "on", View = "view", State = "state",
    Save = "save", Params = "params", Kit = "kit", Cart = "cart", Struct = "struct",
    Sprite = "sprite", Use = "use",
    For = "for", In = "in", If = "if", Else = "else", Return = "return",
    Break = "break", Continue = "continue", True = "true", False = "false",
    While = "while", Loop = "loop", Match = "match", Import = "import",
    Num = "num", Bool = "bool", Str = "str", Text = "text", Color = "color",
    Vec2 = "vec2", Vec3 = "vec3", Vec4 = "vec4", List = "list",
}

impl Keyword {
    /// Reserved for a later tier; using one in 8.0 is `E-TIR-003`.
    pub const fn is_future(self) -> bool {
        matches!(self, Keyword::Loop | Keyword::Match | Keyword::Import)
    }
}

/// Built-in and host namespace and function names that may not be user
/// identifiers either, whatever the host grants (§3.3). The standard function
/// names of §11 join them; that list belongs to the checker's signature table.
pub const RESERVED_NAMESPACES: [&str; 22] = [
    "time", "timer", "rand", "kit", "device", "box", "L", "draw", "path", "asset", "particles", "motion", "a11y",
    "pad", "touch", "sfx", "haptic", "clock", "date", "battery", "session", "thisKey",
];

/// What a program-layer token is.
///
/// The four `Foreign*` kinds are not part of the language. The lexer produces
/// them so that `norm` can rewrite them (`N-NRM-006`, `N-NRM-009`) and the
/// parser can report a precise error when one survives.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum TokenKind {
    /// `[A-Za-z_][A-Za-z0-9_]*` that is not a keyword. The text is the span.
    Ident,
    Keyword(Keyword),
    /// A number as written, before unit conversion.
    Number { value: f64, unit: Option<Unit> },
    /// A `%` glued to the number before it and followed by a line end, the end
    /// of input or one of `) , ] } ;` (§3.2): not an operator. `norm` folds the
    /// pair into one number (`40%` to `0.4`, `N-NRM-011`).
    PercentSuffix,
    Color(Rgba),
    /// A string literal. `content` is the text between the delimiters; `curly`
    /// is set when curly quotes delimited it (`N-NRM-023`).
    Str { content: Span, curly: bool },

    LParen,
    RParen,
    LBracket,
    RBracket,
    LBrace,
    RBrace,
    Comma,
    Semi,
    Colon,
    Dot,
    DotDot,
    Question,
    Arrow,
    Pipe,

    Assign,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,

    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    AndAnd,
    OrOr,
    Bang,

    /// `===`
    ForeignEqEqEq,
    /// `!==`
    ForeignNotEqEq,
    /// `++`
    ForeignIncr,
    /// `--`
    ForeignDecr,

    /// A line break at bracket depth 0. Whether it ends the statement is the
    /// parser's decision (§3.2 "statement end").
    Newline,
    /// End of the lexed range. Always the last token, exactly once.
    Eof,
}

/// A program-layer token.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

impl Token {
    pub fn new(kind: TokenKind, span: Span) -> Token {
        Token { kind, span }
    }
}

/// The sprite layer's `SIZE` unit, `7x5` (§3.2a). The values saturate; the
/// 16×16 limit is checked later (`E-SPR-001`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SpriteSize {
    pub w: u16,
    pub h: u16,
}
