//! Text shaping using Parley
//!
//! Provides real text shaping via parley::Layout with proper font
//! metrics, line breaking, and glyph positioning.

use crate::font_loader::{FontLoader, FontSpec};
use parley::fontique::GenericFamily;
use parley::{
    FontFamily as ParleyFontFamily, FontFamilyName as ParleyFontFamilyName, FontFeature,
    FontStyle as ParleyFontStyle, FontWeight, Layout, LayoutContext, StyleProperty,
};
use std::borrow::Cow;

/// Per-phase timing for the cold-layout fixed-overhead investigation
/// (L0, plan 2026-10-23). Setting `RWORD_PHASE=1` in the environment arms
/// accumulation; `report()`/`reset()` drive the benchmark harness
/// (`crates/rword-export/examples/cold_gap_bench.rs`). Unset — the default
/// in every production build — each entry point collapses to a single
/// relaxed atomic load: no timing, no output, no behavior change.
pub mod phase {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Instant;

    /// One accumulated register: total nanoseconds + call count.
    pub struct Reg {
        ns: AtomicU64,
        calls: AtomicU64,
    }

    impl Reg {
        const fn zeroed() -> Self {
            Self {
                ns: AtomicU64::new(0),
                calls: AtomicU64::new(0),
            }
        }
        fn add(&self, dur: std::time::Duration) {
            self.ns.fetch_add(dur.as_nanos() as u64, Ordering::Relaxed);
            self.calls.fetch_add(1, Ordering::Relaxed);
        }
        fn clear(&self) {
            self.ns.store(0, Ordering::Relaxed);
            self.calls.store(0, Ordering::Relaxed);
        }
    }

    // Where the cold-layout fixed overhead goes (spec 2026-10-23 §2.3):
    // one register per candidate phase. `loader_clone` was retired with
    // the L0 fix (the engine's reusable shaper removed the per-paragraph
    // FontLoader clone); the measured number lives in the fix commit.
    //
    // Order matters: `report()` and `reset()` walk this order.
    pub static CTX_NEW: Reg = Reg::zeroed();
    pub static FAMILIES: Reg = Reg::zeroed();
    pub static BUILDER: Reg = Reg::zeroed();
    pub static STYLES: Reg = Reg::zeroed();
    pub static BUILD: Reg = Reg::zeroed();
    pub static BREAK: Reg = Reg::zeroed();
    pub static TOTAL: Reg = Reg::zeroed();

    const NAMES: [&str; 7] = [
        "ctx_new",
        "families",
        "builder",
        "styles",
        "build",
        "break",
        "SHAPER_TOTAL",
    ];
    const REGS: [&Reg; 7] = [
        &CTX_NEW, &FAMILIES, &BUILDER, &STYLES, &BUILD, &BREAK, &TOTAL,
    ];

    fn enabled() -> bool {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(|| std::env::var("RWORD_PHASE").ok().as_deref() == Some("1"))
    }

    /// Open a timed scope; `None` (no cost) when phase timing is off.
    pub fn now() -> Option<Instant> {
        enabled().then(Instant::now)
    }

    /// Close a timed scope opened by [`now`]; no-op on `None`.
    pub fn record(reg: &Reg, start: Option<Instant>) {
        if let Some(t) = start {
            reg.add(t.elapsed());
        }
    }

    /// Clear every register (between benchmark variants).
    pub fn reset() {
        for reg in REGS {
            reg.clear();
        }
    }

    /// One line per register (fixed-width, machine-scannable); empty when
    /// phase timing is disabled.
    pub fn report() -> String {
        if !enabled() {
            return String::new();
        }
        let total_calls = TOTAL.calls.load(Ordering::Relaxed);
        if total_calls == 0 {
            return "  (no shaper calls)\n".to_string();
        }
        let total_ns = TOTAL.ns.load(Ordering::Relaxed).max(1);
        let mut out = format!(
            "{:<14}{:>9}{:>12}{:>11}{:>9}\n",
            "phase", "calls", "total_ms", "us/call", "%total"
        );
        for (name, reg) in NAMES.iter().zip(REGS) {
            let ns = reg.ns.load(Ordering::Relaxed);
            let calls = reg.calls.load(Ordering::Relaxed).max(1);
            let us_per = ns as f64 / calls as f64 / 1000.0;
            let pct = ns as f64 / total_ns as f64 * 100.0;
            out.push_str(&format!(
                "{:<14}{:>9}{:>12.1}{:>11.2}{:>8.1}%\n",
                name,
                reg.calls.load(Ordering::Relaxed),
                ns as f64 / 1e6,
                us_per,
                pct
            ));
        }
        out
    }
}

