//! A draft with undo and redo (`studio::Session`) behind the JSON surface: the handle the apps keep while an author
//! edits. Every answer carries the draft's `revision`, which hosts key their caches on.

use meowpuut_script::studio::Session;
use serde_json::{json, Value};

use super::{applied_doc, edit_refused, fixed_list, parse, stateless, Answer, Request, E_OPEN};

pub struct StudioSession {
    inner: Session,
}

fn with_revision(mut a: Answer, revision: u64) -> Answer {
    if let Value::Object(map) = &mut a.body {
        map.insert("revision".into(), json!(revision));
    }
    a
}

impl StudioSession {
    /// Opens a draft. A source that does not check gives `E_OPEN` and its errors as `{"diagnostics": [...]}`.
    pub fn open(src: &[u8]) -> Result<Self, Answer> {
        let text = std::str::from_utf8(src).map_err(|_| Answer::bad("the source is not UTF-8"))?;
        match Session::open(text) {
            Ok(inner) => Ok(Self { inner }),
            Err(errors) => Err(Answer { code: E_OPEN, body: json!({ "diagnostics": fixed_list(&errors) }) }),
        }
    }

    #[must_use]
    pub fn source(&self) -> &str {
        self.inner.source()
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.inner.revision()
    }

    /// One request on the draft: `apply` (its `edits`), `set_source` (`text`), `undo`, `redo`, `source`, and the
    /// stateless ops of [`super::dispatch`] run on the draft's text with the import it was opened from.
    pub fn request(&mut self, json_in: &[u8]) -> Answer {
        let req = match parse(json_in) {
            Ok(r) => r,
            Err(a) => return a,
        };
        let a = self.run(req);
        with_revision(a, self.inner.revision())
    }

    fn run(&mut self, mut req: Request) -> Answer {
        match req.op.as_str() {
            "apply" => {
                let edits: Result<Vec<_>, String> = req.edits.iter().map(super::edit).collect();
                let edits = match edits {
                    Ok(e) => e,
                    Err(e) => return Answer::bad(e),
                };
                match self.inner.apply(&edits) {
                    Ok(a) => Answer { code: 0, body: applied_doc(&a) },
                    Err(e) => edit_refused(&e),
                }
            }
            "set_source" => {
                let Some(text) = req.text.take() else { return Answer::bad("set_source needs `text`") };
                let r = self.inner.set_source(&text);
                Answer { code: 0, body: json!({ "accepted": r.accepted, "source": self.inner.source(), "diagnostics": fixed_list(&r.diagnostics) }) }
            }
            "undo" => {
                let done = self.inner.undo();
                Answer { code: 0, body: json!({ "done": done, "source": self.inner.source() }) }
            }
            "redo" => {
                let done = self.inner.redo();
                Answer { code: 0, body: json!({ "done": done, "source": self.inner.source() }) }
            }
            "source" => Answer { code: 0, body: json!({ "source": self.inner.source() }) },
            _ => {
                req.source = self.inner.source().to_string();
                if req.imported.is_none() {
                    req.imported = Some(self.inner.imported().to_string());
                }
                stateless(&req)
            }
        }
    }
}

