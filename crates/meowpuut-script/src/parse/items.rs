//! The program-layer items (LANGUAGE.md §4): `params`, `struct`, `let`,
//! `fn`, `state`, `save`, `on`, `view`. Each is lexed as a whole and parsed
//! from its keyword to its closing `}` (or, for `let`, to the end of its
//! statement), which the item scanner already found.

use super::core::{Ctx, PResult, Parser};
use super::scan::RawItem;
use crate::ast::{
    FieldType, Field, FnDecl, Handler, Item, ItemKind, Param, ParamDecl, ParamRange, SaveField,
    StructDecl, ViewDecl,
};
use crate::diag::{clip, Code, Diagnostic};
use crate::lex::{ItemStart, Keyword, TokenKind as K};

/// Parses one program-layer item. `None` when it had an error (reported).
pub(super) fn program(cx: &mut Ctx<'_>, raw: &RawItem) -> Option<Item> {
    cx.node(raw.head).ok()?;
    let toks = cx.lex(raw.span, true).ok()?;
    let mut p = Parser::new(cx, toks, raw.span);
    let kind = p.item(raw.start).ok()?;
    Some(Item { span: raw.span, kind })
}

impl Parser<'_, '_> {
    fn keyword(&mut self, keyword: Keyword) -> PResult<()> {
        self.expect(K::Keyword(keyword), &format!("`{}`", keyword.as_str())).map(|_| ())
    }

    fn item(&mut self, start: ItemStart) -> PResult<ItemKind> {
        let kind = match start {
            ItemStart::Params => {
                self.keyword(Keyword::Params)?;
                ItemKind::Params(self.braced(Self::param_decl)?)
            }
            ItemStart::State => {
                self.keyword(Keyword::State)?;
                ItemKind::State(self.braced(Self::state_field)?)
            }
            ItemStart::Save => {
                self.keyword(Keyword::Save)?;
                ItemKind::Save(self.braced(Self::save_field)?)
            }
            ItemStart::Struct => ItemKind::Struct(self.struct_decl()?),
            ItemStart::Let | ItemStart::LetAlias => {
                if !self.at_keyword(Keyword::Let) {
                    return Err(self.unexpected("`let`"));
                }
                ItemKind::Let(self.binding()?)
            }
            ItemStart::Fn | ItemStart::FnAlias => ItemKind::Fn(self.fn_decl()?),
            ItemStart::On => ItemKind::Handler(self.handler()?),
            ItemStart::View => ItemKind::View(self.view()?),
            // Read by lines, never lexed as a whole (see `parse::parse_item`).
            ItemStart::Block(_)
            | ItemStart::Cart
            | ItemStart::Kit
            | ItemStart::Needs
            | ItemStart::Sprite
            | ItemStart::Pet(_)
            | ItemStart::Seam
            | ItemStart::Pin => {
                return Err(self.unexpected("a program item"));
            }
        };
        self.finish("the end of the item (start the next item on its own line)")?;
        Ok(kind)
    }

    /// `IDENT ":" type "=" literal [ "in" literal ".." literal [ "step" literal ] ]`
    fn param_decl(&mut self) -> PResult<ParamDecl> {
        let name = self.name("a param name")?;
        self.expect(K::Colon, "`:` and the param's type")?;
        let ty = self.ty()?;
        self.expect(K::Assign, "`=` and the param's default value")?;
        let default = self.literal("a `params` default", Code::EEff004)?;
        let range = if self.eat(K::Keyword(Keyword::In)) {
            let lo = self.literal("the lower end of a param's range", Code::ESyn001)?;
            self.expect(K::DotDot, "`..` and the upper end of the range")?;
            let hi = self.literal("the upper end of a param's range", Code::ESyn001)?;
            let tok = self.peek();
            let step = if tok.kind == K::Ident && self.text(tok.span) == "step" {
                self.bump();
                Some(self.literal("a param's step", Code::ESyn001)?)
            } else {
                None
            };
            Some(ParamRange { lo, hi, step })
        } else {
            None
        };
        Ok(ParamDecl { span: name.span.join(self.last), name, ty, default, range })
    }

