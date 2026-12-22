//! What to say about a character the program layer does not have
//! (LANGUAGE.md §13, the `N-NRM-023` row: full-width punctuation and HTML
//! entities are not repaired; the fix line names the ASCII character).

/// Full-width and other look-alike punctuation, and the ASCII it stands for.
const LOOKALIKES: [(char, &str); 24] = [
    ('（', "("),
    ('）', ")"),
    ('：', ":"),
    ('，', ","),
    ('；', ";"),
    ('｛', "{"),
    ('｝', "}"),
    ('［', "["),
    ('］', "]"),
    ('＝', "="),
    ('＋', "+"),
    ('－', "-"),
    ('＊', "*"),
    ('／', "/"),
    ('＜', "<"),
    ('＞', ">"),
    ('！', "!"),
    ('？', "?"),
    ('．', "."),
    ('＃', "#"),
    ('＂', "\""),
    ('、', ","),
    ('×', "*"),
    ('÷', "/"),
];

/// HTML entities a chat window may leave behind.
const ENTITIES: [(&str, &str); 5] =
    [("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&"), ("&quot;", "\""), ("&#39;", "\"")];

/// An illegal piece of text: how many bytes it covers, what to call it and
/// the one-sentence fix.
pub(crate) struct Illegal {
    pub len: usize,
    pub message: String,
    pub fix: String,
}

/// Describes the illegal character at the start of `rest` (not empty).
pub(crate) fn describe(rest: &str) -> Illegal {
    for (entity, ascii) in ENTITIES {
        if rest.starts_with(entity) {
            return Illegal {
                len: entity.len(),
                message: format!("HTML entity `{entity}` is not part of the language"),
                fix: format!("replace `{entity}` with `{ascii}`."),
            };
        }
    }
    let Some(c) = rest.chars().next() else {
        return Illegal { len: 0, message: String::new(), fix: String::new() };
    };
    let len = c.len_utf8();
    if let Some((_, ascii)) = LOOKALIKES.iter().find(|(wide, _)| *wide == c) {
        return Illegal {
            len,
            message: format!("full-width or look-alike character `{c}`"),
            fix: format!("replace `{c}` with the ASCII character `{ascii}`."),
        };
    }
    let (message, fix) = match c {
        '\'' => (
            "single quotes do not delimit a string".to_string(),
            "write the string with double quotes, as in \"name\".".to_string(),
        ),
        '&' => ("`&` alone is not an operator".to_string(), "write `&&` for logical and.".to_string()),
        '$' => (
            "`$` is only the start of a `${ }` slot in a declaration block".to_string(),
            "remove the `$`; inside program code write the expression itself.".to_string(),
        ),
        '`' => (
            "a backtick is not part of the language".to_string(),
            "remove the backtick; if this is a Markdown fence, keep only the script inside it."
                .to_string(),
        ),
        c if c.is_control() => (
            format!("control character U+{:04X}", c as u32),
            "remove the control character.".to_string(),
        ),
        c if !c.is_ascii() => (
            format!("character `{c}` is not allowed outside a string"),
            "use ASCII letters, digits and `_` for names, and put other text in a \"string\"."
                .to_string(),
        ),
        c => (format!("illegal character `{c}`"), format!("remove the `{c}`.")),
    };
    Illegal { len, message, fix }
}
