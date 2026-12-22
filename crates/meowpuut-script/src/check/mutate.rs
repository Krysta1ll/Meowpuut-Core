//! `E-MUT-004` through calls (§5.2): a function called inside `for x in xs`
//! must not `push`, `removeAt` or `clear` that list, directly or through the
//! functions it calls, so the loop's aliases stay valid and its bound stays
//! the list's length. Runs after `effects::graph` has propagated each
//! function's list writes over the call graph.

use super::Cx;
use crate::diag::{Code, Diagnostic};
use crate::limits;

pub(crate) fn through_calls(cx: &mut Cx<'_, '_>) {
    let mut found = Vec::new();
    for summary in cx.fn_own.iter().chain(&cx.entries) {
        for call in summary.calls.iter().filter(|c| !c.iterating.is_empty()) {
            let Some(info) = cx.fns.get(call.callee) else { continue };
            let hit = info.facts.list_writes.iter().find(|w| match &w.key {
                Some(key) => call.iterating.contains(key),
                None => true,
            });
            if let Some(w) = hit {
                found.push((call.span, call.callee, w.key.clone(), w.method));
            }
        }
    }
    for (span, callee, key, method) in found {
        let chain = chain(cx, callee, &key);
        let list = key.as_deref().map_or("a list reached through an index".to_string(), |k| format!("`{k}`"));
        cx.push(
            Diagnostic::new(Code::EMut004, span, format!("{chain} calls `{method}` on {list}, which this loop iterates"))
                .fix(format!("move the call after the loop, or collect what to change and `{method}` after it.")),
        );
    }
}

/// `` `p` `` or `` `p` -> `q` ``: the functions from the call to the write.
fn chain(cx: &Cx<'_, '_>, start: usize, key: &Option<String>) -> String {
    let mut names = Vec::new();
    let mut cur = Some(start);
    while let Some(i) = cur.filter(|_| names.len() <= limits::CALL_DEPTH as usize) {
        if let Some(f) = cx.g.fns.get(i) {
            names.push(format!("`{}`", f.name.name));
        }
        cur = cx.fns.get(i).and_then(|info| info.facts.list_writes.iter().find(|w| &w.key == key)).and_then(|w| w.origin.via);
    }
    names.join(" -> ")
}