/// Layout result from text shaping
pub struct ShapedLayout {
    /// Total width of the shaped text
    pub width: f32,
    /// Total height of the shaped text
    pub height: f32,
    /// Line count
    pub line_count: usize,
    /// Line height used
    pub line_height: f32,
    /// The Parley layout (for rendering access)
    pub layout: Layout<[u8; 4]>,
}

/// Per-run style information for text shaping.
/// Each entry describes style overrides for a byte range within the paragraph text.
pub struct RunStyleInfo {
    /// Start byte offset (inclusive) in the paragraph text
    pub byte_start: usize,
    /// End byte offset (exclusive) in the paragraph text
    pub byte_end: usize,
    /// Font size override in pixels. None = use default.
    pub font_size: Option<f32>,
    /// Whether this run is bold
    pub bold: bool,
    /// Whether this run is italic
    pub italic: bool,
    /// Whether this run is underlined
    pub underline: bool,
    /// Whether this run has a strikethrough
    pub strike: bool,
    /// Font family override(s). None = use default.
    ///
    /// Multiple candidates may be supplied in priority order — e.g., the
    /// `w:ascii` font first and the `w:eastAsia` font second. Parley
    /// picks the first family with glyph coverage for each character,
    /// enabling per-codepoint script fallback (Latin to ASCII font, CJK
    /// to east-asia font) for mixed-language runs. The shaper appends a
    /// `GenericFamily::SansSerif` fallback automatically — runs that
    /// name a family the collection doesn't know still get rendered
    /// against the registered font set instead of `.notdef`.
    pub font_family: Option<Vec<String>>,
}

/// Text shaper using Parley for real text measurement and shaping
pub struct TextShaper {
    font_loader: FontLoader,
    layout_context: LayoutContext,
}

impl TextShaper {
    /// Create a new text shaper with a font loader
    pub fn new(font_loader: FontLoader) -> Self {
        let t = phase::now();
        let layout_context = LayoutContext::new();
        phase::record(&phase::CTX_NEW, t);
        Self {
            font_loader,
            layout_context,
        }
    }

    /// Shape text with a maximum line width
    pub fn shape_text(&mut self, text: &str, max_width: f32, font_spec: &FontSpec) -> ShapedLayout {
        self.shape_text_and_features(text, max_width, font_spec, &[])
    }

    /// [`TextShaper::shape_text`] with extra shaping features appended
    /// after the default `liga=0` (phase 6b: `vert`/`vrt2` for vertical
    /// lines).
    pub(crate) fn shape_text_and_features(
        &mut self,
        text: &str,
        max_width: f32,
        font_spec: &FontSpec,
        extra_features: &[(parley::setting::Tag, u16)],
    ) -> ShapedLayout {
        let t_total = phase::now();

        let t = phase::now();
        let fcx = self.font_loader.parley_context();

        // Build a Parley layout
        let mut builder = self.layout_context.ranged_builder(fcx, text, 1.0, true);
        phase::record(&phase::BUILDER, t);

        let t = phase::now();
        // Apply font style
        builder.push_default(StyleProperty::FontSize(font_spec.size));

        // Disable standard ligatures — see `shape_text_with_styles` for why.
        // `Tag::new` is const and total for a 4-byte array — the
        // assert-free equivalent of the `parse("liga").expect(..)` dance.
        builder.push_default(StyleProperty::FontFeatures(feature_list(
            extra_features,
        )));
        phase::record(&phase::STYLES, t);

        let layout = finish_build(builder, text, max_width, font_spec);
        phase::record(&phase::TOTAL, t_total);
        layout
    }

