//! Version routing (LANGUAGE.md §2.1, §2.2).
//!
//! Routing looks at the header line and, for a 9.0-or-later header only, at
//! whether the file has any 8.0 construct. It never parses a legacy file with
//! the new grammar: for a legacy route the header's `base` and anything after
//! it are not even read.

use crate::ast::{Base, Header, Version};
use crate::diag::{clip, suggest, Code, Diagnostic, Sink};
use crate::host::{self, HostId};
use crate::lex::{self, TopLine};
use crate::limits;
use crate::norm;
use crate::span::{Span, Spanned};

/// Why a file goes down the frozen legacy path.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum LegacyReason {
    /// The header has no version.
    NoVersion,
    /// The version is below 7.0.
    Below7,
    /// The version is 9.0 or later and the file has no 8.0 construct: no new
    /// top-level item, no `${`, no `for <host>`. Carries `W-VER-002`.
    FutureButLegacyContent,
}

/// Which path a file takes. Exactly one of these, decided from the header.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Route {
    /// The L path: today's parser, byte for byte. This crate does not parse
    /// the file; it only says so.
    Legacy(LegacyReason),
    /// `7.x`: rejected with `E-VER-003`, content not parsed.
    Draft7,
    /// `8.x`: the N path, this crate.
    New,
    /// `9.0` or later with 8.0 constructs, or a version this crate cannot
    /// read: rejected with `E-VER-001`.
    Future,
}

impl Route {
    /// True only for the path this crate parses and checks.
    pub const fn is_new(self) -> bool {
        matches!(self, Route::New)
    }
}

/// The outcome of routing one input.
#[derive(Clone, Debug, PartialEq)]
pub struct Routing {
    pub route: Route,
    pub header: Header,
    /// The script inside the input: from the `@meow` line to the end of the
    /// fenced block that holds it, or to the end of the input (`N-NRM-001`).
    /// Banner text before it and anything after the fence are outside.
    pub script: Span,
    /// The header named a host that does not exist (`E-HST-001`), so
    /// `header.host` is `None` without meaning the default host.
    pub unknown_host: bool,
}

/// One blank-separated word of the header line.
#[derive(Clone, Copy)]
struct Word<'a> {
    text: &'a str,
    span: Span,
}

/// A version word: the number, and whether the word was nothing but
/// `[v]digits[.digits]`.
struct Written {
    version: Version,
    exact: bool,
}

/// Reads the header and chooses the route.
///
/// `None` means the input was rejected whole and nothing else may run: it is
/// over the size limit (`E-LIM-001`) or has no `@meow` line (`E-SYN-001`).
/// Otherwise the route is returned even when it carries an error
/// (`E-VER-001`, `E-VER-003`, a bad header on the N path).
pub fn classify(source: &str, sink: &mut Sink) -> Option<Routing> {
    if source.len() > limits::SOURCE_BYTES_DATA {
        sink.push(too_large(Span::at(0), source.len(), limits::SOURCE_BYTES_DATA, "the input"));
        return None;
    }
    let script = norm::extract(source, sink);
    classify_span(source, script, sink)
}

/// Routes a script already extracted by the host, without searching for fences again.
pub(crate) fn classify_script(source: &str, sink: &mut Sink) -> Option<Routing> {
    if source.len() > limits::SOURCE_BYTES_DATA {
        sink.push(too_large(Span::at(0), source.len(), limits::SOURCE_BYTES_DATA, "the input"));
        return None;
    }
    let script = source.strip_prefix("@meow").filter(|rest| {
        rest.is_empty() || rest.starts_with(char::is_whitespace)
    }).map(|_| Span::new(0, source.trim_end().len()));
    classify_span(source, script, sink)
}

