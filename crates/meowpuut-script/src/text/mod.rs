//! Deterministic multi-line text layout, kinsoku line breaking, justification,
//! overflow truncation (`clip` / `ellipsis`), and glyph-to-byte span mapping
//! (`CANVAS.md` §8.10, `LANGUAGE.md` §16.4b `TEXT_BOX 0x4C`).
//!
//! Advance widths reuse [`crate::drawlist::char_em_width`] (`mkd_text_width`)
//! so `draw.textWidth`, `draw.textMetrics`, and `draw.textBox` produce exact,
//! cross-platform-identical line breaks and metrics.

use crate::drawlist::char_em_width;
use crate::limits::{TEXT_BOX_BYTES, TEXT_BOX_LINES, TEXT_BOX_SPANS};

/// Minimum / maximum font size in logical points for `draw.textBox` / `draw.textMetrics`.
pub const TEXT_BOX_SIZE_MIN: f32 = 8.0;
pub const TEXT_BOX_SIZE_MAX_CANVAS: f32 = 40.0;
pub const TEXT_BOX_SIZE_MAX_TEXT_HOST: f32 = 96.0;

/// Minimum / maximum `lineHeight` multiplier (`CANVAS.md` §8.10, `LANGUAGE.md` §16.4b #6).
pub const LINE_HEIGHT_MIN: f32 = 0.8;
pub const LINE_HEIGHT_MAX: f32 = 3.0;
pub const DEFAULT_TEXT_BOX_SIZE: f32 = 14.0;
pub const DEFAULT_LINE_HEIGHT: f32 = 1.25;

/// `overflow` mode of `TEXT_BOX 0x4C`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Overflow {
    Clip = 0,
    Ellipsis = 1,
}

impl Overflow {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Clip),
            1 => Some(Self::Ellipsis),
            _ => None,
        }
    }
}

/// Input style span using half-open glyph (Unicode scalar) indices (`CANVAS.md` §8.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputSpan {
    pub from: usize,
    pub to: usize,
    pub color: u32,
    pub weight: u8,
    /// `bit0 = italic`, `bit1 = underline`, `bit2 = strike`.
    pub style: u8,
}

/// Output style span with UTF-8 byte offsets into the laid-out string (`MDL1` `TEXT_BOX`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedSpan {
    pub start: u16,
    pub end: u16,
    pub color: u32,
    pub weight: u8,
    pub style: u8,
}

/// `draw.textMetrics` result: `(max_line_width, line_count, total_height)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextMetrics {
    pub max_line_width: f32,
    pub line_count: u32,
    pub total_height: f32,
}

/// Complete deterministic layout ready for `TEXT_BOX 0x4C` encoding.
#[derive(Clone, Debug, PartialEq)]
pub struct TextBoxLayout {
    pub utf8: String,
    pub line_starts: Vec<u16>,
    pub spans: Vec<ResolvedSpan>,
    pub metrics: TextMetrics,
    pub size: f32,
    pub line_h: f32,
}

/// Character advance width in logical points using the normative `mkd_text_width` table.
#[inline]
pub fn char_advance(ch: char, size: f32) -> f32 {
    if ch == '\n' {
        0.0
    } else {
        char_em_width(ch) * size
    }
}

/// Line-start prohibited characters (行頭禁則, `CANVAS.md` §8.10).
#[inline]
pub fn is_no_line_start(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。' | '、' | '；' | '：' | '！' | '？' | '）' | '」' | '』' | '》' | '〉' | '…'
    )
}

/// Line-end prohibited characters (行尾禁則, `CANVAS.md` §8.10).
#[inline]
pub fn is_no_line_end(ch: char) -> bool {
    matches!(ch, '（' | '「' | '『' | '《' | '〈')
}

/// CJK ideographs, kana, Bopomofo, Hangul, and CJK/fullwidth punctuation.
#[inline]
pub fn is_cjk_or_kana_or_hangul(ch: char) -> bool {
    matches!(
        ch,
        '\u{1100}'..='\u{11FF}'
            | '\u{3000}'..='\u{303F}'
            | '\u{3040}'..='\u{30FF}'
            | '\u{3100}'..='\u{312F}'
            | '\u{3130}'..='\u{318F}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF01}'..='\u{FF60}'
            | '\u{FF65}'..='\u{FF9F}'
            | '\u{20000}'..='\u{2FA1F}'
    )
}

