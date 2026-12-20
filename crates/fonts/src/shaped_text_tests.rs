//! `ShapedText` / `shape_line` tests: the cluster stream the layout breaker
//! will consume (layout redesign phase 3a, plan Task 1).
//!
//! Fonts are loaded on the fly from the repo's `sources/` (Latin) and the
//! crate's committed CJK fixture; no machine fonts are involved, so the
//! suite is deterministic on every host.

use crate::font_loader::{FontLoader, FontSpec};
use crate::shaped_text::{shape_line, BreakOpportunities};
use crate::text_shaper::TextShaper;

/// Path helper: cargo runs package tests with the package dir as CWD.
fn latin_font() -> Vec<u8> {
    std::fs::read("../../sources/NotoSans-Regular.ttf").expect("Noto Sans readable from sources/")
}

fn cjk_font() -> Vec<u8> {
    std::fs::read("test-data/notosanscjksc-a.otf").expect("CJK fixture readable")
}

fn shaper_with(fonts: &[&[u8]]) -> TextShaper {
    let mut loader = FontLoader::new();
    for data in fonts {
        assert!(loader.register_font_data(data.to_vec()), "font registered");
    }
    TextShaper::new(loader)
}

fn all_clusters(shaped: &crate::shaped_text::ShapedText) -> Vec<&crate::shaped_text::ShapedCluster> {
    shaped
        .runs
        .iter()
        .flat_map(|run| run.clusters.iter())
        .collect()
}

