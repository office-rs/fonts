//! The `ShapedText` cluster stream — the Parley boundary for the layout
//! line breaker (layout redesign spec 2026-12-18 §7.1, phase 3a).
//!
//! `shape_line` shapes one paragraph's text and hands back an owned,
//! Parley-free description of it: runs (font, size, metrics) each carrying
//! its clusters in logical order — per-cluster advance, break flags and
//! cluster-relative glyphs. `rword-layout` breaks lines over this stream
//! without ever touching a Parley type; swapping the shaping stack (spec
//! §3.1 option C) then changes this crate only.

use crate::font_loader::FontSpec;
use crate::glyph::Glyph;
use crate::glyph::GlyphFont;
use crate::text_shaper::{RunStyleInfo, TextShaper};

/// Vertical metrics of one shaped run, in layout px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunMetrics {
    /// Typographic ascent (positive, above the baseline).
    pub ascender: f32,
    /// Typographic descent (negative, below the baseline — Parley's
    /// convention kept).
    pub descender: f32,
    /// Baseline distance from the top of the run box (the run's ascent).
    pub baseline: f32,
    /// The run's line height as Parley computed it (style-resolved).
    pub line_height: f32,
    /// Total advance of the run's text.
    pub advance: f32,
}

/// Whether a run is upright or slanted (from the resolved font attributes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyle {
    Normal,
    Italic,
}

/// One shaped cluster: exactly one source character with its glyphs and
/// the flags the breaker and fragment builder read.
#[derive(Clone, Debug)]
pub struct ShapedCluster {
    /// Byte range of the cluster's character in the shaped text.
    pub text_range: std::ops::Range<usize>,
    /// Advance of the cluster.
    pub advance: f32,
    /// The character is a space or no-break space.
    pub is_space_or_nbsp: bool,
    /// The cluster starts a ligature (carries all the ligature's glyphs).
    pub is_ligature_start: bool,
    /// The cluster is a ligature component (advance only, no glyphs).
    pub is_ligature_continuation: bool,
    /// Parley's word-boundary analysis marked this cluster (word or line
    /// boundary — a coarse signal; [`ShapedText::is_break_before`] is the
    /// breaker's authority).
    pub is_word_boundary: bool,
    /// Parley ended a wrapped line on this cluster (never true at the
    /// `f32::MAX` width `shape_line` uses — see [`BreakOpportunities`]).
    pub is_soft_line_break: bool,
    /// The character is a hard break (`\n` / `\r` / U+2028 / U+2029).
    pub is_hard_line_break: bool,
    /// The cluster belongs to an RTL run.
    pub is_rtl: bool,
    /// Glyphs positioned relative to the cluster start (first glyph at
    /// 0.0, y baseline-relative). Ligature components have none.
    pub glyphs: Vec<Glyph>,
    /// Parley's resolved style index (constant within a shaping run;
    /// fragment extraction segments a run's clusters by it — underline
    /// changes split fragments without splitting the run).
    pub style_index: u32,
    /// The cluster's source character, when one can be read from the text.
    pub source_char: Option<char>,
    /// Vertical behavior (phase 6b): `Some` under vertical shaping —
    /// [`crate::vertical::shape_line_vertical`]; `None` keeps the
    /// horizontal meaning of every other field.
    pub vertical: Option<crate::vertical::VerticalInfo>,
}

/// One shaped run: a style/font-homogeneous stretch of text, line-scoped.
/// A run spanning a hard break appears once per line portion (Parley's
/// line-scoped run views, as today's fragment extraction consumes them).
#[derive(Clone, Debug)]
pub struct ShapedRun {
    /// Font the run shaped with (bitmap-strike tables stripped).
    pub font: GlyphFont,
    /// Font size in px.
    pub font_size: f32,
    /// Upright or slanted.
    pub font_style: FontStyle,
    /// The selected face could not satisfy the requested weight — the
    /// renderer must embolden synthetically (faux bold).
    pub synthetic_bold: bool,
    /// Vertical metrics of the run.
    pub metrics: RunMetrics,
    /// Byte range of the run's text (line-scoped).
    pub text_range: std::ops::Range<usize>,
    /// The run is right-to-left.
    pub is_rtl: bool,
    /// Clusters in logical order.
    pub clusters: Vec<ShapedCluster>,
}

