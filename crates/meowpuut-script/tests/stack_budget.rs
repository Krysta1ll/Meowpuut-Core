//! LANGUAGE.md §3.4: the whole pipeline fits a 256 KiB thread stack. The deepest
//! bake-time programs the checker accepts (calls, blocks and expressions
//! nested up to `limits::EVAL_DEPTH` together) run every entry point on such
//! a thread; one level more is `E-LIM-003` from the checker, never an abort.

use meowpuut_script::{check, expand, fold, format, parse, Code, ParamOverrides};

const STACK: usize = 256 * 1024;

#[derive(Clone, Copy)]
enum Opener {
    If,
    For,
}

#[derive(Clone, Copy)]
enum Wrap {
    Paren,
    Min,
}

/// One function of the chain: `n` nested blocks around a `return` whose
/// value wraps the call of the previous function `w` times.
#[derive(Clone, Copy)]
struct Level {
    opener: Opener,
    blocks: usize,
    wrap: Wrap,
    wraps: usize,
}

fn program(chain: &[Level]) -> String {
    let mut s = String::from("@meow 8.0\nfn f0(x: num) -> num {\n  return x + 1\n}\n");
    for (i, l) in chain.iter().enumerate() {
        let i = i + 1;
        s.push_str(&format!("fn f{i}(x: num) -> num {{\n"));
        for b in 0..l.blocks {
            s.push_str(&match l.opener {
                Opener::If => "if x > -1 {\n".to_string(),
                Opener::For => format!("for j{b} in 0..1 {{\n"),
            });
        }
        let mut e = format!("f{}(x)", i - 1);
        for _ in 0..l.wraps {
            e = match l.wrap {
                Wrap::Paren => format!("(1 + {e})"),
                Wrap::Min => format!("min(1e9, {e})"),
            };
        }
        s.push_str(&format!("return {e}\n"));
        s.push_str(&"}\n".repeat(l.blocks));
        s.push_str("return 0\n}\n");
    }
    s.push_str(&format!("let k = f{}(1)\npalette light {{\n  deck: ${{hsl(k, 0.5, 0.5)}}\n}}\n", chain.len()));
    s
}

fn legal(chain: &[Level]) -> bool {
    !check(&program(chain), None).has_errors()
}

/// The deepest chain of this shape the checker accepts: whole levels while
/// they fit (at most 15 above `f0`, the call depth of §6.2), then one level
/// filled block by block and wrap by wrap.
fn deepest(opener: Opener, wrap: Wrap) -> Vec<Level> {
    let full = Level { opener, blocks: 15, wrap, wraps: 30 };
    let mut chain = Vec::new();
    while chain.len() < 15 {
        chain.push(full);
        if !legal(&chain) {
            chain.pop();
            break;
        }
    }
    if chain.len() == 15 {
        return chain;
    }
    let mut top = Level { opener, blocks: 0, wrap, wraps: 0 };
    for field in [0, 1] {
        loop {
            let mut next = top;
            if field == 0 { next.blocks += 1 } else { next.wraps += 1 }
            if next.blocks > 15 || next.wraps > 30 {
                break;
            }
            chain.push(next);
            let ok = legal(&chain);
            chain.pop();
            if !ok {
                break;
            }
            top = next;
        }
    }
    chain.push(top);
    chain
}

/// Every public entry point, on a thread with the given stack.
fn run_all(text: String) -> (bool, bool) {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            let none = ParamOverrides::default();
            let _ = parse(&text);
            let _ = format(&text).map(|o| o.value);
            let checked = !check(&text, None).has_errors();
            let folded = fold(&text, None, &none).map(|o| o.value).is_ok();
            let expanded = expand(&text, None, &none).map(|o| o.value).is_ok();
            assert_eq!(folded, expanded);
            (checked, expanded)
        })
        .expect("spawn")
        .join()
        .expect("join")
}

#[test]
fn the_deepest_legal_bake_runs_on_a_256k_stack() {
    for (opener, wrap) in [(Opener::If, Wrap::Paren), (Opener::For, Wrap::Min), (Opener::If, Wrap::Min), (Opener::For, Wrap::Paren)] {
        let chain = deepest(opener, wrap);
        assert!(!chain.is_empty());
        assert_eq!(run_all(program(&chain)), (true, true));
        // One level more: refused by the checker, and nothing aborts.
        let mut over = chain.clone();
        if let Some(top) = over.last_mut() {
            top.wraps += 1;
        }
        let text = program(&over);
        let report = check(&text, None);
        assert!(report.diagnostics.iter().any(|d| d.code == Code::ELim003), "{}", report.render(&text));
        assert_eq!(run_all(text), (false, false));
    }
}

#[test]
fn the_review_repro_is_refused_without_an_abort() {
    let chain = vec![Level { opener: Opener::If, blocks: 15, wrap: Wrap::Paren, wraps: 30 }; 15];
    let text = program(&chain);
    let report = check(&text, None);
    assert!(report.diagnostics.iter().any(|d| d.code == Code::ELim003), "{}", report.render(&text));
    assert_eq!(run_all(text), (false, false));
}
