//! `prompts.json`: the AI prompt templates of AI_PROMPTS.md, extracted, with
//! every build-time slot filled (`{{LANG_NAME}}` = 喵嗚（Mew）).
//!
//! What is assembled here, and how (each step is the specification's own):
//! T-REACT is T-THEME up to its 【著色器】 section followed by §5's text
//! (§5: "T-THEME 的全文，把【著色器】【紅線】【旗艦範例】和結尾換成下面這幾段");
//! the canvas tables come from §6.2; a `deco.*` host's `{{HOST_RULES}}` is its
//! §7.2 text followed by the four table lines of T-CANVAS that hold exactly
//! the four tables §7.2 names (`DRAW_TABLE`, `CAT_TABLE`, `ICON_TABLE`,
//! `PHRASES`). What is left for the page is listed per template in `slots`.

use crate::spec::{fences, items, only_fence, section, Inline, Item};
use serde::Serialize;
use std::collections::BTreeMap;

pub const LANG_NAME: &str = "喵嗚（Mew）";

#[derive(Serialize, Debug)]
pub struct Prompts {
    pub lang_name: &'static str,
    pub source: &'static str,
    /// The text that ends every template; the wish goes right after it.
    pub wish_marker: &'static str,
    pub card: String,
    /// The card's sections `A`…`I`, for the repair prompt's `{{CARD_SLICES}}`.
    pub card_sections: BTreeMap<String, String>,
    pub templates: Vec<Template>,
    /// §6.2's sprite paragraph, for hosts that need sprites.
    pub sprite_rules: String,
    pub wishes: Vec<Wish>,
    pub repair: Repair,
}

#[derive(Serialize, Debug)]
pub struct Template {
    pub id: String,
    pub title: String,
    pub hosts: Vec<String>,
    /// Slots still in `text` (`{{HOST}}`, `{{HOST_RULES}}`, `{{KIT_BLOCK}}`).
    pub slots: Vec<String>,
    pub text: String,
    /// `{{HOST_RULES}}` by host, filled; T-DECO only.
    pub host_rules: BTreeMap<String, String>,
}

#[derive(Serialize, Debug)]
pub struct Wish {
    pub template: String,
    pub host: Option<String>,
    pub text: String,
}

#[derive(Serialize, Debug)]
pub struct Repair {
    /// §8.2, slots `{{SOURCE}}`, `{{DIAGNOSTICS}}`, `{{RUNTIME_NOTES}}`,
    /// `{{CARD_SLICES}}` left in.
    pub text: String,
    /// §8.4: inserted after 【修復任務】 on the second round.
    pub second_round: String,
    /// §8.5, slots `{{SOURCE}}`, `{{MAX_LINES}}` left in.
    pub truncated: String,
    /// §8.3, one row per line of the table.
    pub slices: Vec<Slice>,
}

#[derive(Serialize, Debug)]
pub struct Slice {
    /// The code patterns of the row (`E-LEX-*`, `E-SYN-002`).
    pub codes: Vec<String>,
    /// The cell text of 代碼類別 (it can carry a condition).
    pub when: String,
    /// Card section letters this row attaches.
    pub sections: Vec<String>,
    /// The cell text of 附上的語法卡段落.
    pub attach: String,
    /// 額外一句; empty for the table's dash.
    pub extra: String,
    /// The row says no repair prompt is produced.
    pub no_prompt: bool,
}