/// Where break opportunities come from.
///
/// `shape_line` breaks at `f32::MAX`, so Parley never wraps: its
/// `is_soft_line_break` flag is all-false there (it marks line ENDS, and
/// only after a real wrap). Every shaped text therefore falls back to the
/// `unicode-linebreak` opportunity set — the same UAX #14 rules Parley's
/// segmenter implements (spec §7.1: the two paths must agree).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakOpportunities {
    /// At least one cluster carries Parley's `is_soft_line_break` —
    /// cluster flags are the opportunity set.
    Populated,
    /// No cluster flag available; [`ShapedText::is_break_before`] consults
    /// the `unicode-linebreak` set precomputed at shape time.
    Fallback,
}

/// A fully shaped, unbroken-by-width line of text as an owned cluster
/// stream.
#[derive(Clone, Debug)]
pub struct ShapedText {
    /// Runs in logical text order, clusters logical within each run.
    pub runs: Vec<ShapedRun>,
    /// Byte length of the shaped text.
    pub text_len: usize,
    /// The paragraph's base direction is RTL.
    pub base_is_rtl: bool,
    /// Sum of all cluster advances in logical order.
    pub advance: f32,
    /// Parley's line height for the first shaped line (0.0 for empty text).
    pub line_height: f32,
    /// See [`BreakOpportunities`].
    pub break_opportunities: BreakOpportunities,
    /// Sorted byte offsets a break may occur BEFORE (fallback set;
    /// empty under [`BreakOpportunities::Populated`]).
    fallback_breaks: Vec<usize>,
}

impl ShapedText {
    /// The `(run, cluster)` indices of the cluster holding `byte`.
    pub fn cluster_at(&self, byte: usize) -> Option<(usize, usize)> {
        for (run_i, run) in self.runs.iter().enumerate() {
            for (cluster_i, cluster) in run.clusters.iter().enumerate() {
                if cluster.text_range.start <= byte && byte < cluster.text_range.end {
                    return Some((run_i, cluster_i));
                }
            }
        }
        None
    }

    /// Sum of the advances of all clusters preceding `(run, cluster)` in
    /// logical order.
    pub fn advance_before(&self, run: usize, cluster: usize) -> f32 {
        let mut acc = 0.0;
        for (run_i, r) in self.runs.iter().enumerate() {
            if run_i == run {
                for c in r.clusters.iter().take(cluster) {
                    acc += c.advance;
                }
                break;
            }
            for c in &r.clusters {
                acc += c.advance;
            }
        }
        acc
    }

    /// Whether a wrapped line may END immediately before the cluster
    /// `(run, cluster)` — i.e. the cluster may start a new line.
    pub fn is_break_before(&self, run: usize, cluster: usize) -> bool {
        match self.break_opportunities {
            BreakOpportunities::Populated => {
                // The opportunity lives on the PREVIOUS cluster in logical
                // order — across the run boundary when the cluster opens
                // its run (runs with no clusters are skipped by
                // `shape_line`).
                if run >= self.runs.len() {
                    return false;
                }
                let (prev_run, prev_cluster) = if cluster == 0 {
                    if run == 0 {
                        return false;
                    }
                    (run - 1, self.runs[run - 1].clusters.len().saturating_sub(1))
                } else {
                    (run, cluster - 1)
                };
                self.runs[prev_run]
                    .clusters
                    .get(prev_cluster)
                    .is_some_and(|c| c.is_soft_line_break)
            }
            BreakOpportunities::Fallback => self
                .runs
                .get(run)
                .and_then(|r| r.clusters.get(cluster))
                .is_some_and(|c| self.fallback_contains(c.text_range.start)),
        }
    }

    /// [`ShapedText::is_break_before`] by byte offset (test ergonomics).
    pub fn is_break_before_at(&self, byte: usize) -> bool {
        self.cluster_at(byte)
            .is_some_and(|(run, cluster)| self.is_break_before(run, cluster))
    }

