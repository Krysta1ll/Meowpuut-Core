//! The normalised AST stream of `struct_hash` (§5.2 item 2).
//!
//! One token per AST node, each followed by a blank, in prefix form so the
//! stream is unambiguous without spans. Kept verbatim: syntax keywords,
//! block names, host ids, event names and every name the script did not
//! declare (`draw`, `rect`, `sin`, `kit.fg`, …). Replaced: user-declared
//! names by `$id<N>` in declaration order, numbers by `$NUM`, colours by
//! `$COLOR`, booleans by `$BOOL`, strings by a length bucket, sprite rows by a
//! `0`/`1` shape mask. `cart` is metadata and leaves no trace.

use std::collections::HashMap;

use crate::ast::*;

/// The stream, or `None` when the script is trivial (§5.2 anti-false-positive
/// rule): see [`is_nontrivial`]. `source` is the text `file` was parsed from.
pub fn structure_stream(file: &File, source: &str) -> Option<Vec<u8>> {
    if !is_nontrivial(file) {
        return None;
    }
    let mut out = Out { buf: Vec::with_capacity(source.len()), src: source, names: Names::default() };
    for item in &file.items {
        declare_item(&mut out.names, &item.kind);
    }
    out.header(&file.header);
    for item in &file.items {
        out.item(&item.kind);
    }
    Some(out.buf)
}

/// At least one `sprite`, a non-empty `layers`/`motifs`/`rigs` block, a
/// `deckShader`/`capShader` block, or ≥ 8 statements over every `fn`, `on`
/// and `view` body (nested statements count).
pub fn is_nontrivial(file: &File) -> bool {
    let mut statements = 0usize;
    for item in &file.items {
        match &item.kind {
            ItemKind::Sprite(_) => return true,
            ItemKind::Decl(block) => match block.name.node {
                BlockName::DeckShader | BlockName::CapShader => return true,
                BlockName::Layers | BlockName::Motifs | BlockName::Rigs => {
                    if matches!(&block.body, DeclBody::Lines(nodes) if !nodes.is_empty()) {
                        return true;
                    }
                }
                _ => {}
            },
            // A layer or a panel describes a garment (PET_OUTFIT §2.9).
            ItemKind::Pet(PetItem::Panel(_)) => return true,
            ItemKind::Pet(PetItem::Block(b)) if b.head.node == crate::lex::PetHead::Wear => return true,
            ItemKind::Fn(f) => statements += count_block(&f.body),
            ItemKind::Handler(h) => statements += count_block(&h.body),
            ItemKind::View(v) => statements += count_block(&v.body),
            _ => {}
        }
    }
    statements >= 8
}

fn count_block(block: &Block) -> usize {
    block.stmts.iter().map(|stmt| 1 + match &stmt.kind {
        StmtKind::If(s) => {
            count_block(&s.first.body)
                + s.else_ifs.iter().map(|arm| count_block(&arm.body)).sum::<usize>()
                + s.else_body.as_ref().map_or(0, count_block)
        }
        StmtKind::For { body, .. } => count_block(body),
        _ => 0,
    }).sum()
}

/// User-declared names. Values and struct/record fields live in separate
/// tables (a struct field `fg` must not rename `kit.fg`) but share the index
/// counter, so `$id<N>` follows declaration order across both.
#[derive(Default)]
struct Names {
    values: HashMap<String, u32>,
    fields: HashMap<String, u32>,
    next: u32,
}

impl Names {
    fn value(&mut self, ident: &Ident) {
        if !self.values.contains_key(&ident.name) {
            self.values.insert(ident.name.clone(), self.next);
            self.next += 1;
        }
    }

    fn field(&mut self, ident: &Ident) {
        if !self.fields.contains_key(&ident.name) {
            self.fields.insert(ident.name.clone(), self.next);
            self.next += 1;
        }
    }

    fn ty(&mut self, ty: &TypeExpr) {
        match &ty.kind {
            TypeKind::Array { elem, .. } | TypeKind::List { elem, .. } => self.ty(elem),
            TypeKind::Record(fields) => {
                for f in fields {
                    self.field(&f.name);
                    self.ty(&f.ty);
                }
            }
            _ => {}
        }
    }