fn classify_span(source: &str, script: Option<Span>, sink: &mut Sink) -> Option<Routing> {
    let Some(script) = script else {
        sink.push(
            Diagnostic::new(Code::ESyn001, Span::at(0), "no `@meow` header line found")
                .expected("an \"@meow <version>\" header line")
                .fix("start the script with the line `@meow 8.0`."),
        );
        return None;
    };
    let line = lex::lines(source, script).first().copied().unwrap_or(Span::at(script.start as usize));
    let words = header_words(source, line);
    let mut header = Header { span: line, version: None, base: None, host: None };

    let written = words.get(1).and_then(|w| read_version(w.text).map(|v| (*w, v)));
    let Some((word, written)) = written else {
        let route = Route::Legacy(LegacyReason::NoVersion);
        return Some(Routing { route, header, script, unknown_host: false });
    };
    let version = written.version;
    header.version = Some(Spanned::new(version, word.span));
    let mut unknown_host = false;
    let route = if version.major < 7 {
        Route::Legacy(LegacyReason::Below7)
    } else if !written.exact {
        sink.push(
            Diagnostic::new(
                Code::EVer001,
                word.span,
                format!("cannot read the header version `{}`", clip(word.text)),
            )
            .expected("a version of the form `8.0`")
            .fix("write the header as `@meow 8.0`."),
        );
        Route::Future
    } else if version.major == 7 {
        sink.push(draft7(word));
        Route::Draft7
    } else if version.major == 8 {
        if script.len() > limits::SOURCE_BYTES_PROGRAM && has_program_item(source, script) {
            sink.push(too_large(line, script.len(), limits::SOURCE_BYTES_PROGRAM, "a script with program items"));
            return None;
        }
        let canonical = format!("{}.{}", version.major, version.minor);
        if word.text != canonical {
            sink.push(Diagnostic::new(
                Code::NNrm002,
                word.span,
                format!("header version `{}` was read as `{canonical}`", clip(word.text)),
            ));
        }
        unknown_host = read_new_header(&words, &mut header, sink);
        Route::New
    } else if has_new_construct(source, script, &words) {
        sink.push(
            Diagnostic::new(
                Code::EVer001,
                word.span,
                format!("`@meow {}` is newer than this app supports", clip(word.text)),
            )
            .expected("`@meow 8.0`")
            .fix("update the app to open this script, or rewrite the script as `@meow 8.0`."),
        );
        Route::Future
    } else {
        sink.push(
            Diagnostic::new(
                Code::WVer002,
                word.span,
                format!(
                    "the header says `@meow {}` but the content is the old theme grammar; it is read as a legacy theme",
                    clip(word.text)
                ),
            )
            .fix("write the header as `@meow 6.0`."),
        );
        Route::Legacy(LegacyReason::FutureButLegacyContent)
    };
    Some(Routing { route, header, script, unknown_host })
}

fn too_large(span: Span, size: usize, limit: usize, what: &str) -> Diagnostic {
    Diagnostic::new(
        Code::ELim001,
        span,
        format!("{what} is {size} bytes; the limit is {limit}"),
    )
    .fix(format!("shorten the script to at most {limit} bytes."))
}

/// The `E-VER-003` of §2.4, word for word.
fn draft7(word: Word<'_>) -> Diagnostic {
    Diagnostic::new(
        Code::EVer003,
        word.span,
        format!("`@meow {}` was an unreleased draft and is not supported", clip(word.text)),
    )
    .expected("`@meow 8.0` (or a 2.1-6.0 header for a plain theme)")
    .fix("rewrite this script as `@meow 8.0`; replace `deckMode`, `effects.stage` and `effects.canvas` with a `for keyboard.canvas` program (`cart`, `state`, `on`, `view`).")
}

