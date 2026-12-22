//! Front matter of a content page (site DESIGN.md §3): `title`, `order`,
//! `sources`, `verified`.
//!
//! The block is a strict subset of YAML and is parsed as exactly that subset:
//! `key: value` lines and a `key:` line followed by `  - item` lines. Any
//! other shape, an unknown or repeated key, or a missing key fails the build
//! rather than being guessed at.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontMatter {
    pub title: String,
    pub order: u32,
    pub sources: Vec<String>,
    pub verified: String,
}

/// Splits `text` into its front matter and the Markdown body. The second
/// value is the number of lines before the body, for error positions.
pub fn split(text: &str) -> Result<(FrontMatter, &str, usize), String> {
    let rest = text.strip_prefix("---\n").ok_or("the file must start with a `---` front matter line")?;
    let end = rest.find("\n---\n").ok_or("front matter is not closed by a `---` line")?;
    let block = rest.get(..end).unwrap_or("");
    let body = rest.get(end + "\n---\n".len()..).unwrap_or("");
    let lines_before = block.lines().count() + 2;
    Ok((parse(block)?, body, lines_before))
}

fn parse(block: &str) -> Result<FrontMatter, String> {
    let mut title = None;
    let mut order = None;
    let mut sources: Option<Vec<String>> = None;
    let mut verified = None;
    let mut in_list = false;
    for (i, line) in block.lines().enumerate() {
        let at = i + 2;
        if let Some(item) = line.strip_prefix("  - ") {
            match (&mut sources, in_list) {
                (Some(list), true) => list.push(item.trim().to_string()),
                _ => return Err(format!("line {at}: a list item outside `sources:`")),
            }
            continue;
        }
        in_list = false;
        let (key, value) = line.split_once(':').ok_or(format!("line {at}: expected `key: value`"))?;
        let value = value.trim();
        let slot_taken = match key {
            "title" => title.replace(value.to_string()).is_some(),
            "order" => {
                let n = value.parse::<u32>().map_err(|_| format!("line {at}: `order` must be a whole number"))?;
                order.replace(n).is_some()
            }
            "verified" => verified.replace(value.to_string()).is_some(),
            "sources" if value.is_empty() => {
                in_list = true;
                sources.replace(Vec::new()).is_some()
            }
            "sources" => return Err(format!("line {at}: `sources` must be a list of `  - path` lines")),
            other => return Err(format!("line {at}: unknown front matter key `{other}`")),
        };
        if slot_taken {
            return Err(format!("line {at}: `{key}` is given twice"));
        }
    }
    let missing = |k: &str| format!("front matter has no `{k}`");
    let title = title.filter(|t| !t.is_empty()).ok_or_else(|| missing("title"))?;
    let sources = sources.filter(|s| !s.is_empty()).ok_or_else(|| missing("sources"))?;
    Ok(FrontMatter {
        title,
        order: order.ok_or_else(|| missing("order"))?,
        sources,
        verified: verified.ok_or_else(|| missing("verified"))?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_well_formed_block_parses() {
        let text = "---\ntitle: 列舉\norder: 53\nsources:\n  - a.md#3\n  - b.md\nverified: 2026-12-03\n---\n\n# 列舉\n";
        let (fm, body, before) = split(text).unwrap();
        assert_eq!(fm.title, "列舉");
        assert_eq!(fm.order, 53);
        assert_eq!(fm.sources, ["a.md#3", "b.md"]);
        assert_eq!(body, "\n# 列舉\n");
        assert_eq!(before, 8);
    }

    #[test]
    fn unknown_repeated_or_missing_keys_fail() {
        assert!(split("---\ntitle: a\nauthor: b\n---\n").is_err());
        assert!(split("---\ntitle: a\ntitle: b\norder: 1\nsources:\n  - x\nverified: d\n---\n").is_err());
        assert!(split("---\ntitle: a\norder: 1\nverified: d\n---\n").is_err());
        assert!(split("---\ntitle: a\norder: one\nsources:\n  - x\nverified: d\n---\n").is_err());
        assert!(split("# no front matter\n").is_err());
    }
}
