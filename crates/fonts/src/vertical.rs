//! Vertical text shaping (layout redesign phase 6b, fonts plan Task 0):
//! the cluster stream for `tbRl` sections. Parley 0.8 has no vertical
//! writing mode, so a vertical line is shaped HORIZONTALLY with the
//! `vert`/`vrt2` GSUB features switched on, and every cluster is tagged
//! with its vertical behavior — [`VerticalClass::Upright`] (CJK: drawn
//! unrotated, advancing by the font's vertical metrics) or
//! [`VerticalClass::Rotated`] (everything else: the sink rotates it 90°
//! clockwise, advancing by its horizontal advance). The line's "advance"
//! axis becomes the column axis; the layout breaker consumes the stream
//! unchanged.
//!
//! # Spike decisions (plan Task 0 Step 1, verified 2026-12-23)
//!
//! - **(a) Parley 0.8 applies font features.** `LayoutBuilder` accepts
//!   `StyleProperty::FontFeatures` (the crate already pushes `liga=0` on
//!   every shape) and forwards them to harfrust shaping
//!   (`parley/src/shape/mod.rs` builds `harfrust::Feature`s from the
//!   resolved list). `vert`=1 and `vrt2`=1 are pushed as defaults for the
//!   WHOLE line — vertical paragraphs have no horizontal runs — and
//!   empirically substitute CJK punctuation (`vert_feature_substitutes_
//!   punctuation`). Recorded in `crates/fonts/AGENTS.md` per plan ★.
//! - **(b) swash 0.2.11 exposes the vertical metrics.**
//!   `FontRef::glyph_metrics(&[]).scale(size)` gives `advance_height(gid)`
//!   (vmtx, VVAR-aware) and `vertical_origin(gid)` (VORG, else
//!   tsb+ymax); real-vmtx detection is `FontRef::metrics(&[])
//!   .has_vertical_metrics` (vhea present). Noto Sans CJK SC carries
//!   GSUB `vert`, VORG and vmtx/vhea.
//! - **(c) Fallback chain.** A font without vhea/vmtx gets a 1-em upright
//!   advance (NOT swash's synthesized ascent+descent, which would stretch
//!   the column) and swash's synthesized vertical origin; a font without
//!   `vert` coverage substitutes nothing — its upright glyphs draw in
//!   their horizontal forms.
//!
//! # Classification (★ WPS 对拍 pending)
//!
//! [`classify_vertical`] is by SCRIPT, not by font. Upright: Han (all
//! planes), Kana, Hangul, Bopomofo, CJK Symbols & Punctuation, Fullwidth
//! and Halfwidth forms, CJK compatibility forms, the vertical
//! presentation forms, and the general-punctuation subset CJK fonts
//! vertically substitute (dashes U+2013–2015, curly quotes
//! U+2018–201D, dots U+2025–2026 — UTR #50 marks them R(otate), but the
//! `vert` alternates exist and riding them is what Word does with CJK
//! fonts; a font without the alternates degrades to its horizontal
//! glyph). Rotated: Latin, digits, ASCII punctuation, every other
//! script. The ambiguous characters (`〜`, `…`, `—`, halfwidth kana) are
//! on the phase 6b 对拍 list.

use crate::font_loader::FontSpec;
use crate::shaped_text::ShapedText;
use crate::text_shaper::{RunStyleInfo, TextShaper};

/// Whether a shaped cluster draws upright in a vertical column or is
/// rotated 90° clockwise by the sink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalClass {
    /// CJK scripts and CJK punctuation: drawn unrotated, advancing by the
    /// font's vertical metrics.
    Upright,
    /// Latin, digits and other horizontal-only scripts: the sink rotates
    /// the run 90° clockwise; the column advance is the horizontal one.
    Rotated,
}

/// The vertical behavior of one shaped cluster.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VerticalInfo {
    /// Upright or rotated.
    pub class: VerticalClass,
    /// The cluster's advance along the column: the font's vertical
    /// advance (vmtx, else 1 em) for upright clusters, the horizontal
    /// advance for rotated ones. Mirrors `ShapedCluster.advance` under
    /// vertical shaping.
    pub v_advance: f32,
    /// Distance from the cluster's column-cell top DOWN to the horizontal
    /// baseline that positions the glyph (swash `vertical_origin`;
    /// upright clusters only).
    pub v_origin: f32,
}