    fn binding(&mut self, b: &Binding) {
        self.value(&b.name);
        if let Some(ty) = &b.ty {
            self.ty(ty);
        }
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            match &stmt.kind {
                StmtKind::Let(b) | StmtKind::Var(b) => self.binding(b),
                StmtKind::If(s) => {
                    self.block(&s.first.body);
                    for arm in &s.else_ifs {
                        self.block(&arm.body);
                    }
                    if let Some(body) = &s.else_body {
                        self.block(body);
                    }
                }
                StmtKind::For { var, body, .. } => {
                    self.value(var);
                    self.block(body);
                }
                _ => {}
            }
        }
    }

    fn decl_nodes(&mut self, nodes: &[DeclNode]) {
        for node in nodes {
            match node {
                DeclNode::For(g) => {
                    self.value(&g.var);
                    self.decl_nodes(&g.body);
                }
                DeclNode::If(g) => self.decl_nodes(&g.body),
                DeclNode::Line(_) | DeclNode::Use(_) => {}
            }
        }
    }
}

fn declare_item(names: &mut Names, kind: &ItemKind) {
    match kind {
        ItemKind::Decl(block) => {
            if let DeclBody::Lines(nodes) = &block.body {
                names.decl_nodes(nodes);
            }
        }
        ItemKind::Cart(_) | ItemKind::Kit(_) => {}
        ItemKind::Params(params) => {
            for p in params {
                names.value(&p.name);
                names.ty(&p.ty);
            }
        }
        ItemKind::Struct(s) => {
            names.value(&s.name);
            for f in &s.fields {
                names.field(&f.name);
                names.ty(&f.ty);
            }
        }
        ItemKind::Let(b) => names.binding(b),
        ItemKind::Fn(f) => {
            names.value(&f.name);
            for p in &f.params {
                names.value(&p.name);
                if let Some(ty) = &p.ty {
                    names.ty(ty);
                }
            }
            if let Some(ret) = &f.ret {
                names.ty(ret);
            }
            names.block(&f.body);
        }
        ItemKind::State(fields) => {
            for f in fields {
                names.value(&f.name);
                names.ty(&f.ty);
            }
        }
        ItemKind::Save(fields) => {
            for f in fields {
                names.value(&f.name);
            }
        }
        ItemKind::Sprite(s) => names.value(&s.name),
        ItemKind::Handler(h) => {
            if let Some(param) = &h.param {
                names.value(param);
            }
            names.block(&h.body);
        }
        ItemKind::View(v) => names.block(&v.body),
        ItemKind::Pet(PetItem::Panel(p)) => names.block(&p.body),
        ItemKind::Pet(_) => {}
    }
}

struct Out<'a> {
    buf: Vec<u8>,
    src: &'a str,
    names: Names,
}

/// `$STR_0`, `$STR_1_4`, `$STR_5_16` or `$STR_17P` by Unicode scalar count.
fn str_bucket(text: &str) -> &'static str {
    match text.chars().count() {
        0 => "$STR_0",
        1..=4 => "$STR_1_4",
        5..=16 => "$STR_5_16",
        _ => "$STR_17P",
    }
}

