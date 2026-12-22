//! The site's languages and the words the generator writes itself (chrome,
//! captions, generated tables). They come from the site's own message
//! catalogues (`Meowpuut-Universe/web/i18n/<locale>.json`), so the docs and
//! the rest of the site say the same thing. Every key in [`KEYS`] must be in
//! every catalogue: a missing one fails the build, never falls back.

use std::collections::HashMap;
use std::path::Path;

/// The site's locales, in the order the site lists them. `zh-Hant` is the
/// language the content is written in first.
pub const LOCALES: [&str; 4] = ["zh-Hant", "zh-Hans", "en", "ja"];

/// Every catalogue key the generator reads.
pub const KEYS: [&str; 78] = [
    "site.name", "docs.status.kicker", "docs.status.title",
    "nav.menu", "nav.meowerse", "nav.meowpuut", "nav.docs", "nav.diary", "nav.feedback", "nav.support", "nav.login",
    "foot.qq", "foot.privacy", "foot.terms",
    "docs.toc", "docs.area.product", "docs.area.mew", "docs.area.index",
    "docs.group.tour", "docs.group.hosts", "docs.group.reference",
    "docs.meta", "docs.sources.sep", "docs.play", "docs.expect", "docs.unchecked",
    "docs.sev.error", "docs.sev.warning", "docs.sev.note", "docs.sev.runtime",
    "docs.t.yes", "docs.t.no", "docs.t.per_call", "docs.t.per_component", "docs.t.per_placeholder",
    "docs.t.name", "docs.t.signature", "docs.t.shader", "docs.t.fuel", "docs.t.host_constant", "docs.t.baked_only",
    "docs.t.function", "docs.t.params", "docs.t.returns", "docs.t.capability", "docs.t.effect",
    "docs.t.values", "docs.t.options", "docs.t.record", "docs.t.fields_optional",
    "docs.t.enums", "docs.t.members", "docs.t.phrases", "docs.t.kind", "docs.t.ugc_palette", "docs.t.official_skin",
    "docs.t.kit_fonts", "docs.t.data", "docs.t.data_note", "docs.t.type", "docs.t.note", "docs.t.unverified",
    "docs.t.limits", "docs.t.limit_name", "docs.t.value", "docs.t.status", "docs.t.budgets", "docs.t.host",
    "docs.t.max_tier", "docs.t.rate", "docs.t.fuel_entry", "docs.t.view_fuel", "docs.t.slots",
    "docs.t.draw_ops", "docs.t.area", "docs.t.glyphs", "docs.t.budgets_note", "docs.t.cost",
];

/// One locale's words.
pub struct Text {
    pub locale: &'static str,
    words: HashMap<String, String>,
}

impl Text {
    /// `<dir>/<locale>.json`, checked to hold every key of [`KEYS`].
    pub fn load(dir: &Path, locale: &'static str) -> Result<Text, String> {
        let path = dir.join(format!("{locale}.json"));
        let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let words: HashMap<String, String> =
            serde_json::from_str(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
        let missing: Vec<&str> = KEYS.iter().copied().filter(|k| !words.contains_key(*k)).collect();
        if !missing.is_empty() {
            return Err(format!("{}: missing {}", path.display(), missing.join(", ")));
        }
        Ok(Text { locale, words })
    }

    /// The text of `key`, which must be one of [`KEYS`].
    pub fn get(&self, key: &str) -> &str {
        self.words
            .get(key)
            .unwrap_or_else(|| panic!("text key `{key}` is not in KEYS (checked at load)"))
    }

    /// [`Text::get`] with `{name}` placeholders filled.
    pub fn fill(&self, key: &str, args: &[(&str, &str)]) -> String {
        args.iter().fold(self.get(key).to_string(), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
    }
}

#[cfg(test)]
pub fn for_tests() -> Text {
    let mut words: HashMap<String, String> = KEYS.iter().map(|k| ((*k).to_string(), (*k).to_string())).collect();
    words.insert("docs.unchecked".to_string(), "未檢查：{reason}".to_string());
    Text { locale: "zh-Hant", words }
}