/// Extracts and assembles everything from the text of AI_PROMPTS.md.
pub fn extract(ai_prompts_md: &str) -> Result<Prompts, String> {
    let all = items(ai_prompts_md);
    let sec = |level, prefix| section(&all, level, prefix).map_err(|e| format!("AI_PROMPTS.md: {e}"));
    let card = only_fence(sec(2, "3.")?, "text", "AI_PROMPTS.md §3")?.to_string();
    let theme = only_fence(sec(2, "4.")?, "text", "AI_PROMPTS.md §4")?;
    let react_tail = only_fence(sec(2, "5.")?, "text", "AI_PROMPTS.md §5")?;
    let canvas = only_fence(sec(3, "6.1")?, "text", "AI_PROMPTS.md §6.1")?;
    let (tables, sprite_rules) = canvas_tables(sec(3, "6.2")?)?;
    let deco = only_fence(sec(3, "7.3")?, "text", "AI_PROMPTS.md §7.3")?;
    let cut = theme.find("\n【著色器】\n").ok_or("AI_PROMPTS.md §4: no 【著色器】 section to replace")?;
    let react = format!("{}\n{react_tail}", theme.get(..cut).unwrap_or(""));

    let mut fill = tables.clone();
    fill.insert("CARD".into(), card.clone());
    let table_lines = table_lines(canvas)?;
    let mut host_rules = BTreeMap::new();
    for rule in fences(sec(3, "7.2")?, "text") {
        let host = host_of(rule).ok_or("AI_PROMPTS.md §7.2: a host rule without 【這個宿主給你的東西：…】")?;
        let text = substitute(&format!("{}\n{table_lines}", rule.trim_end()), &fill, &[])?;
        host_rules.insert(host, text);
    }
    let titles = template_titles(&all);
    let title = |id: &str| titles.get(id).cloned().ok_or(format!("AI_PROMPTS.md: no heading for {id}"));
    let one_host = |text: &str, id: &str| host_of(text).map(|h| vec![h]).ok_or(format!("{id}: no host line"));
    let templates = vec![
        template("T-THEME", title("T-THEME")?, one_host(theme, "T-THEME")?, theme, &fill, &[])?,
        template("T-REACT", title("T-REACT")?, one_host(&react, "T-REACT")?, &react, &fill, &[])?,
        template("T-CANVAS", title("T-CANVAS")?, one_host(canvas, "T-CANVAS")?, canvas, &fill, &[])?,
        Template {
            host_rules,
            ..template("T-DECO", title("T-DECO")?, Vec::new(), deco, &fill, &["HOST", "HOST_RULES", "KIT_BLOCK"])?
        },
    ];
    let mut templates = templates;
    if let Some(d) = templates.last_mut() {
        d.hosts = d.host_rules.keys().cloned().collect();
    }
    let repair = Repair {
        text: substitute(only_fence(sec(3, "8.2")?, "text", "§8.2")?, &fill, &["SOURCE", "DIAGNOSTICS", "RUNTIME_NOTES", "CARD_SLICES"])?,
        second_round: only_fence(sec(3, "8.4")?, "text", "§8.4")?.to_string(),
        truncated: substitute(only_fence(sec(3, "8.5")?, "text", "§8.5")?, &fill, &["SOURCE", "MAX_LINES"])?,
        slices: slices(sec(3, "8.3")?)?,
    };
    Ok(Prompts {
        lang_name: LANG_NAME,
        source: "docs/mew/AI_PROMPTS.md",
        wish_marker: "【我的需求】：",
        card_sections: card_sections(&substitute(&card, &fill, &[])?),
        card: substitute(&card, &fill, &[])?,
        templates,
        sprite_rules,
        wishes: wishes(sec(2, "10.")?)?,
        repair,
    })
}

fn template(
    id: &str,
    title: String,
    hosts: Vec<String>,
    text: &str,
    fill: &BTreeMap<String, String>,
    left: &[&str],
) -> Result<Template, String> {
    Ok(Template {
        id: id.to_string(),
        title,
        hosts,
        slots: left.iter().map(|s| (*s).to_string()).collect(),
        text: substitute(text, fill, left).map_err(|e| format!("{id}: {e}"))?,
        host_rules: BTreeMap::new(),
    })
}

/// Fills `{{NAME}}` from `fill` and `{{LANG_NAME}}`; a slot that is neither
/// filled nor in `left` fails the build.
fn substitute(text: &str, fill: &BTreeMap<String, String>, left: &[&str]) -> Result<String, String> {
    let mut out = text.to_string();
    for (name, value) in fill {
        out = out.replace(&format!("{{{{{name}}}}}"), value);
    }
    out = out.replace("{{LANG_NAME}}", LANG_NAME);
    let mut rest = out.as_str();
    while let Some(open) = rest.find("{{") {
        let after = rest.get(open + 2..).unwrap_or("");
        let close = after.find("}}").ok_or("an unclosed `{{`")?;
        let name = after.get(..close).unwrap_or("");
        if !left.contains(&name) {
            return Err(format!("slot `{{{{{name}}}}}` is not filled"));
        }
        rest = after.get(close + 2..).unwrap_or("");
    }
    Ok(out)
}

/// §6.2: `` `{{X}}`：`value` `` paragraphs, and `` `{{X}}`： `` followed by a
/// fenced block; the one fenced block that belongs to no slot is the sprite
/// paragraph.
fn canvas_tables(items: &[Item]) -> Result<(BTreeMap<String, String>, String), String> {
    let mut tables = BTreeMap::new();
    let mut pending: Option<String> = None;
    let mut loose = Vec::new();
    for item in items {
        match item {
            Item::Para(Inline { codes, .. }) => {
                let slot = codes.first().and_then(|c| c.strip_prefix("{{")).and_then(|c| c.strip_suffix("}}"));
                match (slot, codes.get(1)) {
                    (Some(name), Some(value)) => {
                        tables.insert(name.to_string(), value.clone());
                    }
                    (Some(name), None) => pending = Some(name.to_string()),
                    _ => pending = None,
                }
            }
            Item::Code { text, .. } => match pending.take() {
                Some(name) => {
                    tables.insert(name, text.trim_end().to_string());
                }
                None => loose.push(text.trim_end().to_string()),
            },
            _ => {}
        }
    }
    for need in ["DRAW_TABLE", "CAT_TABLE", "ICON_TABLE", "SFX_TABLE", "PHRASES"] {
        if !tables.contains_key(need) {
            return Err(format!("AI_PROMPTS.md §6.2: no value for {{{{{need}}}}}"));
        }
    }
    match loose.as_slice() {
        [sprite] => Ok((tables, sprite.clone())),
        other => Err(format!("AI_PROMPTS.md §6.2: expected one sprite block, found {}", other.len())),
    }
}