    /// Shape text with per-run style overrides.
    /// Falls back to `font_spec` defaults for any property not overridden.
    ///
    /// `sdt_split_ranges` is a list of byte ranges (paragraph-relative) that
    /// must NOT be merged with their neighbours by Parley's run-collapsing.
    /// This is used to keep inline SDT byte ranges identifiable as separate
    /// glyph runs even when their resolved style equals the surrounding text
    /// (Parley would otherwise merge identical-style adjacent runs into one
    /// glyph_run, breaking downstream byte-range → SDT mapping). Each range
    /// gets a unique sentinel `Brush` value pushed over it; brushes are not
    /// consulted by the renderer (color is read from `RunOffset`), so this
    /// is purely a structural marker that forces a glyph_run split.
    pub fn shape_text_with_styles(
        &mut self,
        text: &str,
        max_width: f32,
        font_spec: &FontSpec,
        run_styles: &[RunStyleInfo],
        sdt_split_ranges: &[std::ops::Range<usize>],
    ) -> ShapedLayout {
        self.shape_text_with_styles_and_features(
            text,
            max_width,
            font_spec,
            run_styles,
            sdt_split_ranges,
            &[],
        )
    }

    /// [`TextShaper::shape_text_with_styles`] with extra shaping features
    /// appended after the default `liga=0` (phase 6b: `vert`/`vrt2` for
    /// vertical lines).
    pub(crate) fn shape_text_with_styles_and_features(
        &mut self,
        text: &str,
        max_width: f32,
        font_spec: &FontSpec,
        run_styles: &[RunStyleInfo],
        sdt_split_ranges: &[std::ops::Range<usize>],
        extra_features: &[(parley::setting::Tag, u16)],
    ) -> ShapedLayout {
        let t_total = phase::now();

        // Precompute each style's expanded family list before borrowing the
        // font context mutably below. A NAMED slice-delivered family must be
        // followed by its own remaining slice names: fontique resolves a
        // named family to at most its best-match and default faces, so a
        // char covered only by the family's LATE slice would otherwise fall
        // through to the global SansSerif chain — where another family's
        // earlier-registered slice wins the cross-family race ("幅/画
        // render Noto after setting 宋体").
        let t = phase::now();
        let style_families: Vec<Option<Vec<String>>> = run_styles
            .iter()
            .map(|style| {
                style.font_family.as_ref().map(|families| {
                    let mut expanded: Vec<String> = Vec::new();
                    for family in families {
                        expanded.push(family.clone());
                        expanded.extend(self.font_loader.slice_chain_after(family));
                    }
                    expanded
                })
            })
            .collect();
        phase::record(&phase::FAMILIES, t);

        let t = phase::now();
        let fcx = self.font_loader.parley_context();

        let mut builder = self.layout_context.ranged_builder(fcx, text, 1.0, true);
        phase::record(&phase::BUILDER, t);

        let t = phase::now();
        // Default styles
        builder.push_default(StyleProperty::FontSize(font_spec.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::NORMAL));
        builder.push_default(StyleProperty::FontStyle(ParleyFontStyle::Normal));
        builder.push_default(StyleProperty::Underline(false));
        builder.push_default(StyleProperty::Strikethrough(false));

        // Disable standard ligatures (liga). Parley enables them by default,
        // which causes GSUB to merge multi-character sequences like "ft",
        // "fi", "ffi" into single ligature glyphs. This breaks rendering in
        // Vello: the ligature glyph ID is not in the font's cmap and the
        // resulting glyph count no longer matches the character count, so
        // downstream code that assumes a 1:1 correspondence (hit-testing,
        // cursor positioning, glyph→char reverse mapping) all break.
        // Disabling liga keeps each character as a separate glyph with a
        // cmap-verifiable ID, which Vello renders correctly.
        // `Tag::new` is const and total for a 4-byte array — the
        // assert-free equivalent of the `parse("liga").expect(..)` dance.
        builder.push_default(StyleProperty::FontFeatures(feature_list(
            extra_features,
        )));

        // Per-run style overrides
        for (style, expanded_families) in run_styles.iter().zip(&style_families) {
            let range = style.byte_start..style.byte_end;
            if let Some(size) = style.font_size {
                builder.push(StyleProperty::FontSize(size), range.clone());
            }
            if style.bold {
                builder.push(StyleProperty::FontWeight(FontWeight::BOLD), range.clone());
            }
            if style.italic {
                builder.push(
                    StyleProperty::FontStyle(ParleyFontStyle::Italic),
                    range.clone(),
                );
            }
            if style.underline {
                builder.push(StyleProperty::Underline(true), range.clone());
            }
            if style.strike {
                builder.push(StyleProperty::Strikethrough(true), range.clone());
            }
            if let Some(families) = expanded_families {
                if !families.is_empty() {
                    // Build the font fallback chain:
                    //   1. Each user-requested family (ascii / east_asia /
                    //      high_ansi), each followed by that family's own
                    //      remaining slice names (slice-delivered families —
                    //      see the precompute above)
                    //   2. `GenericFamily::SansSerif`
                    //
                    // Parley walks the list per-codepoint, picking the first
                    // family with glyph coverage.
                    //
                    // The SansSerif generic is the dynamic catch-all: every
                    // call to `ParleyFontContext::register_font_data` appends
                    // the newly-registered family (and its localized aliases,
                    // e.g. "SimSun" + "宋体") to SansSerif, so any font the
                    // host has loaded — system or explicitly registered —
                    // becomes part of the fallback chain automatically. There
                    // is intentionally no hard-coded CJK whitelist here:
                    // adding a new font is a registration concern, not a
                    // shaper concern.
                    let mut names: Vec<ParleyFontFamilyName<'_>> =
                        Vec::with_capacity(families.len() + 1);
                    for f in families {
                        names.push(ParleyFontFamilyName::Named(Cow::Borrowed(f.as_str())));
                    }
                    names.push(ParleyFontFamilyName::Generic(GenericFamily::SansSerif));
                    builder.push(
                        StyleProperty::FontFamily(ParleyFontFamily::List(Cow::Owned(names))),
                        range,
                    );
                }
            }
        }

        // Force a glyph_run split at every SDT byte-range boundary. Parley
        // merges adjacent runs with identical resolved style into one
        // glyph_run, which breaks byte-range → SDT mapping when an inline
        // SDT shares its style with the surrounding text. The Item-split
        // check in `parley::shape::shape_text` (parley-0.8.0/src/shape/mod.rs
        // L125-134) creates a new shaping Item only when one of `font_size`,
        // `locale`, `font_variations`, `font_features`, `letter_spacing`,
        // `word_spacing` differs across a `style_index` change — `Brush`,
        // `Underline`, `Strikethrough`, etc. do NOT cause a split.
        //
        // We push `LetterSpacing(epsilon)` per SDT range. The value is
        // larger than `f32::EPSILON` (so Parley's `nearly_eq` treats it as
        // different from the default 0.0 and forces an Item boundary) but
        // small enough that the cumulative advance offset across an SDT is
        // far below subpixel resolution — the rendered layout is identical.
        // Each SDT gets a distinct epsilon so that adjacent SDTs (no gap
        // between them) also split.
        for (idx, sdt_range) in sdt_split_ranges.iter().enumerate() {
            if sdt_range.start >= sdt_range.end {
                continue;
            }
            // 1e-3 .. 1e-3 + idx_step; safely above f32::EPSILON (~1.19e-7),
            // safely below subpixel resolution. Cycles every 4096 SDTs but
            // adjacent SDTs always get distinct values.
            let epsilon = 1.0e-3 + (idx as f32 % 4096.0) * 1.0e-7;
            builder.push(StyleProperty::LetterSpacing(epsilon), sdt_range.clone());
        }
        phase::record(&phase::STYLES, t);

        let shaped = finish_build(builder, text, max_width, font_spec);
        phase::record(&phase::TOTAL, t_total);
        shaped
    }