/// Whether a line break is permitted between `prev` and `next` within a paragraph.
#[inline]
pub fn can_break_between(prev: char, next: char) -> bool {
    if prev == '\n' || next == '\n' {
        return true;
    }
    if next == ' ' {
        return false;
    }
    if is_no_line_start(next) || is_no_line_end(prev) {
        return false;
    }
    prev == ' '
        || prev == '-'
        || is_cjk_or_kana_or_hangul(prev)
        || is_cjk_or_kana_or_hangul(next)
}

/// Clamps `size` and `line_height_mult` to the normative bounds and returns `(size, line_h)`.
#[inline]
pub fn clamp_metrics_params(size: f32, line_height_mult: f32, max_size: f32) -> (f32, f32) {
    let hi = max_size.clamp(TEXT_BOX_SIZE_MIN, TEXT_BOX_SIZE_MAX_TEXT_HOST);
    let s = if size.is_finite() {
        size.clamp(TEXT_BOX_SIZE_MIN, hi)
    } else {
        DEFAULT_TEXT_BOX_SIZE.min(hi)
    };
    let mult = if line_height_mult.is_finite() {
        line_height_mult.clamp(LINE_HEIGHT_MIN, LINE_HEIGHT_MAX)
    } else {
        DEFAULT_LINE_HEIGHT
    };
    (s, s * mult)
}

