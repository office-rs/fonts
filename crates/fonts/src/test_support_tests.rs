//! `test_support` tests: the Parley break-point oracle the layout parity
//! sweep consumes (plan Task 2). The oracle reports what Parley breaks —
//! these tests pin that contract against Parley's own lines.

use crate::font_loader::{FontLoader, FontSpec};
use crate::shaped_text::shape_line;
use crate::test_support::{oracle_break_points, ParleyBreak};
use crate::text_shaper::TextShaper;

fn latin_shaper() -> TextShaper {
    let mut loader = FontLoader::new();
    let data = std::fs::read("../../sources/NotoSans-Regular.ttf").expect("Noto Sans readable");
    assert!(loader.register_font_data(data), "font registered");
    TextShaper::new(loader)
}

fn advance_of(shaper: &mut TextShaper, text: &str, font_spec: &FontSpec) -> f32 {
    let shaped = shape_line(shaper, text, font_spec, &[], &[]);
    shaped.advance
}

#[test]
fn parley_break_points_wraps_at_the_same_offsets_as_parley_lines() {
    let mut shaper = latin_shaper();
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let text = "aaa bbb ccc";

    // "aaa bbb" exactly fits, "ccc" cannot: Parley must wrap once, the
    // trailing space of the break hanging off line 0's content end.
    let fit_two_words = advance_of(&mut shaper, "aaa bbb", &font_spec);
    let breaks = oracle_break_points(
        &mut shaper,
        text,
        &font_spec,
        &[],
        &[],
        fit_two_words,
    );
    assert_eq!(
        breaks,
        vec![
            ParleyBreak {
                end: "aaa bbb".len(),
                break_reason: 0
            },
            ParleyBreak {
                end: text.len(),
                break_reason: 2
            },
        ],
        "wrap after 'bbb' (space hung, end before it), then paragraph end"
    );
}

#[test]
fn parley_break_points_single_line_at_full_width() {
    let mut shaper = latin_shaper();
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let text = "aaa bbb ccc";
    let full = advance_of(&mut shaper, text, &font_spec);
    let breaks = oracle_break_points(&mut shaper, text, &font_spec, &[], &[], full);
    assert_eq!(
        breaks,
        vec![ParleyBreak {
            end: text.len(),
            break_reason: 2
        }],
        "everything fits: one paragraph-end break"
    );
}

#[test]
fn parley_break_points_honour_explicit_breaks() {
    let mut shaper = latin_shaper();
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let text = "ab\ncd";
    let breaks = oracle_break_points(&mut shaper, text, &font_spec, &[], &[], f32::MAX);
    assert_eq!(
        breaks,
        vec![
            // The newline hangs as trailing whitespace: line 0 ends before it.
            ParleyBreak {
                end: 2,
                break_reason: 1
            },
            ParleyBreak {
                end: 5,
                break_reason: 2
            },
        ],
        "explicit break before the newline, paragraph end after 'cd'"
    );
}