impl Out<'_> {
    fn tok(&mut self, token: &str) {
        self.buf.extend_from_slice(token.as_bytes());
        self.buf.push(b' ');
    }

    fn id(&mut self, index: u32) {
        let token = format!("$id{index}");
        self.tok(&token);
    }

    /// A name in value position: `$id<N>` when the script declared it.
    fn name(&mut self, ident: &Ident) {
        match self.names.values.get(&ident.name) {
            Some(&index) => self.id(index),
            None => self.tok(&ident.name),
        }
    }

    /// A field name, renamed by what it hangs off ([`FieldBase`]):
    /// `state.x`/`save.x` name declared slots; `kit.fg` and `draw.rect` stay.
    fn field(&mut self, base: FieldBase, ident: &Ident) {
        let index = match base {
            FieldBase::Slot => self.names.values.get(&ident.name),
            FieldBase::Builtin => None,
            FieldBase::User => self.names.fields.get(&ident.name),
        };
        match index {
            Some(&index) => self.id(index),
            None => self.tok(&ident.name),
        }
    }

    fn header(&mut self, header: &Header) {
        self.tok("@meow");
        if let Some(base) = &header.base {
            self.tok(base.node.as_str());
        }
        if let Some(host) = &header.host {
            self.tok(host.node.id());
        }
    }

    fn item(&mut self, kind: &ItemKind) {
        match kind {
            ItemKind::Cart(_) => {}
            ItemKind::Decl(block) => {
                self.tok(block.name.node.canonical());
                if block.opacity.is_some() {
                    self.tok("$NUM");
                }
                self.tok("{");
                match &block.body {
                    DeclBody::Lines(nodes) => self.decl_nodes(nodes),
                    DeclBody::LegacyShader(span) => self.raw(span.slice(self.src)),
                }
                self.tok("}");
            }
            ItemKind::Kit(entries) => {
                self.tok("kit");
                self.tok("{");
                for entry in &entries.entries {
                    self.tok(&entry.key.name);
                    match &entry.parsed {
                        CartValue::Integer(_) | CartValue::Points(_) => self.tok("$NUM"),
                        CartValue::Colors { dark, .. } => {
                            self.tok("$COLOR");
                            if dark.is_some() {
                                self.tok("$COLOR");
                            }
                        }
                        CartValue::Words(_) | CartValue::Invalid => self.tok(str_bucket(&entry.spelling)),
                    }
                    self.tok(";");
                }
                self.tok("}");
            }
            ItemKind::Params(params) => {
                self.tok("params");
                self.tok("{");
                for p in params {
                    self.name(&p.name);
                    self.ty(&p.ty);
                    self.literal(&p.default);
                    if let Some(range) = &p.range {
                        self.tok("in");
                        self.literal(&range.lo);
                        self.literal(&range.hi);
                        if let Some(step) = &range.step {
                            self.tok("step");
                            self.literal(step);
                        }
                    }
                    self.tok(";");
                }
                self.tok("}");
            }
            ItemKind::Struct(s) => {
                self.tok("struct");
                self.name(&s.name);
                self.field_types(&s.fields);
            }
            ItemKind::Let(b) => self.binding("let", b),
            ItemKind::Fn(f) => {
                self.tok("fn");
                self.name(&f.name);
                self.tok("(");
                for p in &f.params {
                    self.name(&p.name);
                    if let Some(ty) = &p.ty {
                        self.ty(ty);
                    }
                    self.tok(",");
                }
                self.tok(")");
                if let Some(ret) = &f.ret {
                    self.tok("->");
                    self.ty(ret);
                }
                self.block(&f.body);
            }
            ItemKind::State(fields) => {
                self.tok("state");
                self.tok("{");
                for f in fields {
                    self.name(&f.name);
                    self.ty(&f.ty);
                    if let Some(init) = &f.init {
                        self.tok("=");
                        self.expr(init);
                    }
                    self.tok(";");
                }
                self.tok("}");
            }
            ItemKind::Save(fields) => {
                self.tok("save");
                self.tok("{");
                for f in fields {
                    self.name(&f.name);
                    self.ty(&f.ty);
                    self.expr(&f.default);
                    self.tok(";");
                }
                self.tok("}");
            }
            ItemKind::Sprite(s) => {
                self.tok("sprite");
                self.name(&s.name);
                self.tok("[");
                for e in &s.palette {
                    self.expr(e);
                }
                self.tok("]");
                self.tok("{");
                for row in &s.rows {
                    let mask: String = row.cells.iter().map(|&c| if c == 0 { '0' } else { '1' }).collect();
                    self.tok(&mask);
                }
                self.tok("}");
            }
            ItemKind::Handler(h) => {
                self.tok("on");
                self.tok(&h.event.name);
                if let Some(param) = &h.param {
                    self.name(param);
                }
                self.block(&h.body);
            }
            ItemKind::View(v) => {
                self.tok("view");
                if let Some(name) = &v.name {
                    self.tok(&name.name);
                }
                self.block(&v.body);
            }
            ItemKind::Pet(item) => self.pet(item),
        }
    }

    /// Pet-host items: head words and keys kept, values through the
    /// declaration-layer rule (colours and numbers replaced), so a recoloured
    /// outfit has the same stream (PET_OUTFIT §2.9).
    fn pet(&mut self, item: &PetItem) {
        self.tok(item.word());
        match item {
            PetItem::Block(b) => {
                if let Some(name) = &b.name {
                    self.raw(&name.name);
                }
                self.pet_entries(&b.entries);
            }
            PetItem::Panel(p) => {
                self.raw(&p.name.name);
                for e in &p.edges {
                    self.raw(&e.name);
                }
                self.pet_entries(&p.entries);
                self.block(&p.body);
            }
            PetItem::Seam(s) => {
                for e in [&s.a, &s.b] {
                    self.raw(&e.panel.name);
                    self.raw(&e.edge.name);
                }
                if s.gather.is_some() {
                    self.tok("gather");
                    self.tok("$NUM");
                }
                if s.flip {
                    self.tok("flip");
                }
            }
            PetItem::Pin(p) => {
                self.raw(&p.edge.panel.name);
                self.raw(&p.edge.edge.name);
                self.tok(&p.bone.name);
            }
        }
    }

    fn pet_entries(&mut self, entries: &[PetEntry]) {
        self.tok("{");
        for e in entries {
            self.tok(&e.key.name);
            self.decl_nodes(std::slice::from_ref(&DeclNode::Line(e.value.clone())));
        }
        self.tok("}");
    }
}

