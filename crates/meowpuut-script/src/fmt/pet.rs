//! The pet-host items (PET_OUTFIT §2.2, §3.2): blocks of `key: value`
//! lines, `panel` with its lines then its statements, `seam` and `pin`.

use super::decl::line_text;
use super::pad;
use super::stmt::stmt;
use crate::ast::{EdgeRef, PetEntry, PetItem};
use crate::lex::PetHead;

/// After every item of the twelve forms, in the order a reader builds an
/// outfit or a pattern: the header block, cloths and fabrics, layers,
/// panels, then seams and pins.
pub(super) fn group(item: &PetItem) -> u8 {
    match item {
        PetItem::Block(b) => match b.head.node {
            PetHead::Outfit | PetHead::Garment => 13,
            PetHead::Fabric | PetHead::Cloth => 14,
            PetHead::Wear => 15,
            PetHead::Panel => 16,
        },
        PetItem::Panel(_) => 16,
        PetItem::Seam(_) => 17,
        PetItem::Pin(_) => 18,
    }
}

pub(super) fn item(out: &mut String, item: &PetItem, source: &str) {
    match item {
        PetItem::Block(b) => {
            out.push_str(b.head.node.word());
            if let Some(name) = &b.name {
                out.push(' ');
                out.push_str(&name.name);
            }
            if b.entries.is_empty() {
                out.push_str(" { }");
                return;
            }
            out.push_str(" {\n");
            entries(out, &b.entries, source);
            out.push('}');
        }
        PetItem::Panel(p) => {
            out.push_str("panel ");
            out.push_str(&p.name.name);
            out.push('(');
            let edges: Vec<&str> = p.edges.iter().map(|e| e.name.as_str()).collect();
            out.push_str(&edges.join(", "));
            out.push(')');
            if p.entries.is_empty() && p.body.stmts.is_empty() {
                out.push_str(" { }");
                return;
            }
            out.push_str(" {\n");
            entries(out, &p.entries, source);
            for s in &p.body.stmts {
                pad(out, 1);
                stmt(out, s, 1);
                out.push('\n');
            }
            out.push('}');
        }
        PetItem::Seam(s) => {
            out.push_str("seam ");
            edge(out, &s.a);
            out.push_str(" ~ ");
            edge(out, &s.b);
            if let Some(g) = &s.gather {
                out.push_str(" gather ");
                super::expr::number(out, crate::ast::NumLit { value: g.node, unit: None });
            }
            if s.flip {
                out.push_str(" flip");
            }
        }
        PetItem::Pin(p) => {
            out.push_str("pin ");
            edge(out, &p.edge);
            out.push_str(" to ");
            out.push_str(&p.bone.name);
        }
    }
}

fn entries(out: &mut String, entries: &[PetEntry], source: &str) {
    for e in entries {
        pad(out, 1);
        out.push_str(&e.key.name);
        out.push(':');
        let value = line_text(&e.value, source);
        if !value.is_empty() {
            out.push(' ');
            out.push_str(&value);
        }
        out.push('\n');
    }
}

fn edge(out: &mut String, e: &EdgeRef) {
    out.push_str(&e.panel.name);
    out.push('.');
    out.push_str(&e.edge.name);
}
