//! The host profile against the program (§8, §9.2, §9.3; HOSTS.md §2):
//! `cart` keys and values, the `kit { }` block, events and views, and the
//! capabilities with `needs`.

use super::{name_list, Cx};
use crate::ast::{CartValue, Entry, ItemKind};
use crate::diag::{suggest, Code, Diagnostic};
use crate::host::{kit, Cap, CapSet, CartDomain, CartKey, Exec, KitType, ViewRule, CORE_EVENTS};
use crate::span::Span;

/// `on timer(e)`: a core event that needs the `time` capability (§6.7).
pub(crate) const TIMER_EVENT: &str = "timer";

/// `cart { }`: known keys, legal values (`E-CRT-001`), the folded values
/// with their defaults (HOSTS.md §2.3, CANVAS.md §6.2).
pub(crate) fn cart(cx: &mut Cx<'_, '_>) {
    let profile = cx.profile;
    for key in profile.cart_keys {
        if let Some(default) = key.default {
            apply(cx, key, default, &CartValue::cart(default), Span::default());
        }
    }
    let file = cx.file;
    let mut seen: Vec<&str> = Vec::new();
    let mut first_cart = None;
    for item in &file.items {
        let ItemKind::Cart(block) = &item.kind else { continue };
        first_cart.get_or_insert(item.span);
        for entry in &block.entries {
            let name = entry.key.name.as_str();
            if seen.contains(&name) {
                cx.push(Diagnostic::new(Code::ECrt001, entry.key.span, format!("`{name}` is written twice in `cart`")).fix(format!("keep one `{name}`.")));
                continue;
            }
            seen.push(name);
            let Some(key) = profile.cart_key(name) else {
                let names: Vec<&str> = profile.cart_keys.iter().map(|k| k.name).collect();
                let mut d = Diagnostic::new(Code::ECrt001, entry.key.span, format!("{} has no `cart` key `{}`", profile.id, crate::diag::clip(name)))
                    .expected(name_list(&names));
                d = match crate::diag::suggest_near(name, &names) {
                    Some((hit, distance)) => d.replacement(name, hit, distance),
                    None => d.fix(format!("remove `{name}`; {} reads only the keys listed.", profile.id)),
                };
                cx.push(d);
                continue;
            };
            apply(cx, key, &entry.spelling, &entry.parsed, entry.value);
            if key.domain == CartDomain::Caps {
                record_needs(cx, entry);
            }
        }
    }
    for key in profile.cart_keys.iter().filter(|k| k.required && !seen.contains(&k.name)) {
        cx.push(
            Diagnostic::new(Code::ECrt001, first_cart.unwrap_or(file.header.span), format!("{} needs the `cart` key `{}`", profile.id, key.name))
                .fix(format!("add `{}: …` to `cart {{ }}`.", key.name)),
        );
    }
}

