//! MATH table access tests (layout redesign phase 6c Task 0) against Noto
//! Sans Math v3.000 from the repo's `sources/`. The asserted numbers are
//! font facts probed with fontTools 4.65 (see `math_table.rs` header).

use crate::math_table::MathTable;

fn math_table() -> MathTable {
    let data = std::fs::read("../../sources/NotoSansMath-Regular.otf")
        .expect("Noto Sans Math readable from sources/");
    MathTable::from_font(&data, 0).expect("Noto Sans Math carries a MATH table")
}

#[test]
fn constants_read() {
    let table = math_table();
    let c = table.constants();
    // Noto Sans Math v3.000: upem 1000, AxisHeight 278, FractionRuleThickness 71,
    // ScriptPercentScaleDown 60, ScriptScriptPercentScaleDown 50.
    assert_eq!(c.upem, 1000.0);
    assert!(
        (c.axis_height - 278.0).abs() < 1e-3,
        "axis_height {}",
        c.axis_height
    );
    assert!(c.fraction_rule_thickness > 0.0);
    assert_eq!(c.script_percent_scale_down, 60.0);
    assert_eq!(c.script_script_percent_scale_down, 50.0);
    // `scaled` converts font units to px at the given size; percentages pass through.
    let s = table.constants().scaled(20.0);
    assert!((s.axis_height - 5.56).abs() < 1e-3, "scaled {}", s.axis_height);
    assert!((s.script_percent_scale_down - 60.0).abs() < 1e-3);
    assert!((s.fraction_rule_thickness - 71.0 * 20.0 / 1000.0).abs() < 1e-3);
}

#[test]
fn italic_correction_of_a_slanted_letter_is_positive() {
    let table = math_table();
    // U+1D5BF MATHEMATICAL SANS-SERIF ITALIC SMALL F: correction 63.
    let gid = table.glyph_index('\u{1D5BF}').expect("italic f mapped");
    assert_eq!(table.italic_correction(gid), 63.0);
    // Glyphs without an entry read as zero.
    assert_eq!(table.italic_correction(0), 0.0);
}

#[test]
fn italic_correction_of_a_digit_is_zero() {
    let table = math_table();
    let gid = table.glyph_index('1').expect("digit mapped");
    assert_eq!(table.italic_correction(gid), 0.0);
}

#[test]
fn radical_has_vertical_variants_and_an_assembly() {
    let table = math_table();
    let gid = table.glyph_index('\u{221A}').expect("radical mapped");
    let variants = table.vertical_variants(gid);
    assert_eq!(variants.len(), 6);
    // Advances grow monotonically (1057, 1419, 1781, 2143, 2505, 2867).
    assert!(variants.windows(2).all(|w| w[0].advance < w[1].advance));
    // The tallest variant is an extended shape.
    assert!(table.is_extended_shape(variants[5].glyph_id));
    // The assembly has three parts, one of them the extender.
    let parts = table.vertical_assembly(gid).expect("radical assembly");
    assert_eq!(parts.len(), 3);
    assert!(parts.iter().any(|p| p.extender));
}

#[test]
fn paren_has_vertical_variants() {
    let table = math_table();
    let gid = table.glyph_index('(').expect("paren mapped");
    assert_eq!(table.vertical_variants(gid).len(), 13);
    assert!(table.vertical_assembly(gid).is_some());
}

#[test]
fn font_without_math_returns_none() {
    let data =
        std::fs::read("../../sources/NotoSans-Regular.ttf").expect("Noto Sans readable from sources/");
    assert!(MathTable::from_font(&data, 0).is_none());
}

#[test]
fn top_accent_attachment_present_for_a_lowercase() {
    let table = math_table();
    // U+1D5AA MATHEMATICAL SANS-SERIF SMALL A: attachment 340.
    let gid = table.glyph_index('\u{1D5AA}').expect("sans a mapped");
    assert_eq!(table.top_accent_attachment(gid), Some(340.0));
    // A glyph without an entry yields None.
    let digit = table.glyph_index('1').expect("digit mapped");
    assert_eq!(table.top_accent_attachment(digit), None);
}