/// Classify a character for vertical typesetting — see the module docs.
pub fn classify_vertical(c: char) -> VerticalClass {
    match c {
        // CJK punctuation and symbols (、。〈〉《》「」〜…), CJK
        // compatibility squared forms.
        '\u{3000}'..='\u{303F}'
        // Hiragana, Katakana (incl. the long-vowel mark), Bopomofo,
        // Hangul compatibility jamo, Katakana phonetic extensions,
        // CJK compatibility (〆〆 squared words).
        | '\u{3040}'..='\u{33FF}'
        // CJK Extension A and the unified ideographs.
        | '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        // Hangul syllables (Word lays Hangul upright).
        | '\u{AC00}'..='\u{D7A3}'
        // Hangul jamo.
        | '\u{1100}'..='\u{11FF}'
        // CJK compatibility ideographs.
        | '\u{F900}'..='\u{FAFF}'
        // Vertical and CJK compatibility presentation forms (FE10–FE19
        // vertical forms, FE30–FE4F brackets/dots, FF00–FF9F fullwidth
        // AND halfwidth forms — halfwidth kana stays upright ★).
        | '\u{FE10}'..='\u{FE19}'
        | '\u{FE30}'..='\u{FE4F}'
        | '\u{FF00}'..='\u{FF9F}'
        // Ideographs beyond the BMP (Extensions B–F, compatibility).
        | '\u{20000}'..='\u{2FA1F}'
        // The general-punctuation subset CJK fonts vertically
        // substitute: dashes (– — ―), curly quotes (' ' " "), dots
        // (‥ …). UTR #50 marks them R(otate), but riding the `vert`
        // alternates is what Word does with CJK fonts; a font without
        // the alternates degrades to its horizontal glyph.
        | '\u{2013}'..='\u{2015}'
        | '\u{2018}'..='\u{201D}'
        | '\u{2025}'..='\u{2026}'
        => VerticalClass::Upright,
        // Latin, digits, ASCII punctuation, every other script: the
        // sink rotates the run 90° clockwise.
        _ => VerticalClass::Rotated,
    }
}

/// The GSUB features vertical shaping enables, on top of the default
/// `liga=0`: `vert` (vertical alternates) and `vrt2` (vertical
/// alternates using only the full form — applied after `vert` where the
/// font provides it).
const VERTICAL_FEATURES: [(parley::setting::Tag, u16); 2] = [
    (parley::setting::Tag::new(b"vert"), 1),
    (parley::setting::Tag::new(b"vrt2"), 1),
];

/// Shape one unbroken line for a vertical (`tbRl`) paragraph — the same
/// style/run construction and cluster stream as [`crate::shaped_text::
/// shape_line`], with the `vert`/`vrt2` features on for the whole line
/// and every cluster tagged with [`VerticalInfo`]; `cluster.advance`
/// carries the VERTICAL advance (see [`VerticalInfo::v_advance`]).
pub fn shape_line_vertical(
    shaper: &mut TextShaper,
    text: &str,
    font_spec: &FontSpec,
    styles: &[RunStyleInfo],
    split_ranges: &[std::ops::Range<usize>],
) -> ShapedText {
    let mut shaped = crate::shaped_text::shape_line_with_features(
        shaper,
        text,
        font_spec,
        styles,
        split_ranges,
        &VERTICAL_FEATURES,
    );
    apply_vertical_metrics(&mut shaped);
    shaped
}

/// Tag every cluster with its [`VerticalInfo`] and retarget
/// `cluster.advance` (and `ShapedText.advance`) to the column axis.
fn apply_vertical_metrics(shaped: &mut ShapedText) {
    let mut total = 0.0f32;
    for run in &mut shaped.runs {
        // The run's own font supplies the vertical metrics; a blob swash
        // cannot parse leaves the clusters on their horizontal advances.
        let font = swash::FontRef::from_index(run.font.data.as_ref(), run.font.index as usize);
        let has_vmtx = font
            .as_ref()
            .is_some_and(|f| f.metrics(&[]).has_vertical_metrics);
        let glyph_metrics = font.as_ref().map(|f| f.glyph_metrics(&[]).scale(run.font_size));
        for cluster in &mut run.clusters {
            let class = cluster
                .source_char
                .map(classify_vertical)
                .unwrap_or(VerticalClass::Rotated);
            let info = match (class, cluster.glyphs.first()) {
                (VerticalClass::Rotated, _) => VerticalInfo {
                    class,
                    v_advance: cluster.advance,
                    v_origin: 0.0,
                },
                (VerticalClass::Upright, None) => {
                    // Ligature continuation / stripped newline: no glyph,
                    // no advance of its own.
                    VerticalInfo { class, v_advance: 0.0, v_origin: 0.0 }
                }
                (VerticalClass::Upright, Some(glyph)) => {
                    // swash glyph ids are u16; our Glyph.id is u32.
                    let gid = u16::try_from(glyph.id).ok();
                    let (v_advance, v_origin) = match (&glyph_metrics, has_vmtx, gid) {
                        (Some(gm), true, Some(id)) => {
                            (gm.advance_height(id), gm.vertical_origin(id))
                        }
                        // No vmtx: 1-em cell; swash's synthesized origin
                        // (hhea ascent) still positions the baseline.
                        (Some(gm), false, Some(id)) => (run.font_size, gm.vertical_origin(id)),
                        _ => (run.font_size, 0.0),
                    };
                    VerticalInfo { class, v_advance, v_origin }
                }
            };
            if info.class == VerticalClass::Upright {
                cluster.advance = info.v_advance;
            }
            total += info.v_advance;
            cluster.vertical = Some(info);
        }
    }
    shaped.advance = total;
}
