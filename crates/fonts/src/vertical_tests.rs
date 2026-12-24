//! Vertical shaping tests (layout redesign phase 6b, fonts plan Task 0):
//! the `vert` GSUB substitution, the upright/rotated cluster
//! classification and the vertical advances the layout breaker's column
//! mode consumes.
//!
//! Fonts load from the repo's `sources/` — the full Noto Sans CJK SC
//! (vmtx + VORG + GSUB `vert`) and Noto Sans (no vertical metrics — the
//! 1-em fallback path). No machine fonts involved.

use crate::font_loader::{FontLoader, FontSpec};
use crate::shaped_text::shape_line;
use crate::vertical::{classify_vertical, shape_line_vertical, VerticalClass};
use crate::text_shaper::TextShaper;
use std::sync::OnceLock;

/// Path helper: cargo runs package tests with the package dir as CWD.
fn cjk_font() -> &'static [u8] {
    static FONT: OnceLock<Vec<u8>> = OnceLock::new();
    FONT.get_or_init(|| {
        std::fs::read("../../sources/NotoSansCJKsc-Regular.otf")
            .expect("Noto Sans CJK SC readable from sources/")
    })
}

fn latin_font() -> &'static [u8] {
    static FONT: OnceLock<Vec<u8>> = OnceLock::new();
    FONT.get_or_init(|| {
        std::fs::read("../../sources/NotoSans-Regular.ttf").expect("Noto Sans readable from sources/")
    })
}

fn shaper_with(fonts: &[&[u8]]) -> TextShaper {
    let mut loader = FontLoader::new();
    for data in fonts {
        assert!(loader.register_font_data(data.to_vec()), "font registered");
    }
    TextShaper::new(loader)
}

fn cjk_shaper() -> TextShaper {
    shaper_with(&[cjk_font()])
}

fn all_clusters(
    shaped: &crate::shaped_text::ShapedText,
) -> Vec<&crate::shaped_text::ShapedCluster> {
    shaped
        .runs
        .iter()
        .flat_map(|run| run.clusters.iter())
        .collect()
}

/// The `vert` GSUB feature substitutes CJK punctuation with its vertical
/// form: the ideographic comma's glyph id under vertical shaping differs
/// from the horizontal shape (U+3001 → the `.vert` alternate).
#[test]
fn vert_feature_substitutes_punctuation() {
    let mut shaper = cjk_shaper();
    let font_spec = FontSpec::new("Noto Sans CJK SC", 400, false).with_size(16.0);
    let horizontal = shape_line(&mut shaper, "、", &font_spec, &[], &[]);
    let vertical = shape_line_vertical(&mut shaper, "、", &font_spec, &[], &[]);

    let h = all_clusters(&horizontal)[0]
        .glyphs
        .first()
        .map(|g| g.id)
        .expect("horizontal comma has a glyph");
    let v = all_clusters(&vertical)[0]
        .glyphs
        .first()
        .map(|g| g.id)
        .expect("vertical comma has a glyph");
    assert_ne!(h, v, "vert GSUB must substitute the ideographic comma");
}

/// Classification is by script, not by font: "中文ABC中文、" classifies
/// upright, upright, rotated, rotated, rotated, upright, upright, upright.
#[test]
fn latin_rotates_cjk_upright_punctuation_vertical() {
    let mut shaper = cjk_shaper();
    let font_spec = FontSpec::new("Noto Sans CJK SC", 400, false).with_size(16.0);
    let shaped = shape_line_vertical(&mut shaper, "中文ABC中文、", &font_spec, &[], &[]);

    let classes: Vec<VerticalClass> = all_clusters(&shaped)
        .iter()
        .map(|c| c.vertical.expect("vertical shaping tags every cluster").class)
        .collect();
    let expected = [
        VerticalClass::Upright,
        VerticalClass::Upright,
        VerticalClass::Rotated,
        VerticalClass::Rotated,
        VerticalClass::Rotated,
        VerticalClass::Upright,
        VerticalClass::Upright,
        VerticalClass::Upright,
    ];
    assert_eq!(classes, expected, "中文ABC中文、 → [U,U,R,R,R,U,U,U]");
}

/// A fullwidth Latin letter (Ａ) is upright in vertical text (Word
/// behavior) — it rides the east-asia classification, not the Latin one.
#[test]
fn fullwidth_latin_is_upright() {
    assert_eq!(classify_vertical('Ａ'), VerticalClass::Upright);
    assert_eq!(classify_vertical('９'), VerticalClass::Upright);
}