/// Truncates `s` on a UTF-8 char boundary to at most `max_bytes`.
fn truncate_utf8(s: &str, max_bytes: usize) -> (&str, bool) {
    if s.len() <= max_bytes {
        return (s, false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (&s[..end], true)
}

/// Internal line record from raw breaking before overflow truncation.
#[derive(Clone, Copy, Debug)]
struct RawLine {
    start: usize,
    /// End byte offset excluding trailing `\n` (may include hanging trailing spaces).
    content_end: usize,
    /// Visible width excluding hanging trailing ASCII spaces.
    width: f32,
}

/// Breaks `text` into lines fitting within `max_width` (logical points).
fn break_lines(text: &str, max_width: f32, size: f32) -> Vec<RawLine> {
    if text.is_empty() {
        return Vec::new();
    }
    let w_limit = if max_width.is_finite() && max_width > 0.0 {
        max_width
    } else {
        0.0
    };
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let mut lines = Vec::new();
    let mut line_idx = 0usize;

    while line_idx < n {
        let line_start_byte = chars[line_idx].0;
        if chars[line_idx].1 == '\n' {
            lines.push(RawLine {
                start: line_start_byte,
                content_end: line_start_byte,
                width: 0.0,
            });
            line_idx += 1;
            if line_idx == n {
                // Trailing `\n` starts a final empty line.
                lines.push(RawLine {
                    start: text.len(),
                    content_end: text.len(),
                    width: 0.0,
                });
            }
            continue;
        }

        let mut i = line_idx;
        let mut total_w = 0.0f32;
        let mut visible_w = 0.0f32;
        // Last valid break opportunity: `(next_char_idx, visible_width_before_break)`.
        let mut last_break: Option<(usize, f32)> = None;

        while i < n {
            let ch = chars[i].1;
            if ch == '\n' {
                let end_byte = chars[i].0;
                lines.push(RawLine {
                    start: line_start_byte,
                    content_end: end_byte,
                    width: visible_w,
                });
                i += 1;
                if i == n {
                    lines.push(RawLine {
                        start: text.len(),
                        content_end: text.len(),
                        width: 0.0,
                    });
                }
                line_idx = i;
                break;
            }

            let adv = char_advance(ch, size);
            let next_total_w = total_w + adv;
            let next_visible_w = if ch == ' ' { visible_w } else { next_total_w };

            // Hanging spaces never trigger a wrap by themselves (`CANVAS.md` §8.10).
            if ch != ' ' && i > line_idx && next_visible_w > w_limit + 1e-4 {
                if let Some((brk_idx, brk_vis_w)) = last_break {
                    let end_byte = chars[brk_idx].0;
                    lines.push(RawLine {
                        start: line_start_byte,
                        content_end: end_byte,
                        width: brk_vis_w,
                    });
                    line_idx = brk_idx;
                } else {
                    // Single word wider than `w`: hard-break at glyph boundary.
                    let end_byte = chars[i].0;
                    lines.push(RawLine {
                        start: line_start_byte,
                        content_end: end_byte,
                        width: visible_w,
                    });
                    line_idx = i;
                }
                break;
            }

            total_w = next_total_w;
            visible_w = next_visible_w;

            if i + 1 < n && chars[i + 1].1 != '\n' && can_break_between(ch, chars[i + 1].1) {
                last_break = Some((i + 1, visible_w));
            }
            i += 1;

            if i == n {
                lines.push(RawLine {
                    start: line_start_byte,
                    content_end: text.len(),
                    width: visible_w,
                });
                line_idx = n;
                break;
            }
        }
    }

    lines
}

/// Visible width of a single line slice excluding hanging trailing ASCII spaces.
pub fn visible_line_width(line: &str, size: f32) -> f32 {
    let trimmed = line.trim_end_matches(' ');
    let mut w = 0.0f32;
    for ch in trimmed.chars() {
        w += char_advance(ch, size);
    }
    w
}

/// Deterministic `draw.textMetrics(t, w, opts)` (`CANVAS.md` §8.10).
///
/// Uses the exact same line breaker and clamping as [`layout_text_box`] so
/// `line_count` and `total_height` match `TEXT_BOX 0x4C` byte-for-byte.
pub fn measure_text(
    text: &str,
    max_width: f32,
    size: f32,
    line_height_mult: f32,
    max_size: f32,
) -> TextMetrics {
    if text.is_empty() {
        return TextMetrics { max_line_width: 0.0, line_count: 0, total_height: 0.0 };
    }
    let (s, line_h) = clamp_metrics_params(size, line_height_mult, max_size);
    let (capped, _) = truncate_utf8(text, TEXT_BOX_BYTES);
    let raw = break_lines(capped, max_width, s);
    let count = raw.len().min(TEXT_BOX_LINES);
    let mut widest = 0.0f32;
    for line in &raw[..count] {
        widest = widest.max(line.width);
    }
    TextMetrics {
        max_line_width: widest,
        line_count: count as u32,
        total_height: (count as f32) * line_h,
    }
}

/// Deterministic layout for `draw.textBox` -> `MDL1` `TEXT_BOX (0x4C)` (`CANVAS.md` §8.10, `LANGUAGE.md` §16.4b).
#[allow(clippy::too_many_arguments)]
pub fn layout_text_box(
    text: &str,
    max_width: f32,
    max_height: Option<f32>,
    size: f32,
    line_height_mult: f32,
    max_lines: usize,
    overflow: Overflow,
    spans: &[InputSpan],
    max_size: f32,
) -> TextBoxLayout {
    let (s, line_h) = clamp_metrics_params(size, line_height_mult, max_size);
    if text.is_empty() {
        return TextBoxLayout {
            utf8: String::new(),
            line_starts: Vec::new(),
            spans: Vec::new(),
            metrics: TextMetrics { max_line_width: 0.0, line_count: 0, total_height: 0.0 },
            size: s,
            line_h,
        };
    }

    let (capped, byte_truncated) = truncate_utf8(text, TEXT_BOX_BYTES);
    let raw = break_lines(capped, max_width, s);
    let mut line_cap = max_lines.clamp(1, TEXT_BOX_LINES);
    if let Some(h) = max_height {
        if h.is_finite() && h > 0.0 {
            let fit = (h / line_h).floor() as usize;
            line_cap = line_cap.min(fit.max(1));
        }
    }

    let overflowed = byte_truncated || raw.len() > line_cap;
    let kept_n = raw.len().min(line_cap);
    let kept = &raw[..kept_n];

    let mut line_starts: Vec<u16> = Vec::with_capacity(kept_n);
    for line in kept {
        line_starts.push(line.start as u16);
    }

    let (utf8, prefix_byte_len, last_line_w) = if !overflowed {
        let last_w = kept.last().map_or(0.0, |l| l.width);
        (capped.to_string(), capped.len(), last_w)
    } else {
        let last = kept[kept_n - 1];
        match overflow {
            Overflow::Clip => {
                let end = last.content_end;
                (capped[..end].to_string(), end, last.width)
            }
            Overflow::Ellipsis => {
                let ellipsis_w = char_advance('…', s);
                let ellipsis_bytes = '…'.len_utf8();
                let w_limit = if max_width.is_finite() && max_width > 0.0 {
                    max_width
                } else {
                    0.0
                };
                // Guard the extreme case where the last line starts within 3 bytes of TEXT_BOX_BYTES.
                let mut target_idx = kept_n - 1;
                while target_idx > 0 && kept[target_idx].start + ellipsis_bytes > TEXT_BOX_BYTES {
                    line_starts.pop();
                    target_idx -= 1;
                }
                let last = kept[target_idx];
                if last.start + ellipsis_bytes > TEXT_BOX_BYTES {
                    let end = last.content_end;
                    (capped[..end].to_string(), end, last.width)
                } else {
                    let last_slice = capped[last.start..last.content_end].trim_end_matches(' ');
                    let mut keep_end = last.start;
                    let mut acc_w = 0.0f32;
                    for (rel, ch) in last_slice.char_indices() {
                        let next_end = last.start + rel + ch.len_utf8();
                        let next_w = acc_w + char_advance(ch, s);
                        if next_end + ellipsis_bytes > TEXT_BOX_BYTES {
                            break;
                        }
                        if next_w + ellipsis_w > w_limit + 1e-4 {
                            break;
                        }
                        keep_end = next_end;
                        acc_w = next_w;
                    }
                    let mut out = String::with_capacity(keep_end + ellipsis_bytes);
                    out.push_str(&capped[..keep_end]);
                    out.push('…');
                    (out, keep_end, acc_w + ellipsis_w)
                }
            }
        }
    };

    let mut widest = 0.0f32;
    for (idx, line) in kept.iter().enumerate() {
        let w = if idx + 1 == kept_n { last_line_w } else { line.width };
        widest = widest.max(w);
    }

    let resolved_spans = resolve_spans(&capped[..prefix_byte_len], spans);

    TextBoxLayout {
        utf8,
        line_starts,
        spans: resolved_spans,
        metrics: TextMetrics {
            max_line_width: widest,
            line_count: kept_n as u32,
            total_height: (kept_n as f32) * line_h,
        },
        size: s,
        line_h,
    }
}

/// Converts glyph-index half-open spans `[from, to)` into UTF-8 byte-offset spans.
pub fn resolve_spans(prefix: &str, spans: &[InputSpan]) -> Vec<ResolvedSpan> {
    if spans.is_empty() || prefix.is_empty() {
        return Vec::new();
    }
    let mut char_offsets: Vec<usize> = prefix.char_indices().map(|(i, _)| i).collect();
    char_offsets.push(prefix.len());
    let char_count = char_offsets.len() - 1;

    let mut out = Vec::with_capacity(spans.len().min(TEXT_BOX_SPANS));
    for span in spans.iter().take(TEXT_BOX_SPANS) {
        if span.from >= span.to || span.from >= char_count {
            continue;
        }
        let start = char_offsets[span.from];
        let end = char_offsets[span.to.min(char_count)];
        if start < end {
            out.push(ResolvedSpan {
                start: start as u16,
                end: end as u16,
                color: span.color,
                weight: span.weight.min(3),
                style: span.style & 0x07,
            });
        }
    }
    out
}

/// Computes deterministic per-glyph x-offsets for a single justified line (`CANVAS.md` §8.10).
///
/// Only internal spaces and CJK/kana/Hangul character boundaries absorb slack;
/// the last line of a paragraph (`is_last_line == true`) aligns left with zero extra spacing.
pub fn justify_line_positions(line: &str, box_w: f32, size: f32, is_last_line: bool) -> Vec<f32> {
    let trimmed = line.trim_end_matches([' ', '\n']);
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let mut gap_after = vec![false; chars.len()];
    let mut gap_count = 0usize;
    if !is_last_line {
        for i in 0..chars.len() - 1 {
            let cur = chars[i];
            let next = chars[i + 1];
            if cur == ' '
                || (next != ' ' && (is_cjk_or_kana_or_hangul(cur) || is_cjk_or_kana_or_hangul(next)))
            {
                gap_after[i] = true;
                gap_count += 1;
            }
        }
    }
    let raw_w: f32 = chars.iter().map(|&ch| char_advance(ch, size)).sum();
    let slack = if !is_last_line && box_w.is_finite() {
        (box_w - raw_w).max(0.0)
    } else {
        0.0
    };
    let extra = if gap_count > 0 { slack / (gap_count as f32) } else { 0.0 };

    let mut xs = Vec::with_capacity(chars.len());
    let mut x = 0.0f32;
    for (i, &ch) in chars.iter().enumerate() {
        xs.push(x);
        x += char_advance(ch, size);
        if gap_after[i] {
            x += extra;
        }
    }
    xs
}