#[test]
fn cluster_ranges_tile_the_text() {
    let mut shaper = shaper_with(&[&latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let shaped = shape_line(&mut shaper, "wrap points here", &font_spec, &[], &[]);
    assert_eq!(shaped.text_len, "wrap points here".len());

    let mut cursor = 0usize;
    for cluster in all_clusters(&shaped) {
        assert_eq!(cluster.text_range.start, cursor, "no gaps or overlaps");
        cursor = cluster.text_range.end;
    }
    assert_eq!(cursor, shaped.text_len, "ranges tile 0..text_len");
}

#[test]
fn advances_sum_to_line_advance() {
    let mut shaper = shaper_with(&[&latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let shaped = shape_line(&mut shaper, "advance sum", &font_spec, &[], &[]);
    let sum: f32 = all_clusters(&shaped).iter().map(|c| c.advance).sum();
    assert!(
        (sum - shaped.advance).abs() < 0.01,
        "Σ cluster.advance {sum} vs line advance {}",
        shaped.advance
    );
    assert!(shaped.advance > 0.0, "non-empty text has positive advance");
}

#[test]
fn space_clusters_are_flagged() {
    let mut shaper = shaper_with(&[&latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let shaped = shape_line(&mut shaper, "a b", &font_spec, &[], &[]);
    let clusters = all_clusters(&shaped);
    assert_eq!(clusters.len(), 3, "one cluster per character");
    assert!(!clusters[0].is_space_or_nbsp);
    assert!(clusters[1].is_space_or_nbsp, "the middle cluster is a space");
    assert!(!clusters[2].is_space_or_nbsp);
}

#[test]
fn break_before_is_true_at_spaces_and_false_inside_words() {
    let mut shaper = shaper_with(&[&latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let text = "aa bb cc";
    let shaped = shape_line(&mut shaper, text, &font_spec, &[], &[]);

    // Byte starts of every cluster; break allowed before "bb"/"cc" only.
    let before = |byte: usize| shaped.is_break_before_at(byte);
    assert!(!before(0), "no break before the first cluster");
    assert!(!before(1), "never inside 'aa'");
    assert!(before(3), "break before 'bb'");
    assert!(!before(4), "never inside 'bb'");
    assert!(before(6), "break before 'cc'");
    assert_eq!(shaped.break_opportunities, BreakOpportunities::Fallback);
}

#[test]
fn break_before_is_true_between_cjk_characters() {
    let mut shaper = shaper_with(&[&cjk_font()]);
    let font_spec = FontSpec::new("Noto Sans CJK SC", 400, false).with_size(16.0);
    let text = "排版引擎";
    let shaped = shape_line(&mut shaper, text, &font_spec, &[], &[]);

    // One cluster per character (3 bytes each); a break is allowed between
    // every pair — 3 of the 4 cluster starts.
    let starts: Vec<usize> = all_clusters(&shaped).iter().map(|c| c.text_range.start).collect();
    assert_eq!(starts.len(), 4, "one cluster per CJK char");
    let allowed: usize = starts
        .iter()
        .filter(|&&s| s > 0 && shaped.is_break_before_at(s))
        .count();
    assert_eq!(allowed, 3, "breaks between every CJK pair, got {allowed}");
}

#[test]
fn glyph_offsets_are_cluster_relative() {
    let mut shaper = shaper_with(&[&latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let shaped = shape_line(&mut shaper, "offsets ff ii", &font_spec, &[], &[]);
    for (run_i, run) in shaped.runs.iter().enumerate() {
        for (cluster_i, cluster) in run.clusters.iter().enumerate() {
            if let Some(first) = cluster.glyphs.first() {
                assert_eq!(
                    first.x, 0.0,
                    "first glyph of cluster ({run_i},{cluster_i}) sits at the cluster origin"
                );
            }
        }
    }
}

#[test]
fn mandatory_breaks_carry_the_hard_break_flag() {
    let mut shaper = shaper_with(&[&latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let text = "ab\ncd";
    let shaped = shape_line(&mut shaper, text, &font_spec, &[], &[]);
    let (run, cluster) = shaped.cluster_at(2).expect("newline cluster held");
    assert!(
        shaped.is_mandatory_break_before(run, cluster),
        "the \\n cluster is a mandatory break"
    );
    assert_eq!(shaped.text_len, text.len());
}

#[test]
fn clusters_carry_style_indices_for_fragment_grouping() {
    let mut shaper = shaper_with(&[&latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    // Underline only the second word: underline does not split the shaping
    // run, so both words share one ShapedRun but must segment into two
    // style_index groups (fragment extraction groups by style_index).
    let styles = [crate::text_shaper::RunStyleInfo {
        byte_start: "aa ".len(),
        byte_end: "aa bb".len(),
        font_size: None,
        bold: false,
        italic: false,
        underline: true,
        strike: false,
        font_family: None,
    }];
    let shaped = shape_line(&mut shaper, "aa bb", &font_spec, &styles, &[]);
    assert_eq!(shaped.runs.len(), 1, "one shaping run (underline merges)");
    let clusters = &shaped.runs[0].clusters;
    assert_eq!(clusters.len(), 5);
    let style_of = |i: usize| clusters[i].style_index;
    assert_eq!(style_of(0), style_of(1), "'aa' shares one style");
    assert_ne!(
        style_of(0), style_of(3),
        "the underlined 'bb' resolves a different style"
    );
    assert_eq!(style_of(2), style_of(0), "the space keeps the plain style");
}

#[test]
fn synthetic_bold_is_detected_for_regular_only_families() {
    // Noto Sans has a real bold face? The repo ships Regular only, so a bold
    // request must synthesize: run.synthesis().embolden() == true.
    let mut shaper = shaper_with(&[&latin_font()]);
    let font_spec = FontSpec::new("Noto Sans", 400, false).with_size(16.0);
    let styles = [crate::text_shaper::RunStyleInfo {
        byte_start: 0,
        byte_end: 3,
        font_size: None,
        bold: true,
        italic: false,
        underline: false,
        strike: false,
        font_family: None,
    }];
    let shaped = shape_line(&mut shaper, "abc", &font_spec, &styles, &[]);
    assert!(
        shaped.runs.iter().all(|run| run.synthetic_bold),
        "bold over a regular-only font synthesizes"
    );
    let plain = shape_line(&mut shaper, "abc", &font_spec, &[], &[]);
    assert!(
        plain.runs.iter().all(|run| !run.synthetic_bold),
        "regular text does not synthesize"
    );
}