/// Checks one value against its key's domain and folds it.
fn apply(cx: &mut Cx<'_, '_>, key: &CartKey, text: &str, value: &CartValue, span: Span) {
    let ws: &[String] = match value { CartValue::Words(ws) => ws, _ => &[] };
    let bad = |cx: &mut Cx<'_, '_>, expected: String| {
        cx.push(
            Diagnostic::new(Code::ECrt001, span, format!("illegal value for `{}`: `{}`", key.name, crate::diag::clip(text)))
                .expected(expected)
                .fix(format!("write a value of the form expected for `{}`.", key.name)),
        );
    };
    match key.domain {
        CartDomain::Caps => {}
        CartDomain::Int { min, max } => match value {
            CartValue::Integer(n) if (min..=max).contains(n) => {
                if key.name == "steps" {
                    cx.cart.steps = *n;
                } else if key.name == "poster" {
                    cx.cart.poster = *n;
                } else if key.name == "posterLoop" {
                    cx.cart.poster_loop = *n;
                }
                if key.name == "set" {
                    cx.cart.set = u16::try_from(*n).ok();
                }
            }
            _ => bad(cx, format!("a whole number from {min} to {max}")),
        },
        CartDomain::OneOf(values) => {
            if !values.contains(&text) {
                return bad(cx, name_list(values));
            }
            if key.name == "rate" {
                if let CartValue::Integer(n) = value { cx.cart.rate = u16::try_from(*n).ok(); }
            }
        }
        CartDomain::SubsetOf(values) => {
            let mut set: Vec<String> = Vec::new();
            for w in ws {
                if !values.contains(&w.as_str()) || set.iter().any(|s| s == w) {
                    return bad(cx, format!("one or more of {}", name_list(values)));
                }
                set.push((*w).to_string());
            }
            if set.is_empty() {
                return bad(cx, format!("one or more of {}", name_list(values)));
            }
            if key.name == "sizes" {
                cx.cart.sizes = set;
            }
        }
        CartDomain::Pads => {
            let layout = match ws.first().map(String::as_str) {
                Some("none") => (0, 0),
                Some("one") => (1, 1),
                Some("two") => (2, 1),
                Some("keys") => (26, 3),
                _ => return bad(cx, "a layout `none`, `one`, `two` or `keys`, then optionally `outline` or `hidden`".into()),
            };
            if ws.len() > 2 || ws.get(1).is_some_and(|s| !matches!(s.as_str(), "outline" | "hidden")) {
                return bad(cx, "a layout `none`, `one`, `two` or `keys`, then optionally `outline` or `hidden`".into());
            }
            (cx.cart.pad_count, cx.cart.pad_rows) = layout;
            cx.cart.pads_outline = ws.get(1).map(|s| s == "outline");
        }
        CartDomain::Text { max_glyphs } => {
            let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"'));
            if !inner.is_some_and(|t| !t.contains('"') && t.chars().count() <= usize::from(max_glyphs)) {
                bad(cx, format!("a string of at most {max_glyphs} characters, as in `\"小貓\"`"));
            }
        }
        CartDomain::Idents { min, max } => {
            let mut set: Vec<String> = Vec::new();
            for w in ws {
                if !crate::lex::is_ident(w) || set.iter().any(|s| s == w) {
                    return bad(cx, format!("{min} to {max} different identifiers"));
                }
                set.push((*w).to_string());
            }
            if set.len() < usize::from(min) || set.len() > usize::from(max) {
                return bad(cx, format!("{min} to {max} different identifiers"));
            }
            if key.name == "states" {
                cx.cart.states = set;
            }
        }
    }
}

/// `needs`: capability names (`draw kit` or `[draw, motion]`); `haptics` is `N-NRM-022`.
fn record_needs(cx: &mut Cx<'_, '_>, entry: &Entry) {
    let mut set = CapSet::EMPTY;
    let bracketed;
    let words: &[String] = if let Some(inner) = entry.spelling.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        bracketed = inner
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        &bracketed
    } else {
        match &entry.parsed {
            CartValue::Words(words) => words.as_slice(),
            _ => std::slice::from_ref(&entry.spelling),
        }
    };
    for word in words {
        let w = word.as_str();
        let cap = if w == "haptics" {
            cx.push(Diagnostic::new(Code::NNrm022, entry.value, "`needs: haptics` became `haptic`"));
            Some(Cap::Haptic)
        } else {
            Cap::from_name(w)
        };
        match cap {
            Some(cap) => set = set.with(cap),
            None => {
                let names: Vec<&str> = Cap::ALL.iter().map(|c| c.name()).collect();
                let mut d = Diagnostic::new(Code::ECrt001, entry.value, format!("`{}` is not a capability", crate::diag::clip(w)))
                    .expected(name_list(&names));
                d = match crate::diag::suggest_near(w, &names) {
                    Some((hit, distance)) => d.replacement(w, hit, distance),
                    None => d.fix(format!("remove `{w}` from `needs`.")),
                };
                cx.push(d);
            }
        }
    }
    cx.cart.needs = Some((entry.value, set));
}

