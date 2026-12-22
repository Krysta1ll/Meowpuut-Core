//! The walk over one body: where it is (`Place`), its locals in scope (no
//! shadowing, §6.1), the loops around the current statement, and what the
//! body does (`Facts`) and calls. `expr`, `field`, `call` and `stmt` add the
//! per-construct rules as `impl Walk` blocks.

use super::{name_list, CallSite, Cx, EntrySummary, Facts};
use crate::check::effects::{Fact, Origin};
use crate::diag::{suggest_near, Code, Diagnostic};
use crate::span::Span;
use crate::ty::Type;

/// Where a body runs: what it may do depends on it (§6.1, §6.2, §8.4a).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Place {
    Fn(usize),
    Handler,
    View,
    Let(usize),
    StateInit,
    /// A slot or a generator header: a bake-time constant.
    Slot,
    Sprite,
    /// The program of a `panel` of `pet.pattern`: `path.*` verbs in scope.
    Panel,
}

impl Place {
    pub fn what(self) -> &'static str {
        match self {
            Place::Fn(_) => "a function",
            Place::Handler => "an `on` handler",
            Place::View => "a `view`",
            Place::Let(_) => "a top-level `let`",
            Place::StateInit => "a `state` initialiser",
            Place::Slot => "a slot or generator header",
            Place::Sprite => "a sprite palette",
            Place::Panel => "a `panel`",
        }
    }

    /// Bodies that may write `state` and `save` (directly or not at all).
    pub fn may_write(self) -> bool {
        matches!(self, Place::Fn(_) | Place::Handler)
    }
}

/// What a `for x in place` loop variable aliases (§5.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AliasRoot {
    State,
    Save,
    /// A local `var`: writing the alias writes the copy.
    Var,
    /// Anything else: a value, a `let`, a parameter. Read-only.
    Value,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum LocalKind {
    Let,
    Var,
    /// The variable of a range `for` or a generator.
    Counter,
    Param,
    EventParam,
    Alias(AliasRoot),
}

#[derive(Clone, Debug)]
pub(crate) struct Local {
    pub name: String,
    pub ty: Type,
    pub kind: LocalKind,
    pub span: Span,
    /// For a loop counter: the values it takes, when they are static.
    pub range: Option<(f64, f64)>,
}

/// A loop around the current statement: which list it iterates (by its
/// place, `state.lanterns`), and its variable.
#[derive(Clone, Debug)]
pub(crate) struct LoopFrame {
    pub list: Option<String>,
    pub var: String,
}

pub(crate) struct Walk<'w, 'a, 's> {
    pub cx: &'w mut Cx<'a, 's>,
    pub place: Place,
    pub locals: Vec<Local>,
    marks: Vec<usize>,
    pub loops: Vec<LoopFrame>,
    pub facts: Facts,
    pub calls: Vec<CallSite>,
    /// The declared return type of a function; `None` elsewhere.
    pub ret: Option<Type>,
    /// `draw.push` depth at this point; `None` once it is unknown.
    pub push_depth: Option<u32>,
    /// A transform outside any `push` of this function's own.
    pub needs_push: Option<Span>,
    /// True while walking inside a `draw.path(...) { }` block (C§8.9, G-08).
    pub in_path: bool,
}

