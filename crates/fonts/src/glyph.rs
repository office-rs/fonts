//! Glyph types rendering consumes: positioned glyphs, the font blob they
//! shape from, and the shaped preedit / label lines.

/// A positioned glyph for rendering
#[derive(Debug, Clone)]
pub struct Glyph {
    /// Glyph ID in the font
    pub id: u32,
    /// X offset from the fragment origin
    pub x: f32,
    /// Y offset from the fragment origin
    pub y: f32,
    /// Pen advance of the glyph (shaping data — the fragment x
    /// accumulation must walk the glyph stream, whose rounding differs
    /// from the cluster advances under letter spacing).
    pub advance: f32,
}

/// Font data for glyph rendering (peniko Blob wrapper)
#[derive(Debug, Clone)]
pub struct GlyphFont {
    /// Font data blob (shared via Arc internally — no per-fragment copy)
    pub data: peniko::Blob<u8>,
    /// Font index within the data (for TTC collections)
    pub index: u32,
}

/// Glyph run data for rendering a text fragment
#[derive(Debug, Clone)]
pub struct GlyphRun {
    /// Font information
    pub font: GlyphFont,
    /// Font size in pixels
    pub font_size: f32,
    /// Positioned glyphs
    pub glyphs: Vec<Glyph>,
}

/// Shaped preedit text for IME overlay rendering.
///
/// Coordinates in `runs[].glyphs` are relative to the preedit origin.
#[derive(Debug, Clone)]
pub struct PreeditLayout {
    pub width: f32,
    pub height: f32,
    pub line_height: f32,
    /// One run per shaping font switch. Glyph ids are font-local, so a
    /// run must never be redrawn with another run's font (the merged-run
    /// form painted wrong glyphs whenever the composition split across
    /// fonts — e.g. lazy font slices covering different codepoints).
    pub runs: Vec<GlyphRun>,
}

/// Shaped single-line label for overlay drawing outside document flow
/// (e.g. the image-resize tooltip, spec §6.2). Produced by
/// `LayoutEngine::shape_label` (`rword-layout`); the renderer only
/// draws the pre-shaped glyphs (layout and renderer are peers — text
/// shaping never happens in the renderer).
#[derive(Debug, Clone)]
pub struct LabelLayout {
    /// Total advance width of the shaped line (all runs share one size).
    pub width: f32,
    /// One run per shaping font switch; y values are baseline-relative
    /// (the caller chooses where the baseline lands, list-marker
    /// convention). Glyph ids are font-local — each run carries the font
    /// that shaped it, never a sibling run's (the merged form painted
    /// 删 as 价 when 删 came from the lazy common-3 slice and 除 from
    /// common-0).
    pub runs: Vec<GlyphRun>,
}