    /// Whether a hard break (mandatory line end) sits at the cluster
    /// `(run, cluster)` — the cluster IS the newline character, and the
    /// line ends before it.
    pub fn is_mandatory_break_before(&self, run: usize, cluster: usize) -> bool {
        self.runs
            .get(run)
            .and_then(|r| r.clusters.get(cluster))
            .is_some_and(|c| c.is_hard_line_break)
    }

    fn fallback_contains(&self, byte: usize) -> bool {
        self.fallback_breaks.binary_search(&byte).is_ok()
    }
}

/// Shape one unbroken line: the style/run construction of
/// `TextShaper::shape_text_with_styles`, built at `f32::MAX` width so the
/// result is a single line (hard `\n` breaks still split it — their
/// portions concatenate into the cluster stream).
///
/// `styles` are per-run style overrides (byte ranges), `split_ranges` the
/// SDT sentinel ranges that force glyph-run splits (see
/// `TextShaper::shape_text_with_styles`).
///
/// The existing `shape_text*` API stays for preedit / label / text-block;
/// this entry point serves the paragraph breaker.
/// The style/run construction of `TextShaper::shape_text_with_styles`,
/// built into a Parley layout broken at `width`. `shape_line` passes
/// `f32::MAX`; the test-support oracle passes real widths.
pub(crate) fn built_layout(
    shaper: &mut TextShaper,
    text: &str,
    font_spec: &FontSpec,
    styles: &[RunStyleInfo],
    split_ranges: &[std::ops::Range<usize>],
    extra_features: &[(parley::setting::Tag, u16)],
    width: f32,
) -> parley::Layout<[u8; 4]> {
    let shaped = if styles.is_empty() && split_ranges.is_empty() {
        shaper.shape_text_and_features(text, width, font_spec, extra_features)
    } else {
        shaper.shape_text_with_styles_and_features(
            text, width, font_spec, styles, split_ranges, extra_features,
        )
    };
    shaped.layout
}

pub fn shape_line(
    shaper: &mut TextShaper,
    text: &str,
    font_spec: &FontSpec,
    styles: &[RunStyleInfo],
    split_ranges: &[std::ops::Range<usize>],
) -> ShapedText {
    shape_line_with_features(shaper, text, font_spec, styles, split_ranges, &[])
}

