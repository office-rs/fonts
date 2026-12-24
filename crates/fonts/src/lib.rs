//! Rword Fonts - the font stack
//!
//! Font context and registration (parley / fontique), the loader, system
//! font enumeration, bitmap-strike stripping, the Parley text shaper and
//! the glyph types rendering consumes. Depends on no workspace crate
//! (layout redesign spec 2026-12-18 §3.8/§4); `rword-layout` builds its
//! pagination engine on top of it.

// Deny-set stock may only shrink: `cargo xtask ratchet` counts the hits
// (layout redesign spec 2026-12-18 §15) — warn now, deny once cleared.
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod font_loader;
pub mod font_strip_bitmaps;
pub mod glyph;
pub mod math_table;
pub mod parley_font;
pub mod registry;
pub mod shaped_text;
#[cfg(feature = "test-support")]
pub mod test_support;
pub mod system_fonts;
pub mod text_shaper;
pub mod vertical;

#[cfg(all(test, feature = "test-support"))]
mod test_support_tests;
#[cfg(test)]
mod math_table_tests;
#[cfg(test)]
mod shaped_text_tests;
#[cfg(test)]
mod vertical_tests;

pub use font_loader::{FontLoader, FontSpec};
pub use font_strip_bitmaps::strip_bitmap_strike_tables;
pub use glyph::{Glyph, GlyphFont, GlyphRun, LabelLayout, PreeditLayout};
pub use parley_font::{
    canonical_slice_family, ParleyFontContext, INTERNAL_SLICE_FAMILY_PREFIX, SLICE_FAMILY_ALIASES,
};
pub use registry::{FontRegistrar, FontRegistry};
pub use shaped_text::{
    shape_line, BreakOpportunities, FontStyle, RunMetrics, ShapedCluster, ShapedRun, ShapedText,
};
pub use vertical::{classify_vertical, shape_line_vertical, VerticalClass, VerticalInfo};
pub use system_fonts::system_font_families;
pub use text_shaper::{RunStyleInfo, ShapedLayout, TextShaper};