/// An upright cluster's advance is the font's vertical advance — for Noto
/// Sans CJK SC (vmtx, hanzi advance 1000/1000 units) exactly 1 em. The
/// breaker consumes cluster.advance, which mirrors VerticalInfo.v_advance.
#[test]
fn upright_advance_is_one_em() {
    let mut shaper = cjk_shaper();
    let font_spec = FontSpec::new("Noto Sans CJK SC", 400, false).with_size(16.0);
    let shaped = shape_line_vertical(&mut shaper, "中", &font_spec, &[], &[]);
    let cluster = all_clusters(&shaped)[0];
    let info = cluster.vertical.as_ref().expect("vertical info");
    assert_eq!(info.class, VerticalClass::Upright);
    assert!(
        (info.v_advance - 16.0).abs() < 0.01,
        "vmtx advance of 中 at 16px = 1 em, got {}",
        info.v_advance
    );
    assert!(
        (cluster.advance - info.v_advance).abs() < 0.01,
        "cluster.advance carries the vertical advance ({} vs {})",
        cluster.advance,
        info.v_advance
    );
}

/// A rotated cluster keeps the horizontal advance as its column-axis
/// advance — the rotated glyph's footprint down the column is what the
/// horizontal line measured.
#[test]
fn rotated_advance_is_the_horizontal_advance() {
    let mut shaper = cjk_shaper();
    let font_spec = FontSpec::new("Noto Sans CJK SC", 400, false).with_size(16.0);
    let horizontal = shape_line(&mut shaper, "ab", &font_spec, &[], &[]);
    let vertical = shape_line_vertical(&mut shaper, "ab", &font_spec, &[], &[]);

    let h: Vec<f32> = all_clusters(&horizontal).iter().map(|c| c.advance).collect();
    let v: Vec<&crate::shaped_text::ShapedCluster> = all_clusters(&vertical);
    assert_eq!(v.len(), 2, "one cluster per Latin char");
    for (i, cluster) in v.iter().enumerate() {
        let info = cluster.vertical.as_ref().expect("vertical info");
        assert_eq!(info.class, VerticalClass::Rotated);
        assert!(
            (info.v_advance - h[i]).abs() < 0.01,
            "rotated advance {} = horizontal advance {}",
            info.v_advance,
            h[i]
        );
    }
}

/// The upright glyph's vertical origin comes from the font (VORG): the
/// baseline sits in the lower portion of the 1-em cell so the glyph ink is
/// centered in it (Noto CJK VORG ≈ 0.88 em for hanzi).
#[test]
fn v_origin_comes_from_the_font() {
    let mut shaper = cjk_shaper();
    let font_spec = FontSpec::new("Noto Sans CJK SC", 400, false).with_size(16.0);
    let shaped = shape_line_vertical(&mut shaper, "中", &font_spec, &[], &[]);
    let info = all_clusters(&shaped)[0]
        .vertical
        .as_ref()
        .expect("vertical info");
    assert!(
        info.v_origin > 0.5 * 16.0 && info.v_origin < 16.0,
        "VORG places the baseline in the lower half of the em cell, got {}",
        info.v_origin
    );
    // Noto CJK's VORG for hanzi is 880/1000 em.
    assert!(
        (info.v_origin - 16.0 * 0.88).abs() < 0.5,
        "VORG ≈ 0.88 em, got {}",
        info.v_origin
    );
}

/// Digits rotate as a unit: one shaping run, every cluster rotated (the
/// sink rotates the whole run — never per digit).
#[test]
fn digits_rotate_as_a_unit() {
    let mut shaper = cjk_shaper();
    let font_spec = FontSpec::new("Noto Sans CJK SC", 400, false).with_size(16.0);
    let shaped = shape_line_vertical(&mut shaper, "123", &font_spec, &[], &[]);
    assert_eq!(shaped.runs.len(), 1, "digits shape as one run");
    for cluster in &shaped.runs[0].clusters {
        let info = cluster.vertical.as_ref().expect("vertical info");
        assert_eq!(info.class, VerticalClass::Rotated);
    }
}

/// A font without vertical metrics falls back to a 1-em upright advance:
/// Noto Sans has no vhea/vmtx; its curly quotes classify upright (they
/// ride vert substitution in CJK fonts) and advance one em down the
/// column.
#[test]
fn font_without_vmtx_falls_back_to_one_em() {
    let mut shaper = shaper_with(&[latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let shaped = shape_line_vertical(&mut shaper, "“x”", &font_spec, &[], &[]);
    let clusters = all_clusters(&shaped);
    assert_eq!(clusters.len(), 3, "one cluster per character");
    let quote = clusters[0];
    let info = quote.vertical.as_ref().expect("vertical info");
    assert_eq!(info.class, VerticalClass::Upright, "curly quote upright");
    assert!(
        (info.v_advance - 16.0).abs() < 0.01,
        "no vmtx → 1 em advance, got {}",
        info.v_advance
    );
}