/// The words of the header line, up to a `//` or `#` comment.
fn header_words(source: &str, line: Span) -> Vec<Word<'_>> {
    let text = line.slice(source);
    let base = line.start as usize;
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let ends = text.char_indices().chain(std::iter::once((text.len(), ' ')));
    for (i, c) in ends {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(from)) => {
                let word = text.get(from..i).unwrap_or("");
                if word.starts_with("//") || word.starts_with('#') {
                    break;
                }
                out.push(Word { text: word, span: Span::new(base + from, base + i) });
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// `VERSION`: `[v]digits[.digits]`. Like the legacy reader, any number of
/// leading `v` is dropped and a word that then starts with a digit is a
/// version; `exact` says whether it was nothing more than that.
fn read_version(word: &str) -> Option<Written> {
    let text = word.trim_start_matches('v');
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let number = |s: &str| {
        s.bytes().fold(0u16, |n, b| n.saturating_mul(10).saturating_add(u16::from(b & 0x0F)))
    };
    let major_len = digits(text);
    if major_len == 0 {
        return None;
    }
    let (major, rest) = text.split_at_checked(major_len)?;
    let (minor, exact) = match rest.strip_prefix('.') {
        None => (0, rest.is_empty()),
        Some(after) => {
            let minor_len = digits(after);
            let (minor, tail) = after.split_at_checked(minor_len)?;
            (number(minor), minor_len > 0 && tail.is_empty())
        }
    };
    let exact = exact && word.len() - text.len() <= 1;
    Some(Written { version: Version { major: number(major), minor }, exact })
}

/// Reads `[base IDENT] [for host]` of an 8.x header, in that order. Returns
/// whether the host was named but is unknown.
fn read_new_header(words: &[Word<'_>], header: &mut Header, sink: &mut Sink) -> bool {
    const SHAPE: &str = "`@meow 8.0 [base current|classic|pixel] [for <host>]`";
    let mut unknown_host = false;
    let mut rest = words.get(2..).unwrap_or(&[]);
    if let [key, tail @ ..] = rest {
        if key.text == "base" {
            match tail.first() {
                Some(value) => match Base::from_text(value.text) {
                    Some(base) => header.base = Some(Spanned::new(base, value.span)),
                    None => {
                        let names = ["current", "classic", "pixel"];
                        let written = clip(value.text);
                        let mut d = Diagnostic::new(
                            Code::ESyn001,
                            value.span,
                            format!("unknown base `{written}`"),
                        )
                        .expected("one of `current`, `classic`, `pixel`");
                        d = match suggest(value.text, &names) {
                            Some(name) => d
                                .did_you_mean(format!("`{name}`"))
                                .fix(format!("replace `{written}` with `{name}`.")),
                            None => d.fix("write `base current`, `base classic` or `base pixel`, or remove `base`."),
                        };
                        sink.push(d);
                    }
                },
                None => {
                    sink.push(
                        Diagnostic::new(Code::ESyn001, key.span, "`base` needs a value")
                            .expected("one of `current`, `classic`, `pixel` after `base`")
                            .fix("write `base current`, `base classic` or `base pixel`, or remove `base`."),
                    );
                }
            }
            rest = tail.get(1..).unwrap_or(&[]);
        }
    }
    if let [key, tail @ ..] = rest {
        if key.text == "for" {
            match tail.first() {
                Some(name) => match host::resolve(name.text) {
                    Some(found) => {
                        if found.via_alias {
                            sink.push(Diagnostic::new(
                                Code::NNrm003,
                                name.span,
                                format!("host alias `{}` was read as `{}`", clip(name.text), found.host.id()),
                            ));
                        }
                        header.host = Some(Spanned::new(found.host, name.span));
                    }
                    None => {
                        unknown_host = true;
                        sink.push(unknown_host_diagnostic(name.text, name.span));
                    }
                },
                None => {
                    unknown_host = true;
                    sink.push(
                        Diagnostic::new(Code::ESyn001, key.span, "`for` needs a host")
                            .expected("a host id such as `keyboard.canvas` after `for`")
                            .fix("write the host after `for`, or remove `for` to target `keyboard.theme`."),
                    );
                }
            }
            rest = tail.get(1..).unwrap_or(&[]);
        }
    }
    if let Some(extra) = rest.first() {
        sink.push(
            Diagnostic::new(
                Code::ESyn001,
                extra.span,
                format!("unexpected `{}` in the header", clip(extra.text)),
            )
            .expected(format!("the end of the header line; its shape is {SHAPE}"))
            .fix(format!("remove `{}` from the header line.", clip(extra.text))),
        );
    }
    unknown_host
}

/// `E-HST-001` for a name that is no host id and no alias, with a
/// did-you-mean over both.
pub fn unknown_host_diagnostic(name: &str, span: Span) -> Diagnostic {
    let found = unknown_host_suggestion(name);
    let name = clip(name);
    let ids: Vec<&str> = HostId::ALL.iter().map(|h| h.id()).collect();
    let d = Diagnostic::new(Code::EHst001, span, format!("unknown host `{name}`"))
        .expected(format!("one of {}", ids.join(", ")));
    match found {
        Some(id) => d.did_you_mean(format!("`{id}`")).fix(format!("replace `{name}` with `{id}`.")),
        None => d.fix("name one of the listed hosts after `for`, or remove `for` to target `keyboard.theme`."),
    }
}

/// The full id of the host whose id or alias is closest to `name`.
fn unknown_host_suggestion(name: &str) -> Option<&'static str> {
    let mut names: Vec<&str> = Vec::new();
    for h in HostId::ALL {
        names.push(h.id());
        names.extend(h.profile().aliases);
    }
    suggest(name, &names).and_then(host::resolve).map(|found| found.host.id())
}

/// Whether a `>= 9.0` file has anything the legacy grammar lacks (§2.2): a
/// `for` in the header, a `${`, or a top-level line that starts a new item.
fn has_new_construct(source: &str, script: Span, words: &[Word<'_>]) -> bool {
    words.iter().skip(1).any(|w| w.text == "for")
        || script.slice(source).contains("${")
        || top_level_starts(source, script).any(|s| s.is_new_construct())
}

/// Whether any line, at any brace depth, has the shape of a program-layer
/// item start (the 32 KiB rule, decided before parsing; SPEC_NOTES 12).
fn has_program_item(source: &str, script: Span) -> bool {
    lex::lines(source, script).into_iter().skip(1).any(|line| {
        matches!(lex::classify_top_line(line.slice(source)), TopLine::Item(s) if s.is_program_layer())
    })
}

/// The item starts on lines at brace depth 0, counting braces line by line
/// the way the legacy parser does.
fn top_level_starts(source: &str, script: Span) -> impl Iterator<Item = lex::ItemStart> + '_ {
    let mut depth = 0usize;
    lex::lines(source, script).into_iter().skip(1).filter_map(move |line| {
        let text = line.slice(source);
        let class = lex::classify_top_line(text);
        let found = match class {
            TopLine::Item(start) if depth == 0 => Some(start),
            _ => None,
        };
        if class != TopLine::Comment {
            let opens = text.bytes().filter(|&b| b == b'{').count();
            let closes = text.bytes().filter(|&b| b == b'}').count();
            depth = depth.saturating_add(opens).saturating_sub(closes);
        }
        found
    })
}