    /// `IDENT ":" type [ "=" expr ]`
    fn state_field(&mut self) -> PResult<Field> {
        let name = self.name("a state field name")?;
        self.expect(K::Colon, "`:` and the field's type")?;
        let ty = self.ty()?;
        let init = if self.eat(K::Assign) { Some(self.free_expr()?) } else { None };
        Ok(Field { span: name.span.join(self.last), name, ty, init })
    }

    /// `IDENT ":" saveType "=" expr`. Any type parses here; the checker
    /// keeps the `saveType` subset (`E-SAV-001`), so the message can name
    /// the type that does not fit.
    fn save_field(&mut self) -> PResult<SaveField> {
        let name = self.name("a save field name")?;
        self.expect(K::Colon, "`:` and the field's type")?;
        let ty = self.ty()?;
        self.expect(K::Assign, "`=` and the field's default value")?;
        let default = self.free_expr()?;
        Ok(SaveField { span: name.span.join(self.last), name, ty, default })
    }

    /// `"struct" IDENT "{" fieldType { "," fieldType } [ "," ] "}"`. A
    /// struct is a record, so its fields start one type level down.
    fn struct_decl(&mut self) -> PResult<StructDecl> {
        self.keyword(Keyword::Struct)?;
        let name = self.name("a struct name")?;
        let open = self.expect(K::LBrace, "`{` and the struct's fields")?;
        let fields: Vec<FieldType> = self.field_types(1, true)?;
        self.skip_newlines();
        self.close(K::RBrace, "`}`", open.span)?;
        Ok(StructDecl { name, fields })
    }

    /// `"fn" IDENT "(" [ param { "," param } ] ")" [ "->" type ] block`
    fn fn_decl(&mut self) -> PResult<FnDecl> {
        self.keyword(Keyword::Fn)?;
        let name = self.name("a function name")?;
        let open = self.expect(K::LParen, "`(` and the parameters")?;
        let mut params = Vec::new();
        while !self.at(K::RParen) {
            let pname = self.name("a parameter name")?;
            self.cx.node(pname.span)?;
            let ty = if self.eat(K::Colon) { Some(self.ty()?) } else { None };
            params.push(Param { name: pname, ty });
            let comma = self.peek();
            if !self.eat(K::Comma) {
                break;
            }
            if self.at(K::RParen) {
                self.cx.sink.push(Diagnostic::new(Code::NNrm015, comma.span, "a trailing `,` was removed"));
            }
        }
        self.close(K::RParen, "`)`", open.span)?;
        let ret = if self.eat(K::Arrow) { Some(self.ty()?) } else { None };
        let body = self.block()?;
        Ok(FnDecl { name, params, ret, body })
    }

    /// `"on" IDENT [ "(" [ IDENT ] ")" ] block`; `on tick()` loses its empty
    /// parentheses (`N-NRM-018`).
    fn handler(&mut self) -> PResult<Handler> {
        self.keyword(Keyword::On)?;
        let event = self.name("an event name")?;
        let mut param = None;
        if self.at(K::LParen) {
            let open = self.bump();
            if self.at(K::RParen) {
                let close = self.bump();
                self.cx.sink.push(Diagnostic::new(
                    Code::NNrm018,
                    open.span.join(close.span),
                    format!("`on {0}()` was read as `on {0}`", clip(&event.name)),
                ));
            } else {
                param = Some(self.name("the event's parameter name")?);
                self.close(K::RParen, "`)`", open.span)?;
            }
        }
        let body = self.block()?;
        Ok(Handler { event, param, body })
    }

    /// `"view" [ IDENT ] block`
    fn view(&mut self) -> PResult<ViewDecl> {
        self.keyword(Keyword::View)?;
        let name = if self.at(K::Ident) { Some(self.name("a view name")?) } else { None };
        let body = self.block()?;
        Ok(ViewDecl { name, body })
    }
}