impl<'w, 'a, 's> Walk<'w, 'a, 's> {
    pub fn new(cx: &'w mut Cx<'a, 's>, place: Place) -> Walk<'w, 'a, 's> {
        Walk {
            cx,
            place,
            locals: Vec::new(),
            marks: Vec::new(),
            loops: Vec::new(),
            facts: Facts::default(),
            calls: Vec::new(),
            ret: None,
            push_depth: Some(0),
            needs_push: None,
            in_path: false,
        }
    }

    pub fn push(&mut self, d: Diagnostic) {
        self.cx.push(d);
    }

    pub fn fact(&mut self, fact: Fact, span: Span) {
        self.facts.set(fact, Origin { span, via: None });
    }

    /// The first construct of this body that cannot run on the GPU (§10.1).
    pub fn not_gpu(&mut self, span: Span, why: impl Into<String>) {
        if self.facts.not_gpu.is_none() {
            self.facts.not_gpu = Some((span, why.into()));
        }
    }

    pub fn open(&mut self) {
        self.marks.push(self.locals.len());
    }

    pub fn close(&mut self) {
        let mark = self.marks.pop().unwrap_or(0);
        self.locals.truncate(mark);
    }

    pub fn local(&self, name: &str) -> Option<&Local> {
        self.locals.iter().rev().find(|l| l.name == name)
    }

    /// Declares a local. Redeclaring any visible name is `E-NAM-003`; a
    /// reserved name is `E-NAM-005` (§3.3, §6.1).
    pub fn declare(&mut self, name: &str, span: Span, ty: Type, kind: LocalKind) {
        if let Some(prev) = self.local(name).map(|l| l.span) {
            let d = Diagnostic::new(Code::ENam003, span, format!("`{name}` is already declared in this scope"))
                .fix(format!("rename this `{name}`; shadowing is not allowed."))
                .note(crate::diag::Note::Related { span: prev, text: "declared here".into() });
            self.push(d);
        } else if self.cx.g.names.contains_key(name) {
            self.push(
                Diagnostic::new(Code::ENam003, span, format!("`{name}` shadows a top-level name"))
                    .fix(format!("rename this `{name}`; shadowing is not allowed.")),
            );
        } else if let Some(d) = super::names::reserved(name, span) {
            self.push(d);
        }
        self.declare_unchecked(name, span, ty, kind);
    }

    /// Declares a local without the shadowing and reserved-name checks: a
    /// shader entry's `time` input (§10.2).
    pub fn declare_unchecked(&mut self, name: &str, span: Span, ty: Type, kind: LocalKind) {
        self.cx.idents.push((span, name.to_string()));
        self.locals.push(Local { name: name.to_string(), ty, kind, span, range: None });
    }

    /// Closes the walk into the summary the effect pass reads.
    pub fn summary(self) -> EntrySummary {
        EntrySummary { place: self.place, facts: self.facts, calls: self.calls }
    }

    /// Local names, for did-you-mean.
    pub fn local_names(&self) -> Vec<String> {
        self.locals.iter().map(|l| l.name.clone()).collect()
    }

    /// `E-NAM-001` with did-you-mean across locals, top-level names, state
    /// and save fields and the standard library.
    pub fn unknown_name(&mut self, name: &str, span: Span) {
        if self.cx.sink.is_full() {
            // Dropped anyway; spare the did-you-mean search.
            self.push(Diagnostic::new(Code::ENam001, span, "unknown name"));
            return;
        }
        let mut pool: Vec<String> = self.local_names();
        // A top-level `let` is not offered inside its own initialiser.
        let defining = match self.place {
            Place::Let(i) => self.cx.g.lets.get(i).map(|(b, _)| b.name.name.as_str()),
            _ => None,
        };
        pool.extend(self.cx.g.names.keys().filter(|n| Some(n.as_str()) != defining).cloned());
        pool.extend(self.cx.g.state.iter().map(|(f, _)| format!("state.{}", f.name.name)));
        pool.extend(self.cx.g.save.iter().map(|(f, _)| format!("save.{}", f.name.name)));
        pool.extend(super::sig::stdlib::STD_FNS.iter().map(|f| f.name.to_string()));
        let bare: Vec<&str> = pool.iter().map(|p| p.rsplit('.').next().unwrap_or(p)).collect();
        let found = crate::diag::suggest_near(name, &bare).and_then(|(hit, d)| Some((bare.iter().position(|b| *b == hit)?, d)));
        let mut d = Diagnostic::new(Code::ENam001, span, format!("unknown name `{}`", crate::diag::clip(name)))
            .expected("a local, a `state.` field, a top-level `let`, a param or a builtin");
        if let Some((full, distance)) = found.and_then(|(i, d)| Some((pool.get(i)?, d))) {
            d = d.replacement(name, full, distance);
        }
        self.push(d);
    }
}

/// `E-NAM-002` for a field or member that does not exist, with did-you-mean
/// over the ones that do.
pub(crate) fn unknown_member(span: Span, name: &str, of: &str, members: &[&str]) -> Diagnostic {
    let mut d = Diagnostic::new(Code::ENam002, span, format!("{of} has no field or method `{}`", crate::diag::clip(name)));
    if members.is_empty() {
        d = d.expected(format!("nothing: {of} declares no fields"));
    } else {
        d = d.expected(name_list(members));
    }
    if let Some((hit, distance)) = suggest_near(name, members) {
        d = d.replacement(name, hit, distance);
    }
    d
}