/// [`shape_line`] with extra shaping features appended after the default
/// `liga=0` (phase 6b: `vert`/`vrt2` — see `crate::vertical`).
pub(crate) fn shape_line_with_features(
    shaper: &mut TextShaper,
    text: &str,
    font_spec: &FontSpec,
    styles: &[RunStyleInfo],
    split_ranges: &[std::ops::Range<usize>],
    extra_features: &[(parley::setting::Tag, u16)],
) -> ShapedText {
    let layout = built_layout(
        shaper,
        text,
        font_spec,
        styles,
        split_ranges,
        extra_features,
        f32::MAX,
    );

    // Runs are Parley's line-scoped run views (the same views today's
    // fragment extraction consumes). Sort each line's views by text start —
    // line items are visual order, the cluster stream must be logical — and
    // concatenate across lines.
    let mut runs: Vec<(usize, parley::Run<'_, [u8; 4]>)> = Vec::new();
    for line in layout.lines() {
        let mut line_runs: Vec<parley::Run<'_, [u8; 4]>> = line.runs().collect();
        line_runs.sort_by_key(|run| run.text_range().start);
        for run in line_runs {
            let start = run.text_range().start;
            runs.push((start, run));
        }
    }

    let mut out_runs = Vec::with_capacity(runs.len());
    let mut any_soft_break = false;
    let mut total_advance = 0.0f32;
    for (_, run) in &runs {
        // Skip run views with no clusters: the committed empty run of a
        // trailing empty line (a text ending in a hard break shapes two
        // lines, the second one empty) contributes nothing, and keeping it
        // would hide the real last cluster from `runs.last()`.
        if run.cluster_range().is_empty() {
            continue;
        }
        let font = run.font();
        let rm = run.metrics();
        // Style index per cluster: read off the cluster's first glyph.
        // Glyph-less clusters (ligature components, stripped newlines) keep
        // the previous cluster's index — they always follow their
        // glyph-carrying neighbour inside one shaping run, which a single
        // resolved style serves.
        let mut prev_style_index = 0u32;
        let clusters = run
            .clusters()
            .map(|c| {
                if c.is_soft_line_break() {
                    any_soft_break = true;
                }
                total_advance += c.advance();
                let style_index = match c.glyphs().next() {
                    Some(g) => {
                        prev_style_index = g.style_index() as u32;
                        prev_style_index
                    }
                    None => prev_style_index,
                };
                ShapedCluster {
                    text_range: c.text_range(),
                    advance: c.advance(),
                    is_space_or_nbsp: c.is_space_or_nbsp(),
                    is_ligature_start: c.is_ligature_start(),
                    is_ligature_continuation: c.is_ligature_continuation(),
                    is_word_boundary: c.is_word_boundary(),
                    is_soft_line_break: c.is_soft_line_break(),
                    is_hard_line_break: c.is_hard_line_break(),
                    is_rtl: c.is_rtl(),
                    glyphs: cluster_relative_glyphs(&c),
                    style_index,
                    source_char: text[c.text_range().start..].chars().next(),
                    vertical: None,
                }
            })
            .collect();
        out_runs.push(ShapedRun {
            font: GlyphFont {
                // Strip bitmap strikes exactly as fragment extraction does
                // (Vello 0.8 renders degenerate ppem strikes as 0-area
                // images otherwise).
                data: crate::font_strip_bitmaps::strip_bitmap_strike_tables(
                    font.data.as_ref(),
                ),
                index: font.index,
            },
            font_size: run.font_size(),
            font_style: match run.font_attrs().style {
                parley::FontStyle::Italic => FontStyle::Italic,
                _ => FontStyle::Normal,
            },
            synthetic_bold: run.synthesis().embolden(),
            metrics: RunMetrics {
                ascender: rm.ascent,
                descender: rm.descent,
                baseline: rm.ascent,
                line_height: rm.line_height,
                advance: run.advance(),
            },
            text_range: run.text_range(),
            is_rtl: run.is_rtl(),
            clusters,
        });
    }

    let fallback_breaks = if any_soft_break {
        Vec::new()
    } else {
        // No Parley soft-break flags at f32::MAX width (they mark line
        // ENDS after a wrap) — precompute the unicode-linebreak set: the
        // byte offsets a break may occur BEFORE (Allowed and Mandatory;
        // the end-of-text entry addresses no cluster and is harmless).
        unicode_linebreak::linebreaks(text)
            .map(|(offset, _)| offset)
            .collect()
    };

    let first_line_height = layout
        .lines()
        .next()
        .map(|line| line.metrics().line_height)
        .unwrap_or(0.0);
    ShapedText {
        runs: out_runs,
        text_len: text.len(),
        base_is_rtl: layout.is_rtl(),
        advance: total_advance,
        line_height: first_line_height,
        break_opportunities: if any_soft_break {
            BreakOpportunities::Populated
        } else {
            BreakOpportunities::Fallback
        },
        fallback_breaks,
    }
}

/// The cluster's glyphs with x made cluster-relative: HarfRust glyph
/// offsets are relative to each glyph's own pen position, so the pen
/// accumulates the preceding glyph advances within the cluster; the whole
/// sequence then shifts so the FIRST glyph sits at 0.0 (the cluster moves
/// as a unit when re-broken onto another line). y stays baseline-relative.
fn cluster_relative_glyphs(cluster: &parley::Cluster<'_, [u8; 4]>) -> Vec<Glyph> {
    let mut out = Vec::new();
    let mut pen = 0.0f32;
    let mut first_x: Option<f32> = None;
    for g in cluster.glyphs() {
        let x = pen + g.x;
        pen += g.advance;
        let x = match first_x {
            None => {
                first_x = Some(x);
                0.0
            }
            Some(fx) => x - fx,
        };
        out.push(Glyph {
            id: g.id,
            x,
            y: g.y,
            advance: g.advance,
        });
    }
    out
}