/// The lines of T-CANVAS from `{{DRAW_TABLE}}` to the line with `{{PHRASES}}`.
fn table_lines(canvas: &str) -> Result<String, String> {
    let lines: Vec<&str> = canvas.lines().collect();
    let from = lines.iter().position(|l| l.trim() == "{{DRAW_TABLE}}");
    let to = lines.iter().position(|l| l.contains("{{PHRASES}}"));
    match (from, to) {
        (Some(a), Some(b)) if a < b => Ok(lines.get(a..=b).unwrap_or(&[]).join("\n")),
        _ => Err("AI_PROMPTS.md §6.1: the table lines {{DRAW_TABLE}} … {{PHRASES}} are missing".to_string()),
    }
}

/// `【這個宿主給你的東西：deco.widget（桌面小工具）】` → `deco.widget`.
fn host_of(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.starts_with("【這個宿主給你的東西："))?;
    let rest = line.strip_prefix("【這個宿主給你的東西：")?;
    let end = rest.find(['（', '】'])?;
    Some(rest.get(..end)?.trim().to_string()).filter(|h| !h.is_empty())
}

/// `## 4. 模板 T-THEME：鍵盤主題` → (`T-THEME`, `鍵盤主題`).
fn template_titles(all: &[Item]) -> BTreeMap<String, String> {
    all.iter()
        .filter_map(|i| match i {
            Item::Heading { level: 2, text } => {
                let (_, rest) = text.split_once("模板 ")?;
                let (id, title) = rest.split_once('：')?;
                Some((id.trim().to_string(), title.trim().to_string()))
            }
            _ => None,
        })
        .collect()
}

/// The card's lines grouped under their `A.` … `I.` section lines.
fn card_sections(card: &str) -> BTreeMap<String, String> {
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in card.lines() {
        let mut chars = line.chars();
        if let (Some(c @ 'A'..='Z'), Some('.')) = (chars.next(), chars.next()) {
            current = Some(c.to_string());
        }
        if let Some(key) = &current {
            let entry = out.entry(key.clone()).or_default();
            entry.push_str(line);
            entry.push('\n');
        }
    }
    out
}

fn table_rows(items: &[Item], what: &str) -> Result<Vec<Vec<Inline>>, String> {
    items
        .iter()
        .find_map(|i| match i {
            Item::Table(rows) => Some(rows.iter().skip(1).cloned().collect()),
            _ => None,
        })
        .ok_or(format!("AI_PROMPTS.md {what}: no table"))
}

fn slices(items: &[Item]) -> Result<Vec<Slice>, String> {
    table_rows(items, "§8.3")?
        .into_iter()
        .map(|row| match row.as_slice() {
            [when, attach, extra] => Ok(Slice {
                codes: when.codes.clone(),
                when: when.text.clone(),
                sections: attach
                    .text
                    .split('、')
                    .map(str::trim)
                    .filter(|s| s.len() == 1 && s.chars().all(|c| c.is_ascii_uppercase()))
                    .map(str::to_string)
                    .collect(),
                attach: attach.text.clone(),
                extra: if extra.text.trim() == "—" { String::new() } else { extra.text.clone() },
                no_prompt: attach.text.trim() == "不產生修復提示",
            }),
            _ => Err("AI_PROMPTS.md §8.3: a row without three cells".to_string()),
        })
        .collect()
}

fn wishes(items: &[Item]) -> Result<Vec<Wish>, String> {
    table_rows(items, "§10")?
        .into_iter()
        .map(|row| match row.as_slice() {
            [_, template, wish, _] => Ok(Wish {
                template: template.text.split('（').next().unwrap_or("").trim().to_string(),
                host: template.codes.first().cloned(),
                text: wish.text.clone(),
            }),
            _ => Err("AI_PROMPTS.md §10: a row without four cells".to_string()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_slot_is_filled_or_declared_left() {
        let fill = BTreeMap::from([("CARD".to_string(), "【{{LANG_NAME}} 卡】".to_string())]);
        assert_eq!(substitute("{{CARD}}\n{{HOST}}", &fill, &["HOST"]).unwrap(), "【喵嗚（Mew） 卡】\n{{HOST}}");
        assert!(substitute("{{CARD}} {{KIT_BLOCK}}", &fill, &[]).is_err());
        assert!(substitute("{{CARD", &fill, &[]).is_err());
    }

    #[test]
    fn host_lines_and_template_headings_are_read() {
        assert_eq!(host_of("x\n【這個宿主給你的東西：deco.widget（桌面小工具）】\n").as_deref(), Some("deco.widget"));
        assert_eq!(host_of("【這個宿主給你的東西：keyboard.theme】").as_deref(), Some("keyboard.theme"));
        assert_eq!(host_of("沒有宿主"), None);
        let titles = template_titles(&items("## 4. 模板 T-THEME：鍵盤主題\n"));
        assert_eq!(titles.get("T-THEME").map(String::as_str), Some("鍵盤主題"));
    }
}