/// `kit { }`: only the tokens of §9.3, each with a value of its kind.
pub(crate) fn kit_block(cx: &mut Cx<'_, '_>) {
    let file = cx.file;
    for item in &file.items {
        let ItemKind::Kit(block) = &item.kind else { continue };
        let mut seen: Vec<&str> = Vec::new();
        for entry in &block.entries {
            let name = entry.key.name.as_str();
            let Some(token) = kit::kit_token(name) else {
                let names: Vec<&str> = crate::host::KIT_TOKENS.iter().map(|t| t.name).collect();
                let mut d = Diagnostic::new(Code::EKit001, entry.key.span, format!("unknown kit token `{}`", crate::diag::clip(name)))
                    .expected(name_list(&names));
                d = match crate::diag::suggest_near(name, &names) {
                    Some((hit, distance)) => d.replacement(name, hit, distance),
                    None => d.fix(format!("remove `{name}`; a kit has only the tokens listed.")),
                };
                cx.push(d);
                continue;
            };
            if seen.contains(&name) {
                cx.push(Diagnostic::new(Code::EKit001, entry.key.span, format!("`{name}` is written twice in `kit`")));
                continue;
            }
            seen.push(name);
            let ok = match (token.ty, &entry.parsed) {
                (KitType::Color, CartValue::Colors { .. }) | (KitType::Points, CartValue::Points(_)) => true,
                (KitType::Font, CartValue::Words(_)) => kit::KIT_FONTS.contains(&entry.spelling.as_str()),
                (KitType::Material | KitType::Motif, CartValue::Words(ws)) => matches!(ws.as_slice(), [word] if crate::lex::is_ident(word)),
                _ => false,
            };
            if !ok {
                let expected = match token.ty {
                    KitType::Color => "a colour `#RRGGBB` or a pair `#light / #dark`".to_string(),
                    KitType::Points => "a length such as `12pt`".to_string(),
                    KitType::Font => name_list(&kit::KIT_FONTS),
                    KitType::Material | KitType::Motif => "one word".to_string(),
                    KitType::Dark => "nothing: `kit.dark` is the current appearance and is not set".to_string(),
                };
                cx.push(
                    Diagnostic::new(Code::EKit001, entry.value, format!("illegal value for kit token `{name}`")).expected(expected),
                );
            }
        }
    }
}

/// Handlers and views against the host's events and view rule (HOSTS.md
/// §2.2): `E-TIR-002`, `E-TIR-004`.
pub(crate) fn entry_points(cx: &mut Cx<'_, '_>) {
    let profile = cx.profile;
    let file = cx.file;
    let mut events: Vec<&str> = Vec::new();
    let mut views: Vec<Option<&str>> = Vec::new();
    for item in &file.items {
        match &item.kind {
            ItemKind::Handler(h) => {
                let name = h.event.name.as_str();
                if events.contains(&name) {
                    cx.push(Diagnostic::new(Code::ENam003, h.event.span, format!("there are two `on {name}` handlers")));
                }
                events.push(name);
                if profile.exec != Exec::Live {
                    continue;
                }
                let host_event = profile.event(name);
                if let Some(sig) = host_event {
                    cx.use_cap(sig.cap, h.event.span);
                } else if name == TIMER_EVENT {
                    cx.use_cap(Cap::Time, h.event.span);
                } else if !CORE_EVENTS.contains(&name) {
                    let mut names: Vec<&str> = CORE_EVENTS.to_vec();
                    names.extend(profile.events.iter().map(|e| e.name));
                    let mut d = Diagnostic::new(Code::ETir002, h.event.span, format!("{} has no event `{}`", profile.id, crate::diag::clip(name)))
                        .expected(name_list(&names));
                    if let Some(hit) = suggest(name, &names) {
                        d = d.did_you_mean(format!("`{hit}`"));
                    }
                    cx.push(d);
                } else if let Some(p) = &h.param {
                    cx.push(Diagnostic::new(Code::ETir002, p.span, format!("the event `{name}` has no payload")).fix(format!("write `on {name}` without a parameter.")));
                }
            }
            ItemKind::View(v) => {
                let name = v.name.as_ref().map(|n| n.name.as_str());
                if views.contains(&name) {
                    cx.push(Diagnostic::new(Code::ENam003, item.span, "this view is written twice"));
                }
                views.push(name);
                let allowed: Vec<String> = match profile.views {
                    ViewRule::None => Vec::new(),
                    ViewRule::Unnamed => vec![String::new()],
                    ViewRule::PerCartSize => cx.cart.sizes.clone(),
                    ViewRule::AllOf(names) | ViewRule::OptionalOf(names) => {
                        names.iter().map(|n| (*n).to_string()).collect()
                    }
                };
                let fits = allowed.iter().any(|a| Some(a.as_str()) == name || (a.is_empty() && name.is_none()));
                if !fits {
                    let shown: Vec<String> =
                        allowed.iter().map(|a| if a.is_empty() { "view".to_string() } else { format!("view {a}") }).collect();
                    let message = match name {
                        Some(n) => format!("{} has no view `{}`", profile.id, crate::diag::clip(n)),
                        None if allowed.is_empty() => format!("{} has no view", profile.id),
                        None => format!("{} has no unnamed view", profile.id),
                    };
                    let expected = if shown.is_empty() { "no `view` at all".to_string() } else { name_list(&shown) };
                    cx.push(Diagnostic::new(Code::ETir002, item.span, message).expected(expected));
                }
            }
            _ => {}
        }
    }
    required_views(cx, &views);
}

