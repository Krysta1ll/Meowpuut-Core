//! HTML text helpers. Every dynamic string reaches the output through
//! [`text`] or [`attr`]; nothing else writes user-controlled text.

/// `s` escaped for element content and for double- or single-quoted
/// attribute values alike.
pub fn text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// `s` escaped for an attribute value (the same escaping as [`text`]).
pub fn attr(s: &str) -> String {
    text(s)
}

/// `s` percent-encoded for a URL fragment: every byte except the RFC 3986
/// unreserved characters (the same set `encodeURIComponent` leaves alone,
/// minus `!'()*`), so `decodeURIComponent` reverses it exactly.
pub fn fragment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The playground link carrying `source` (site DESIGN.md §4, §5: the source
/// travels in the fragment and is never sent to the server).
pub fn play_link(source: &str) -> String {
    format!("/play/#src={}", fragment(source))
}

/// An element id from heading text: blanks become `-`; everything else is
/// kept (HTML ids may hold any non-blank character).
pub fn id_from(text: &str) -> String {
    let joined: Vec<&str> = text.split_whitespace().collect();
    let id = joined.join("-");
    if id.is_empty() {
        "section".to_string()
    } else {
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragment_round_trips_through_percent_decoding() {
        let src = "@meow 8.0\nlet 貓 = \"#a b\" // 100%\n";
        let enc = fragment(src);
        assert!(enc.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~%".contains(&b)));
        let mut bytes = Vec::new();
        let raw = enc.as_bytes();
        let mut i = 0;
        while i < raw.len() {
            if raw[i] == b'%' {
                bytes.push(u8::from_str_radix(&enc[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                bytes.push(raw[i]);
                i += 1;
            }
        }
        assert_eq!(String::from_utf8(bytes).unwrap(), src);
    }

    #[test]
    fn escaping_covers_markup_characters() {
        assert_eq!(text("<a & b>"), "&lt;a &amp; b&gt;");
        assert_eq!(text("'"), "&#39;");
        assert_eq!(attr("\"x\" <y>"), "&quot;x&quot; &lt;y&gt;");
    }
}