/// What a field access hangs off, for [`Out::field`].
#[derive(Clone, Copy)]
enum FieldBase {
    /// `state` or `save`: the field is a declared slot.
    Slot,
    /// `kit` or an undeclared name such as `draw`: the field is built in.
    Builtin,
    /// A user name or any other expression: maybe a user record field.
    User,
}

impl Out<'_> {
    fn base_of(&self, expr: &Expr) -> FieldBase {
        match &expr.kind {
            ExprKind::Name(NameRef::State(_) | NameRef::Save(_)) => FieldBase::Slot,
            ExprKind::Name(NameRef::Kit(_)) => FieldBase::Builtin,
            ExprKind::Name(NameRef::Ident(i)) if !self.names.values.contains_key(&i.name) => FieldBase::Builtin,
            _ => FieldBase::User,
        }
    }

    fn decl_nodes(&mut self, nodes: &[DeclNode]) {
        for node in nodes {
            match node {
                DeclNode::Line(line) => {
                    for segment in &line.segments {
                        match segment {
                            DeclSegment::Raw(span) => self.raw(span.slice(self.src)),
                            DeclSegment::Slot(slot) => {
                                self.tok("${");
                                self.expr(&slot.expr);
                                if let Some(unit) = &slot.unit {
                                    self.tok(unit.node.suffix());
                                }
                                self.tok("}");
                            }
                        }
                    }
                    self.tok(";");
                }
                DeclNode::For(g) => {
                    self.tok("for");
                    self.name(&g.var);
                    self.expr(&g.lo);
                    self.expr(&g.hi);
                    self.tok("{");
                    self.decl_nodes(&g.body);
                    self.tok("}");
                }
                DeclNode::If(g) => {
                    self.tok("if");
                    self.expr(&g.cond);
                    self.tok("{");
                    self.decl_nodes(&g.body);
                    self.tok("}");
                }
                DeclNode::Use(name) => {
                    self.tok("use");
                    self.name(name);
                }
            }
        }
    }

    /// Declaration-layer text (legacy lines, legacy shader bodies): comments
    /// dropped by the legacy rule, words kept (they are schema keys), numbers,
    /// colours and strings replaced, non-ASCII runs bucketed like strings.
    fn raw(&mut self, text: &str) {
        let text = crate::parse::strip_decl_comment(text);
        let bytes = text.as_bytes();
        let mut i = 0usize;
        let run = |from: usize, keep: &dyn Fn(u8) -> bool| {
            let mut end = from;
            while end < bytes.len() && keep(bytes[end]) {
                end += 1;
            }
            end
        };
        while i < bytes.len() {
            let b = bytes[i];
            let next = bytes.get(i + 1).copied().unwrap_or(0);
            if b.is_ascii_whitespace() {
                i += 1;
            } else if b == b'#' && next.is_ascii_hexdigit() {
                i = run(i + 1, &|c| c.is_ascii_alphanumeric());
                self.tok("$COLOR");
            } else if b.is_ascii_digit() || (b == b'.' && next.is_ascii_digit()) {
                i = run(i, &|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'%');
                self.tok("$NUM");
            } else if b == b'"' || b == b'\'' {
                let end = run(i + 1, &|c| c != b);
                self.tok(str_bucket(&text[i + 1..end]));
                i = (end + 1).min(bytes.len());
            } else if b.is_ascii_alphabetic() || b == b'_' {
                let end = run(i, &|c| c.is_ascii_alphanumeric() || c == b'_');
                self.tok(&text[i..end]);
                i = end;
            } else if !b.is_ascii() {
                let end = run(i, &|c| !c.is_ascii());
                self.tok(str_bucket(&text[i..end]));
                i = end;
            } else {
                self.tok(&text[i..i + 1]);
                i += 1;
            }
        }
    }

    fn literal(&mut self, lit: &Literal) {
        self.tok(match &lit.kind {
            LiteralKind::Num(_) => "$NUM",
            LiteralKind::Color(_) => "$COLOR",
            LiteralKind::Str(s) => str_bucket(s),
            LiteralKind::Bool(_) => "$BOOL",
        });
    }

    fn ty(&mut self, ty: &TypeExpr) {
        match &ty.kind {
            TypeKind::Num => self.tok("num"),
            TypeKind::Bool => self.tok("bool"),
            TypeKind::Str => self.tok("str"),
            TypeKind::Text => self.tok("text"),
            TypeKind::Image => self.tok("image"),
            TypeKind::Color => self.tok("color"),
            TypeKind::Vec2 => self.tok("vec2"),
            TypeKind::Vec3 => self.tok("vec3"),
            TypeKind::Vec4 => self.tok("vec4"),
            TypeKind::Named(name) => self.name(name),
            TypeKind::Enum(variants) => {
                self.tok("enum");
                self.tok("(");
                for v in variants {
                    self.tok(str_bucket(&v.node));
                }
                self.tok(")");
            }
            TypeKind::Array { elem, .. } => {
                self.tok("array");
                self.ty(elem);
                self.tok("$NUM");
            }
            TypeKind::List { elem, .. } => {
                self.tok("list");
                self.ty(elem);
                self.tok("$NUM");
            }
            TypeKind::Record(fields) => self.field_types(fields),
        }
    }

    fn field_types(&mut self, fields: &[FieldType]) {
        self.tok("{");
        for f in fields {
            self.field(FieldBase::User, &f.name);
            self.ty(&f.ty);
            self.tok(";");
        }
        self.tok("}");
    }

    fn binding(&mut self, keyword: &str, b: &Binding) {
        self.tok(keyword);
        self.name(&b.name);
        if let Some(ty) = &b.ty {
            self.ty(ty);
        }
        self.tok("=");
        self.expr(&b.init);
    }
}