fn required_views(cx: &mut Cx<'_, '_>, written: &[Option<&str>]) {
    let required: Vec<Option<String>> = match cx.profile.views {
        ViewRule::None | ViewRule::OptionalOf(_) => Vec::new(),
        ViewRule::Unnamed => vec![None],
        ViewRule::PerCartSize => cx.cart.sizes.iter().cloned().map(Some).collect(),
        ViewRule::AllOf(names) => names.iter().map(|n| Some((*n).to_string())).collect(),
    };
    for want in required {
        if written.iter().any(|w| w.map(str::to_string) == want) {
            continue;
        }
        let shown = want.as_ref().map_or("view { }".to_string(), |n| format!("view {n} {{ }}"));
        cx.push(
            Diagnostic::new(Code::ETir004, cx.file.header.span, format!("{} requires `{shown}`", cx.profile.id))
                .fix(format!("add `{shown}`.")),
        );
    }
}

/// Every capability used must be granted (`E-CAP-001`); `needs` is
/// compared with what is used (`W-CAP-002`, `N-NRM-020`).
pub(crate) fn capabilities(cx: &mut Cx<'_, '_>) {
    let profile = cx.profile;
    let uses: Vec<(Cap, Span)> = cx.cap_uses.iter().map(|(c, s)| (*c, *s)).collect();
    let granted: Vec<&str> = profile.caps.iter().map(|c| c.name()).collect();
    for (cap, span) in &uses {
        if profile.caps.contains(*cap) {
            continue;
        }
        let fix = match cap {
            Cap::Text => "use a phrase `L.*` or a digits-only `fmt` template.",
            Cap::Time => "baked hosts have no tick: read `clock.*` and `date.*` instead.",
            Cap::Rand => "use `hash(i)` for values that look random.",
            Cap::Save => "keep the value in `state`, or drop it.",
            Cap::Draw | Cap::Cats => "this host draws nothing: put colours in the declaration blocks.",
            Cap::Sfx | Cap::Haptic | Cap::Pads => "sound, haptics and pads exist only on `keyboard.canvas`.",
            Cap::Motion => "device motion is only granted on `keyboard.canvas`, `deco.wallpaper`, and `deco.pet` (never on typing hosts).",
            _ => "remove this use, or target a host that grants it.",
        };
        cx.push(
            Diagnostic::new(Code::ECap001, *span, format!("{} does not grant `{}`", profile.id, cap.name()))
                .expected(format!("one of the granted capabilities: {}", name_list(&granted)))
                .fix(fix),
        );
    }
    let Some((span, written)) = cx.cart.needs else { return };
    let used = uses.iter().filter(|(c, _)| !c.is_implicit()).fold(CapSet::EMPTY, |s, (c, _)| s.with(*c));
    let missing: Vec<&str> = used.minus(written).iter().map(|c| c.name()).collect();
    if !missing.is_empty() {
        cx.push(Diagnostic::new(Code::NNrm020, span, format!("`needs` was missing {}; added", name_list(&missing))));
    }
    // `device` is granted without being written (§8.2): listing it while
    // using it is redundant, not wrong; the formatter drops it.
    let all_used = uses.iter().fold(CapSet::EMPTY, |s, (c, _)| s.with(*c));
    for cap in written.minus(all_used).iter() {
        cx.push(
            Diagnostic::new(Code::WCap002, span, format!("`needs` lists `{}`, which the program does not use", cap.name()))
                .fix(format!("remove `{}` from `needs`.", cap.name())),
        );
    }
}

/// `W-KIT-002` (§9.3): one warning for every colour, radius or stroke
/// literal a `deco.*` component writes outside `kit { }`.
pub(crate) fn kit_literals(cx: &mut Cx<'_, '_>) {
    let Some((span, count)) = cx.kit_literals else { return };
    let more = if count > 1 { format!(" (and {} more)", count - 1) } else { String::new() };
    cx.push(
        Diagnostic::new(Code::WKit002, span, format!("a literal colour, radius or stroke width does not follow the kit{more}"))
            .fix("use a `kit.*` token, or put the value in `kit { }` as a fallback."),
    );
}