    pub fn measure_text(&mut self, text: &str, font_spec: &FontSpec) -> (f32, f32, f32) {
        let shaped = self.shape_text(text, f32::MAX, font_spec);
        let baseline = shaped.line_height * 0.8;
        (shaped.width, shaped.height, baseline)
    }
}

impl Default for TextShaper {
    fn default() -> Self {
        Self::new(FontLoader::new())
    }
}

/// The shared build → break → dimension tail of the two shaping entry
/// points (a free function — the builder holds the shaper's borrows).
fn finish_build(
    builder: parley::RangedBuilder<'_, [u8; 4]>,
    text: &str,
    max_width: f32,
    font_spec: &FontSpec,
) -> ShapedLayout {
    let t = phase::now();
    let mut layout = builder.build(text);
    phase::record(&phase::BUILD, t);

    let t = phase::now();
    layout.break_all_lines(Some(max_width));
    phase::record(&phase::BREAK, t);

    let total_width = layout.width();
    let total_height = layout.height();
    let line_count = layout.len();

    let line_height = if line_count > 0 {
        total_height / line_count as f32
    } else {
        font_spec.size * 1.2
    };

    ShapedLayout {
        width: total_width,
        height: if total_height > 0.0 {
            total_height
        } else {
            line_height
        },
        line_count: line_count.max(1),
        line_height,
        layout,
    }
}

