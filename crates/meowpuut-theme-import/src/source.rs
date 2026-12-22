use std::ops::Range;

use meowpuut_script::span::Span;
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};

/// The script text with CommonMark prefixes removed, and its original locations.
#[derive(Default)]
pub(crate) struct Source {
    pub text: String,
    chunks: Vec<(usize, Range<usize>)>,
}

impl Source {
    fn push(&mut self, text: &str, original: Range<usize>) {
        if !text.is_empty() {
            self.chunks.push((self.text.len(), original));
            self.text.push_str(text);
        }
    }

    fn at(&self, offset: usize, end: bool) -> usize {
        let i = self.chunks.partition_point(|(start, _)| {
            *start < offset || (!end && *start == offset)
        });
        self.chunks.get(i.saturating_sub(1)).map_or(0, |(start, range)| {
            range.start + offset.saturating_sub(*start).min(range.len())
        })
    }

    pub fn original(&self, span: Span) -> Span {
        let start = self.at(span.start as usize, false);
        let end = self.at(span.end as usize, true);
        Span::new(start, end.max(start))
    }

    fn trim_to_header(&mut self) -> bool {
        let Some(header) = header_offset(&self.text) else { return false };
        let first = self.chunks.partition_point(|(offset, _)| *offset <= header) - 1;
        self.chunks.drain(..first);
        let (offset, range) = &mut self.chunks[0];
        range.start += (header - *offset).min(range.len());
        *offset = header;
        for (offset, _) in &mut self.chunks {
            *offset -= header;
        }
        self.text.drain(..header);
        true
    }
}

pub(crate) fn header_offset(text: &str) -> Option<usize> {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        if trimmed.strip_prefix("@meow").or_else(|| trimmed.strip_prefix("＠meow")).is_some_and(|tail| {
            tail.is_empty() || tail.starts_with(char::is_whitespace)
        }) {
            return Some(offset + line.len() - trimmed.len());
        }
        offset += line.len();
    }
    None
}

const MPT3_PREFIX: &str = "MPT3-";
const MPT2_PREFIX: &str = "MPT2-";
const MPT3_MAX_BODY: usize = 180 * 1024;
const MPT2_MAX_BODY: usize = meowpuut_skin::ugc_package::MAX_SHARE_CODE_LEN;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShareKind {
    Mpt2,
    Mpt3,
}

pub(crate) struct ShareCode {
    pub kind: ShareKind,
    pub body: String,
    pub span: Span,
    pub over_limit: bool,
}

pub(crate) enum Extracted {
    ShareCode(ShareCode),
    Script {
        source: Source,
        candidates: usize,
        extracted: bool,
        meow_tagged: bool,
    },
}

fn is_meow_fence(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|tag| tag.eq_ignore_ascii_case("meow"))
}

fn find_share_code(raw: &str) -> Option<ShareCode> {
    let (kind, prefix, max_len, start) = raw
        .find(MPT3_PREFIX)
        .map(|pos| (ShareKind::Mpt3, MPT3_PREFIX, MPT3_MAX_BODY, pos))
        .or_else(|| {
            raw.find(MPT2_PREFIX)
                .map(|pos| (ShareKind::Mpt2, MPT2_PREFIX, MPT2_MAX_BODY, pos))
        })?;
    let body_start = start + prefix.len();
    let after = &raw[body_start..];
    let mut body = String::new();
    let mut end = body_start;
    let mut over_limit = false;
    for (rel, ch) in after.char_indices() {
        if ch.is_ascii_whitespace() {
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            if body.len() >= max_len {
                over_limit = true;
                break;
            }
            body.push(ch);
            end = body_start + rel + ch.len_utf8();
        } else {
            break;
        }
    }
    Some(ShareCode {
        kind,
        body,
        span: Span::new(start, end),
        over_limit,
    })
}

/// Extracts input according to `AI_PROMPTS.md` §9.1:
/// `MPT3-` / `MPT2-` share codes → `meow`-tagged fenced block (last if multiple)
/// → last fenced block with a header → unfenced standalone script fallback.
pub(crate) fn extract(raw: &str) -> Extracted {
    if let Some(share) = find_share_code(raw) {
        return Extracted::ShareCode(share);
    }
    let (source, candidates, extracted, meow_tagged) = extract_script(raw);
    Extracted::Script { source, candidates, extracted, meow_tagged }
}

pub(crate) fn extract_script(raw: &str) -> (Source, usize, bool, bool) {
    let mut block: Option<(bool, Source)> = None;
    let mut last_meow: Option<Source> = None;
    let mut last_any: Option<Source> = None;
    let mut count = 0usize;
    for (event, range) in Parser::new(raw).into_offset_iter() {
        match event {
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => {
                block = Some((is_meow_fence(&info), Source::default()));
            }
            Event::Text(text) => {
                if let Some((_, body)) = &mut block {
                    body.push(&text, range);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some((is_meow, mut body)) = block.take() {
                    if body.trim_to_header() {
                        count += 1;
                        if is_meow {
                            last_meow = Some(body);
                        } else {
                            last_any = Some(body);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(selected) = last_meow {
        return (selected, count, true, true);
    }
    if let Some(selected) = last_any {
        return (selected, count, true, false);
    }
    let mut source = Source::default();
    let header = header_offset(raw).unwrap_or(0);
    source.push(&raw[header..], header..raw.len());
    let preamble = raw[..header].trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    (source, 0, !preamble.is_empty(), false)
}
