//! The fold evaluator over pet lines: params and top-level lets folded once,
//! then each line's slots printed into words (PET_OUTFIT §2.2: values are
//! baked at compile time).

use super::pattern::Cut;
use super::syntax::{split, Tok};
use crate::ast::{DeclLine, DeclSegment};
use crate::check::Checked;
use crate::diag::{Code, Diagnostic};
use crate::expand::print;
use crate::fold::{Budget, EvalStop, Machine, ParamOverrides, Site, Value};

pub(crate) struct Run<'c, 'a> {
    pub m: Machine<'c, 'a>,
}

impl<'c, 'a> Run<'c, 'a> {
    /// Folds the params and top-level lets; a pattern passes the cat whose
    /// `body.*` they read.
    pub fn new(ch: &'c Checked<'a>, params: &ParamOverrides, budget: Budget, cut: Option<Cut>) -> Result<Self, Box<Diagnostic>> {
        let mut m = Machine::new(ch, budget, Site::Let);
        m.cut = cut;
        if let Err(stop) = crate::fold::init_constants(&mut m, params) {
            return Err(Box::new(m.report(stop)));
        }
        m.site = Site::Slot;
        Ok(Run { m })
    }

    pub fn report(&self, stop: EvalStop) -> Box<Diagnostic> {
        Box::new(self.m.report(stop))
    }

    /// The words of a line with every slot evaluated and printed as the
    /// expansion prints it (`#RRGGBB`, shortest decimal).
    pub fn line(&mut self, line: &DeclLine) -> Result<Vec<Tok>, Box<Diagnostic>> {
        let source = self.m.ch.source;
        let mut out = Vec::new();
        for seg in &line.segments {
            match seg {
                DeclSegment::Raw(span) => {
                    out.extend(split(source, *span).map(|(text, span)| Tok { text: text.to_string(), span }));
                }
                DeclSegment::Slot(slot) => {
                    let value = self.m.expr(&slot.expr).map_err(|s| self.report(s))?;
                    let text = match value {
                        Value::Num(n) => print::number(n),
                        Value::Color(c) => print::colour(c),
                        _ => {
                            return Err(Box::new(Diagnostic::new(Code::ESlt003, slot.span, "this slot takes a number or a colour")));
                        }
                    };
                    out.push(Tok { text, span: slot.span });
                }
            }
        }
        Ok(out)
    }
}