/// The shaping feature list: `liga=0` first, then the caller's extras
/// (`vert`/`vrt2` under vertical shaping). One owned `FontFeatures::List`
/// — pushing a list REPLACES Parley's feature set, so every entry must
/// ride the same list.
fn feature_list(extra_features: &[(parley::setting::Tag, u16)]) -> parley::FontFeatures<'static> {
    let liga_tag = parley::setting::Tag::new(b"liga");
    let mut features = Vec::with_capacity(1 + extra_features.len());
    features.push(FontFeature::new(liga_tag, 0));
    for (tag, value) in extra_features {
        features.push(FontFeature::new(*tag, *value));
    }
    parley::FontFeatures::List(Cow::Owned(features))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_text_shaper_creation() {
        let shaper = TextShaper::new(FontLoader::new());
        let _ = shaper;
    }

    #[test]
    fn test_shape_empty_text() {
        let mut shaper = TextShaper::default();
        let font_spec = FontSpec::sans_serif();
        let layout = shaper.shape_text("", 100.0, &font_spec);
        assert_eq!(layout.width, 0.0);
        assert!(layout.height > 0.0);
    }

    #[test]
    fn test_shape_short_text() {
        let mut shaper = TextShaper::default();
        let font_spec = FontSpec::new("sans-serif", 400, false).with_size(16.0);
        let layout = shaper.shape_text("Hello", 800.0, &font_spec);
        assert!(layout.width > 0.0, "Shaped text should have positive width");
        assert!(
            layout.height > 0.0,
            "Shaped text should have positive height"
        );
    }

    #[test]
    fn test_shape_long_text_wrapping() {
        let mut shaper = TextShaper::default();
        let font_spec = FontSpec::new("sans-serif", 400, false).with_size(16.0);
        let layout = shaper.shape_text("This is a very long text that should wrap across multiple lines when the width is constrained", 100.0, &font_spec);
        assert!(
            layout.line_count > 1,
            "Long text in narrow width should wrap to multiple lines, got {} lines",
            layout.line_count
        );
    }

    #[test]
    fn test_measure_text() {
        let mut shaper = TextShaper::default();
        let font_spec = FontSpec::new("sans-serif", 400, false).with_size(16.0);
        let (width, height, baseline) = shaper.measure_text("Test", &font_spec);
        assert!(width > 0.0);
        assert!(height > 0.0);
        assert!(baseline > 0.0);
        assert!(baseline < height);
    }

    #[test]
    fn test_shape_text_with_different_font_sizes() {
        let mut shaper = TextShaper::new(FontLoader::new());
        let font_spec = FontSpec::sans_serif().with_size(16.0);
        let run_styles = vec![RunStyleInfo {
            byte_start: 0,
            byte_end: 5,
            font_size: Some(32.0),
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font_family: None,
        }];
        let large = shaper.shape_text_with_styles("Hello", 800.0, &font_spec, &run_styles, &[]);
        let small = shaper.shape_text("Hello", 800.0, &font_spec);
        assert!(
            large.height > small.height,
            "Text shaped at 32px should be taller than at 16px: {} vs {}",
            large.height,
            small.height
        );
    }
}
