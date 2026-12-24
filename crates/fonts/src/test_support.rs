//! Parley's own break points as a parity oracle (layout redesign phase 3a,
//! plan Task 2; spec §16.1 — the own breaker must reproduce Parley's
//! breakpoints exactly, and this is what "exactly" is measured against).
//!
//! Feature-gated `test-support`: never compiled into production builds.
//! `rword-layout`'s differential test (plan Task 6) sweeps the golden
//! corpus through [`oracle_break_points`] and demands the same `(end,
//! reason)` sequence from its own breaker.

use crate::font_loader::FontSpec;
use crate::shaped_text::built_layout;
use crate::text_shaper::{RunStyleInfo, TextShaper};

/// One Parley line break: where the line's CONTENT ends (byte offset,
/// excluding the trailing whitespace Parley hangs off the fit) and why the
/// line ended.
///
/// `break_reason` maps Parley's `BreakReason`: `0` wrapping
/// (`Regular`/`Emergency`), `1` explicit (`\n`), `2` paragraph end
/// (`None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParleyBreak {
    pub end: usize,
    pub break_reason: u8,
}

/// Break `text` at `width` through the shaping stack and report every
/// line's content end and break reason — the oracle the layout breaker's
/// differential sweep compares against. Same style/run construction as
/// [`crate::shaped_text::shape_line`].
pub fn oracle_break_points(
    shaper: &mut TextShaper,
    text: &str,
    font_spec: &FontSpec,
    styles: &[RunStyleInfo],
    split_ranges: &[std::ops::Range<usize>],
    width: f32,
) -> Vec<ParleyBreak> {
    let layout = built_layout(shaper, text, font_spec, styles, split_ranges, &[], width);
    let is_rtl = layout.is_rtl();
    layout
        .lines()
        .map(|line| {
            let break_reason = match line.break_reason() {
                parley::layout::BreakReason::Explicit => 1,
                parley::layout::BreakReason::None => 2,
                // Regular | Emergency
                _ => 0,
            };
            ParleyBreak {
                end: content_end(&line, is_rtl, text),
                break_reason,
            }
        })
        .collect()
}

/// The line's content end: `text_range().end` minus the trailing
/// whitespace Parley hangs off the fit — mirroring Parley's
/// `trailing_whitespace` computation exactly (only the trailing run's
/// whitespace clusters count, `take_while` from the run's trailing edge).
fn content_end(line: &parley::Line<'_, [u8; 4]>, is_rtl_layout: bool, text: &str) -> usize {
    let mut end = line.text_range().end;
    let runs: Vec<parley::Run<'_, [u8; 4]>> = line.runs().collect();
    if runs.is_empty() {
        return end;
    }
    // "Trailing" is the right edge for LTR, the left edge for RTL.
    let trailing_run = if is_rtl_layout { runs.first() } else { runs.last() };
    let Some(run) = trailing_run else {
        return end;
    };
    // Clusters is not DoubleEnded — collect and walk back.
    let clusters: Vec<parley::Cluster<'_, [u8; 4]>> = run.clusters().collect();
    for cluster in clusters.iter().rev() {
        let Some(ch) = text[cluster.text_range().clone()].chars().next() else {
            break;
        };
        if !is_parley_whitespace(ch) {
            break;
        }
        end -= cluster.text_range().len();
    }
    end
}

/// The shaping stack's VISUAL glyph stream for a shaped layout — id and
/// line-relative x per positioned glyph, in paint order. The oracle the
/// fragment placement must reproduce bit for bit (the pre-3a path painted
/// exactly this stream).
pub fn visual_glyphs(shaped: &crate::text_shaper::ShapedLayout) -> Vec<(u32, f32, f32)> {
    let mut out = Vec::new();
    for line in shaped.layout.lines() {
        for item in line.items() {
            if let parley::PositionedLayoutItem::GlyphRun(gr) = item {
                for g in gr.positioned_glyphs() {
                    out.push((g.id, g.x, g.y));
                }
            }
        }
    }
    out
}

/// Parley's `Whitespace::None` complement: exactly the characters its
/// `to_whitespace` classifies as space / tab / newline / no-break space
/// (NOT every Unicode `White_Space` char — U+3000 etc. are `None` there).
fn is_parley_whitespace(ch: char) -> bool {
    matches!(
        ch,
        ' ' | '\t' | '\n' | '\r' | '\u{2028}' | '\u{2029}' | '\u{00A0}'
    )
}
