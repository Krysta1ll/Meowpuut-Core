//! Host calls (HOSTS.md §3, CANVAS.md §7–§9): capabilities, effects,
//! arguments with name references and options records (§5.3 rule 4,
//! §11.6), the `sfx.note` voice pairs and `draw.push`/`pop` pairing.

use super::call::place_key;
use super::effects::{Fact, ListWrite, Origin};
use super::scope::{Place, Walk};
use super::sig::host::{Act, HostFn, Ns};
use super::sig::{Arg, OptField, Ty};
use super::types::display;
use super::{Global, Res};
use crate::ast::{Call, Expr, ExprKind, NameRef};
use crate::diag::{suggest, Code, Diagnostic};
use crate::host::Tier;
use crate::limits;
use crate::ty::Type;

/// Timer slots per program (LANGUAGE.md §6.7, §17.3).
const TIMER_TAGS: usize = 8;

impl Walk<'_, '_, '_> {
    /// `emit` and `step` change the pool's length, so they count as list
    /// writes for `E-MUT-004`, directly and through calls.
    fn rewrite_pool(&mut self, pool: &Expr, h: &HostFn) -> bool {
        let key = place_key(pool);
        let method = h.name;
        self.facts.write_list(ListWrite { key: key.clone(), method, origin: Origin { span: pool.span, via: None } });
        let iterating = self.loops.iter().any(|l| l.list == key);
        if iterating {
            self.push(
                Diagnostic::new(Code::EMut004, pool.span, format!("`{}` on the list this loop iterates", h.display()))
                    .fix(format!("move the `{}` after the loop.", h.display())),
            );
        }
        !iterating
    }

    pub(super) fn host_call(&mut self, c: &Call, h: &'static HostFn) -> Option<Type> {
        self.cx.set_res(c.id, Res::Host(h));
        for cap in h.caps_on(self.cx.profile.exec).into_iter().flatten() {
            self.cx.use_cap(cap, c.span);
        }
        self.not_gpu(c.span, format!("calls `{}`", h.display()));
        let fact = match h.act {
            Act::Pure => None,
            Act::Draws => Some(Fact::Draws),
            Act::DrawsPath => {
                if self.in_path {
                    None
                } else {
                    Some(Fact::DrawsPath)
                }
            }
            Act::Rand => Some(Fact::Rand),
            Act::Sfx => Some(Fact::Sfx),
            Act::Haptic => Some(Fact::Haptic),
            Act::Timer => Some(Fact::Timer),
            Act::Pool => Some(Fact::WriteState),
            Act::ReadsTime => Some(Fact::Time),
            Act::ReadsData => Some(Fact::Data),
        };
        if self.in_path && h.ns == Ns::Draw {
            self.push(
                Diagnostic::new(
                    Code::EEff008,
                    c.span,
                    format!("`{}` cannot be called inside `draw.path(...) {{ }}`", h.display()),
                )
                .fix("move other `draw.*` calls outside the `draw.path` block; only `path.*` verbs belong inside."),
            );
        }
        if let Some(fact) = fact {
            self.fact(fact, c.span);
            if fact.acts() {
                self.cx.mark_tier(Tier::T2, c.span, &format!("a call to `{}`", h.display()));
            }
        }
        if let Some((message, fix)) = h.unavailable_on(self.cx.profile.exec) {
            self.push(Diagnostic::new(Code::ECap001, c.span, message).fix(fix));
        }
        if let Some(message) = h.unavailable_on_host(self.cx.host) {
            self.push(Diagnostic::new(Code::ECap001, c.span, message).fix("draw it with `draw.sprite` and a sprite of your own."));
        }
        if h.ns == Ns::Draw {
            self.push_pop(c, h);
        }
        let required: Vec<&Arg> = h.args.iter().filter(|a| !matches!(a, Arg::Opts(_))).collect();
        let opts = h.args.iter().find_map(|a| if let Arg::Opts(f) = a { Some(*f) } else { None });
        let given = c.args.len();
        if given < required.len() || given > required.len() + usize::from(opts.is_some()) {
            self.push(
                Diagnostic::new(Code::ETyp002, c.span, format!("`{}` takes {} arguments, given {given}", h.display(), required.len()))
                    .expected(h.signature()),
            );
            return None;
        }
        if h.ns == Ns::Asset && h.name == "image" {
            return self.asset_image(c).then_some(Type::Image);
        }
        let mut ok = true;
        for (arg, decl) in c.args.iter().zip(h.args) {
            ok &= self.host_arg(h, arg, decl);
        }
        if h.ns == Ns::Sfx && h.name == "note" {
            self.note_pair(c);
        }
        if h.ns == Ns::Haptic && h.name == "pattern" && ok {
            if let Some(arg) = c.args.first() {
                self.cx.haptic_pattern_calls.push((c.id, arg.clone(), c.span));
            }
        }
        if h.ns == Ns::Draw && h.name == "field" {
            self.glyph_field(c);
        }
        ok.then(|| h.ret.to_type())
    }

    /// `asset.image(id)` (§9.5): only as the whole initialiser of a
    /// top-level `let` (`E-AST-003`), with a literal content-addressed or
    /// built-in id (`E-AST-001`), and at most four distinct ids per program
    /// (`E-AST-002`). A wrong call still has type `image`, so its uses do
    /// not cascade.
    fn asset_image(&mut self, c: &Call) -> bool {
        let [arg] = c.args.as_slice() else { unreachable!("`asset.image` arity is checked before its arguments") };
        let top = match self.place {
            Place::Let(i) => self.cx.g.lets.get(i).is_some_and(|(b, _)| matches!(&b.init.kind, ExprKind::Call(init) if init.id == c.id)),
            _ => false,
        };
        if !top {
            self.push(
                Diagnostic::new(Code::EAst003, c.span, format!("`asset.image` cannot be called in {}", self.place.what()))
                    .expected("the whole initialiser of a top-level `let`")
                    .fix("bind the image once at the top level, `let photo = asset.image(\"img:…\")`, and use `photo` here."),
            );
        }
        self.expr(arg);
        let id = match &arg.kind {
            ExprKind::Str(s) if crate::ty::is_image_id(s) => s.clone(),
            _ => {
                self.push(
                    Diagnostic::new(Code::EAst001, arg.span, "an image id is a string literal of a known shape")
                        .expected("`\"img:\"` and 64 lowercase hex digits, or `\"builtin:\"` and 1–24 of `a-z`, `0-9`, `_`")
                        .fix("pick the image in the editor, which writes its id for you."),
                );
                return false;
            }
        };
        if id.starts_with("img:") {
            // A content hash, not user text: its digit runs must not trip the
            // literal safety gate. Only this exact position is exempt.
            self.cx.strings.retain(|(span, _)| *span != arg.span);
        }
        if !top {
            return false;
        }
        if let Some(seen) = self.cx.images.iter_mut().find(|(_, s)| *s == id) {
            seen.0 = seen.0.min(arg.span.start);
            return true;
        }
        if self.cx.images.len() == limits::IMAGES {
            self.push(
                Diagnostic::new(Code::EAst002, arg.span, format!("a program uses at most {} different images", limits::IMAGES))
                    .fix("reuse one of the images already bound, or remove one."),
            );
            return false;
        }
        self.cx.images.push((arg.span.start, id));
        true
    }

    fn host_arg(&mut self, h: &HostFn, arg: &Expr, decl: &Arg) -> bool {
        match decl {
            Arg::Val(name, Ty::TimerTag) => {
                let ExprKind::Str(tag) = &arg.kind else {
                    self.push(
                        Diagnostic::new(Code::ETyp002, arg.span, format!("`{name}` of `{}` is a `TimerTag`", h.display()))
                            .expected("a string literal, as in `\"spawn\"`")
                            .fix("name the timer with a string literal so its slot is known when checking."),
                    );
                    return false;
                };
                self.timer_tag(tag, arg);
                self.check(arg, &Type::Str, &format!("`{name}` of `{}`", h.display()))
            }
            Arg::Val(_, Ty::Points) => {
                let Some(ty) = self.expr(arg) else { return false };
                let fits = matches!(&ty, Type::Array(elem, n) if **elem == Type::Vec(crate::ast::VecDim::D2) && *n <= limits::POLY_POINTS);
                if !fits {
                    self.push(
                        Diagnostic::new(Code::ETyp002, arg.span, format!("`{}` takes up to 16 points, found {}", h.display(), display(&ty)))
                            .expected("[vec2; N] with N <= 16"),
                    );
                }
                fits
            }
            Arg::Val(_, Ty::HapticPattern) => {
                let Some(ty) = self.expr(arg) else { return false };
                let seg_ty = super::sig::haptic_seg_type();
                match &ty {
                    Type::Array(elem, n) => {
                        if *n == 0 || *n > limits::HAPTIC_PATTERN_SEGS {
                            self.push(
                                Diagnostic::new(
                                    Code::ELim004,
                                    arg.span,
                                    format!("`haptic.pattern` has {n} segments; allowed range is 1..={}", limits::HAPTIC_PATTERN_SEGS),
                                )
                                .fix("use between 1 and 16 segments."),
                            );
                            return false;
                        }
                        match super::types::assignable(elem, &seg_ty) {
                            Ok(()) => true,
                            Err(why) => {
                                self.push(super::types::mismatch(arg.span, elem, &seg_ty, why, "segment of `haptic.pattern`"));
                                false
                            }
                        }
                    }
                    _ => {
                        self.push(
                            Diagnostic::new(
                                Code::ETyp002,
                                arg.span,
                                format!("`haptic.pattern` takes an array of 1..=16 segment records, found {}", display(&ty)),
                            )
                            .expected("[{at: num, kind: \"tap\" | \"buzz\", strength: num, sharp: num, dur: num}; 1..=16]"),
                        );
                        false
                    }
                }
            }
            Arg::Val(_, Ty::Pool) => {
                let Some(ty) = self.expr(arg) else { return false };
                // The pool budgets and `MBC1` pool operands are per `state`
                // field, so a copy or a nested list is not a pool.
                let field = matches!(&arg.kind, ExprKind::Field { base, .. }
                    if matches!(base.kind, ExprKind::Name(NameRef::State(_))));
                let fits = field && ty.pool_capacity().is_some();
                if !fits {
                    self.push(
                        Diagnostic::new(Code::ETyp001, arg.span, format!("`{}` takes a particle pool, found {}", h.display(), display(&ty)))
                            .expected("a `state` field of type `list<Particle, N>`"),
                    );
                    return false;
                }
                h.act != Act::Pool || self.rewrite_pool(arg, h)
            }
            Arg::Val(name, ty) => {
                if h.name == "rrect" && *name == "r" && matches!(arg.kind, ExprKind::Num(_)) {
                    self.kit_literal(arg.span);
                }
                self.check(arg, &ty.to_type(), &format!("`{name}` of `{}`", h.display()))
            }
            Arg::RefSprite(_) | Arg::RefFn(_) => {
                let sprite = matches!(decl, Arg::RefSprite(_));
                let found = match &arg.kind {
                    ExprKind::Name(NameRef::Ident(id)) if self.local(&id.name).is_none() => self.cx.g.names.get(&id.name).copied(),
                    _ => None,
                };
                let fits = matches!((sprite, found), (true, Some(Global::Sprite(_))) | (false, Some(Global::Fn(_))));
                // A name reference is an operand with no value, like an
                // options record: recorded as `Unit`, not left untyped.
                self.cx.set_type(arg.id, Type::Unit);
                if !fits {
                    let what = if sprite { "the bare name of a top-level `sprite`" } else { "the bare name of a GPU-eligible top-level `fn`" };
                    self.push(
                        Diagnostic::new(Code::ETyp002, arg.span, format!("this argument of `{}` is a name reference", h.display()))
                            .expected(what),
                    );
                }
                fits
            }
            Arg::RefEdge(_) => {
                // Which edges exist depends on the panel that runs the call,
                // so the name is checked when the pattern runs (`E-PAT-001`).
                let fits = matches!(&arg.kind, ExprKind::Name(NameRef::Ident(id)) if self.local(&id.name).is_none());
                self.cx.set_type(arg.id, Type::Unit);
                if !fits {
                    self.push(
                        Diagnostic::new(Code::ETyp002, arg.span, format!("this argument of `{}` is a name reference", h.display()))
                            .expected("the bare name of an edge of the panel, as written in `panel NAME(edges…)`"),
                    );
                }
                fits
            }
            Arg::ConstSynth(_) => {
                self.cx.has_synth = true;
                let Some(ty) = self.expr(arg) else { return false };
                super::synth::check_patch_type(self.cx, arg, &ty)
            }
            Arg::Opts(fields) => self.options(h, arg, fields),
        }
    }

    /// Whether `e` is the bare name of a top-level `sprite` (§5.3 rule 4).
    fn sprite_name(&self, e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Name(NameRef::Ident(id))
            if self.local(&id.name).is_none() && matches!(self.cx.g.names.get(&id.name), Some(Global::Sprite(_))))
    }

    /// An options record (§11.6 rules 3–4): a record literal whose keys are
    /// fields of the signature (`E-TYP-011`), each of its type.
    fn options(&mut self, h: &HostFn, arg: &Expr, fields: &[OptField]) -> bool {
        let ExprKind::Record(entries) = &arg.kind else {
            self.push(
                Diagnostic::new(Code::ETyp001, arg.span, format!("the options of `{}` are a record literal", h.display()))
                    .expected(format!("{{{}}}", fields.iter().map(|f| format!("{}: …", f.name)).collect::<Vec<_>>().join(", "))),
            );
            return false;
        };
        let mut ok = true;
        for (key, value) in entries {
            let Some(field) = fields.iter().find(|f| f.name == key.name) else {
                let names: Vec<&str> = fields.iter().map(|f| f.name).collect();
                let mut d = Diagnostic::new(Code::ETyp011, key.span, format!("`{}` has no option `{}`", h.display(), crate::diag::clip(&key.name)))
                    .expected(super::name_list(&names));
                if let Some(hit) = suggest(&key.name, &names) {
                    d = d.did_you_mean(format!("`{hit}`"));
                }
                self.push(d);
                ok = false;
                continue;
            };
            if matches!(field.name, "outline" | "width") && matches!(value.kind, ExprKind::Num(_)) {
                self.kit_literal(value.span);
            }
            if field.ty == Ty::TextSpans {
                ok &= self.text_spans(h, value);
                continue;
            }
            if field.ty == Ty::ParticleShape && self.sprite_name(value) {
                self.cx.set_type(value.id, Type::Unit);
                continue;
            }
            ok &= self.check(value, &field.ty.to_type(), &format!("option `{}` of `{}`", field.name, h.display()));
        }
        self.cx.set_type(arg.id, Type::Unit);
        ok
    }

    /// LANGUAGE.md §6.7: at most 8 distinct `TimerTag` literals per program,
    /// one slot each.
    fn timer_tag(&mut self, tag: &str, arg: &Expr) {
        if let Some(seen) = self.cx.timer_tags.iter_mut().find(|(_, t)| t == tag) {
            seen.0 = seen.0.min(arg.span.start);
            return;
        }
        self.cx.timer_tags.push((arg.span.start, tag.to_string()));
        if self.cx.timer_tags.len() == TIMER_TAGS + 1 {
            self.push(
                Diagnostic::new(Code::ELim004, arg.span, format!("more than {TIMER_TAGS} different timer tags"))
                    .fix("reuse a tag; a program has 8 timer slots."),
            );
        }
    }

    /// `spans: [{from, to, color?, weight?, italic?, underline?, strike?}; <= 8]` (`CANVAS.md` §8.10).
    fn text_spans(&mut self, h: &HostFn, arg: &Expr) -> bool {
        let ExprKind::Array(items) = &arg.kind else {
            self.push(
                Diagnostic::new(Code::ETyp001, arg.span, format!("option `spans` of `{}` must be an array literal", h.display()))
                    .expected("[{from: num, to: num, color?, weight?, italic?, underline?, strike?}]"),
            );
            return false;
        };
        let mut ok = true;
        if items.len() > limits::TEXT_BOX_SPANS {
            self.push(
                Diagnostic::new(
                    Code::ELim004,
                    arg.span,
                    format!("`{}` allows at most {} style spans, given {}", h.display(), limits::TEXT_BOX_SPANS, items.len()),
                )
                .fix("keep at most 8 style spans per `draw.textBox` call."),
            );
            ok = false;
        }
        let span_fields = super::sig::enums::TEXT_SPAN_OPTS;
        for item in items {
            let ExprKind::Record(entries) = &item.kind else {
                self.push(
                    Diagnostic::new(Code::ETyp001, item.span, "each `spans` entry must be a record literal")
                        .expected("{from: num, to: num, color?, weight?, italic?, underline?, strike?}"),
                );
                ok = false;
                continue;
            };
            let mut has_from = false;
            let mut has_to = false;
            for (key, val) in entries {
                let Some(field) = span_fields.iter().find(|f| f.name == key.name) else {
                    let names: Vec<&str> = span_fields.iter().map(|f| f.name).collect();
                    let mut d = Diagnostic::new(
                        Code::ETyp011,
                        key.span,
                        format!("text span has no field `{}`", crate::diag::clip(&key.name)),
                    )
                    .expected(super::name_list(&names));
                    if let Some(hit) = suggest(&key.name, &names) {
                        d = d.did_you_mean(format!("`{hit}`"));
                    }
                    self.push(d);
                    ok = false;
                    continue;
                };
                if field.name == "from" {
                    has_from = true;
                } else if field.name == "to" {
                    has_to = true;
                }
                ok &= self.check(val, &field.ty.to_type(), &format!("span field `{}` of `{}`", field.name, h.display()));
            }
            if !has_from || !has_to {
                self.push(
                    Diagnostic::new(Code::ETyp001, item.span, "each `spans` entry requires `from` and `to` glyph indices")
                        .expected("{from: num, to: num, …}"),
                );
                ok = false;
            }
            self.cx.set_type(item.id, Type::Unit);
        }
        self.cx.set_type(arg.id, Type::Unit);
        ok
    }

    /// CANVAS.md §9.2: at most two (`voice`, `scale`) pairs, both literals.
    fn note_pair(&mut self, c: &Call) {
        let mut pair = ("theme".to_string(), "theme".to_string());
        if let Some(ExprKind::Record(entries)) = c.args.get(1).map(|a| &a.kind) {
            for (key, value) in entries {
                let slot = match key.name.as_str() {
                    "voice" => &mut pair.0,
                    "scale" => &mut pair.1,
                    _ => continue,
                };
                match &value.kind {
                    ExprKind::Str(s) => *slot = s.clone(),
                    _ => {
                        self.push(
                            Diagnostic::new(Code::ELim004, value.span, "`voice` and `scale` of `sfx.note` must be literals")
                                .fix("write the voice and scale as string literals so the voice pairs can be counted."),
                        );
                        return;
                    }
                }
            }
        }
        if !self.cx.note_pairs.contains(&pair) {
            self.cx.note_pairs.push(pair);
            if self.cx.note_pairs.len() == limits::NOTE_VOICES.saturating_add(1) {
                self.push(
                    Diagnostic::new(Code::ELim004, c.span, "more than 2 different (`voice`, `scale`) pairs of `sfx.note`")
                        .fix("use at most two voice and scale combinations in one file."),
                );
            }
        }
    }

    /// `draw.push`/`pop` depth and transforms outside a `push` (§11.6 rule 2,
    /// HOSTS.md §3.1): `E-EFF-006`, `E-EFF-007`.
    fn push_pop(&mut self, c: &Call, h: &HostFn) {
        match h.name {
            "push" => self.push_depth = self.push_depth.map(|d| d.saturating_add(1)),
            "pop" => match self.push_depth {
                Some(0) => {
                    self.push(
                        Diagnostic::new(Code::EEff007, c.span, "`draw.pop()` without a matching `draw.push()`")
                            .fix("remove this `draw.pop()` or add a `draw.push()` before it."),
                    );
                    self.push_depth = None;
                }
                Some(d) => self.push_depth = Some(d.saturating_sub(1)),
                None => {}
            },
            "translate" | "rotate" | "scale" | "alpha" | "clip" | "clipRound" | "blend" | "ambient" | "follow" if self.push_depth == Some(0) => {
                if matches!(self.place, super::scope::Place::Fn(_)) {
                    self.needs_push.get_or_insert(c.span);
                } else {
                    self.push(
                        Diagnostic::new(Code::EEff006, c.span, format!("`{}` is used outside `draw.push()`", h.display()))
                            .fix("wrap it in `draw.push()` and `draw.pop()`."),
                    );
                }
            }
            _ => {}
        }
    }
}

