//! STUDIO_V2 §4.3 rule 3: a theme piece merged onto the neutral base, and
//! the diagnostics of the merged script mapped back to the piece's lines.

use super::assemble::{assemble, Assembler, Source};
use super::{parse_ok, Component, NEUTRAL_THEME};
use crate::ast::File;
use crate::diag::{Diagnostic, Note};
use crate::report::Report;
use crate::span::Span;

const BASE: usize = 0;
const PIECE: usize = 1;

/// A piece merged onto the neutral base: the script that is checked and
/// previewed for it, and where each part came from.
pub struct Merged {
    pub source: String,
    asm: Assembler,
    header: Span,
}

/// `piece` (already through [`super::ownership::check`]) onto the neutral
/// theme: the base keeps every line the piece does not own, the piece adds
/// its own items and lines.
pub fn onto_neutral(piece: &File, piece_src: &str, component: Component) -> Merged {
    assert!(component.is_theme_piece(), "only a theme piece merges onto the neutral theme, not `{}`", component.id());
    let base = parse_ok(NEUTRAL_THEME);
    let sources = [
        Source { text: NEUTRAL_THEME, file: &base, component: None },
        Source { text: piece_src, file: piece, component: Some(component) },
    ];
    let asm = assemble(&sources, PIECE, &|i, e| i == PIECE || e.owner != component, &|i, _| i == BASE);
    Merged { source: asm.out.clone(), asm, header: piece.header.span }
}

impl Merged {
    /// The piece-source span of a span of [`Merged::source`]; `None` when it
    /// lies in the neutral base.
    pub fn piece_span(&self, span: Span) -> Option<Span> {
        self.asm.origin_of(span).filter(|(origin, _)| *origin == PIECE).map(|(_, s)| s)
    }

    /// `report` of the merged script, with every span on the piece's text. A
    /// diagnostic located in the base (a contrast or budget rule the piece
    /// breaks together with base sections) is put on the piece's header.
    pub fn map_report(&self, mut report: Report, piece_report: &Report) -> Report {
        report.routing.clone_from(&piece_report.routing);
        for d in report.diagnostics.iter_mut().chain(report.notes.iter_mut()) {
            self.map_diagnostic(d);
        }
        report
    }

    fn map_diagnostic(&self, d: &mut Diagnostic) {
        match self.piece_span(d.span) {
            Some(span) => d.span = span,
            None => {
                d.span = self.header;
                d.message = format!("with the neutral base: {}", d.message);
            }
        }
        for note in &mut d.notes {
            let (Note::HotSpot { span, .. } | Note::Related { span, .. }) = note;
            *span = self.piece_span(*span).unwrap_or(self.header);
        }
    }
}