impl Out<'_> {
    fn block(&mut self, block: &Block) {
        self.tok("{");
        for stmt in &block.stmts {
            self.stmt(&stmt.kind);
            self.tok(";");
        }
        self.tok("}");
    }

    fn stmt(&mut self, kind: &StmtKind) {
        match kind {
            StmtKind::Let(b) => self.binding("let", b),
            StmtKind::Var(b) => self.binding("var", b),
            StmtKind::Assign { place, op, value } => {
                self.tok(match op {
                    AssignOp::Set => "=",
                    AssignOp::Add => "+=",
                    AssignOp::Sub => "-=",
                    AssignOp::Mul => "*=",
                    AssignOp::Div => "/=",
                });
                self.place(place);
                self.expr(value);
            }
            StmtKind::If(s) => {
                self.tok("if");
                self.expr(&s.first.cond);
                self.block(&s.first.body);
                for arm in &s.else_ifs {
                    self.tok("elif");
                    self.expr(&arm.cond);
                    self.block(&arm.body);
                }
                if let Some(body) = &s.else_body {
                    self.tok("else");
                    self.block(body);
                }
            }
            StmtKind::For { var, iter, body, .. } => {
                self.tok("for");
                self.name(var);
                match iter {
                    ForIter::Range { lo, hi } => {
                        self.tok("..");
                        self.expr(lo);
                        self.expr(hi);
                    }
                    ForIter::Each(e) => {
                        self.tok("in");
                        self.expr(e);
                    }
                }
                self.block(body);
            }
            StmtKind::Return(value) => {
                self.tok("return");
                if let Some(e) = value {
                    self.expr(e);
                }
            }
            StmtKind::While { cond, body } => {
                self.tok("while");
                self.expr(cond);
                self.block(body);
            }
            StmtKind::Break => self.tok("break"),
            StmtKind::Continue => self.tok("continue"),
            StmtKind::Call(call) => self.call(call),
            StmtKind::DrawPath { call, body } => {
                self.tok("draw.path");
                self.call(call);
                self.block(body);
            }
        }
    }

    fn name_ref(&mut self, root: &NameRef) {
        match root {
            NameRef::Ident(i) => self.name(i),
            NameRef::State(_) => self.tok("state"),
            NameRef::Save(_) => self.tok("save"),
            NameRef::Kit(_) => self.tok("kit"),
        }
    }

    fn place(&mut self, place: &Place) {
        let mut base = match &place.root {
            NameRef::State(_) | NameRef::Save(_) => FieldBase::Slot,
            NameRef::Kit(_) => FieldBase::Builtin,
            NameRef::Ident(i) if !self.names.values.contains_key(&i.name) => FieldBase::Builtin,
            NameRef::Ident(_) => FieldBase::User,
        };
        self.tok("(");
        self.name_ref(&place.root);
        for step in &place.path {
            match step {
                PlaceStep::Field(name) => {
                    self.tok(".");
                    self.field(base, name);
                }
                PlaceStep::Index(e) => {
                    self.tok("[");
                    self.expr(e);
                }
            }
            base = FieldBase::User;
        }
        self.tok(")");
    }

    fn call(&mut self, call: &Call) {
        self.tok("call");
        self.tok("(");
        self.expr(&call.callee);
        for arg in &call.args {
            self.expr(arg);
        }
        self.tok(")");
    }

    fn expr(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Num(_) => self.tok("$NUM"),
            ExprKind::Color(_) => self.tok("$COLOR"),
            ExprKind::Str(s) => self.tok(str_bucket(s)),
            ExprKind::Bool(_) => self.tok("$BOOL"),
            ExprKind::Name(root) => self.name_ref(root),
            ExprKind::VecCtor { dim, args } => {
                self.tok(match dim {
                    VecDim::D2 => "vec2",
                    VecDim::D3 => "vec3",
                    VecDim::D4 => "vec4",
                });
                self.list(args);
            }
            ExprKind::Array(items) => {
                self.tok("array");
                self.list(items);
            }
            ExprKind::Record(fields) => {
                self.tok("record");
                self.tok("(");
                for (name, value) in fields {
                    self.field(FieldBase::User, name);
                    self.expr(value);
                }
                self.tok(")");
            }
            ExprKind::Unary { op, expr } => {
                self.tok(match op {
                    UnOp::Neg => "neg",
                    UnOp::Not => "!",
                });
                self.expr(expr);
            }
            ExprKind::Binary { op, lhs, rhs } => {
                self.tok(op.symbol());
                self.expr(lhs);
                self.expr(rhs);
            }
            ExprKind::Ternary { cond, then, otherwise } => {
                self.tok("?:");
                self.expr(cond);
                self.expr(then);
                self.expr(otherwise);
            }
            ExprKind::Field { base, name } => {
                let kind = self.base_of(base);
                self.tok(".");
                self.expr(base);
                self.field(kind, name);
            }
            ExprKind::Index { base, index } => {
                self.tok("[");
                self.expr(base);
                self.expr(index);
            }
            ExprKind::Call(call) => self.call(call),
        }
    }

    fn list(&mut self, items: &[Expr]) {
        self.tok("(");
        for e in items {
            self.expr(e);
        }
        self.tok(")");
    }
}
