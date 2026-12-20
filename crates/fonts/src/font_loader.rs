//! Font loading and specification
//!
//! Provides font specification types and Parley font context integration.

use crate::parley_font::ParleyFontContext;

/// Font specification for loading
#[derive(Debug, Clone)]
pub struct FontSpec {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
    pub size: f32,
}

impl FontSpec {
    pub fn new(family: impl Into<String>, weight: u16, italic: bool) -> Self {
        Self {
            family: family.into(),
            weight,
            italic,
            size: 16.0,
        }
    }

    /// The default font spec (sans-serif 400 regular).
    pub fn sans_serif() -> Self {
        Self::new("sans-serif", 400, false)
    }

    pub fn bold() -> Self {
        let mut spec = Self::sans_serif();
        spec.weight = 700;
        spec
    }

    pub fn italic() -> Self {
        let mut spec = Self::sans_serif();
        spec.italic = true;
        spec
    }

    pub fn with_size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Convert OOXML half-point font size to pixels
    pub fn from_ooxml_size(half_points: u32) -> f32 {
        half_points as f32 / 2.0
    }
}

/// Font loader backed by Parley FontContext
#[derive(Clone)]
pub struct FontLoader {
    context: ParleyFontContext,
}

impl FontLoader {
    pub fn new() -> Self {
        Self {
            context: ParleyFontContext::new(),
        }
    }

    /// Create a FontLoader without system font discovery (for WASM)
    pub fn new_wasm() -> Self {
        Self {
            context: ParleyFontContext::new_no_system_fonts(),
        }
    }

    /// Get mutable access to the Parley FontContext
    pub fn context(&mut self) -> &mut ParleyFontContext {
        &mut self.context
    }

    /// Get mutable access to the underlying parley::FontContext
    pub fn parley_context(&mut self) -> &mut parley::FontContext {
        self.context.context()
    }

    /// Register font data (e.g., a .ttf file) with the font context.
    ///
    /// Returns true if at least one font was successfully registered.
    pub fn register_font_data(&mut self, data: Vec<u8>) -> bool {
        self.context.register_font_data(data)
    }

    /// Register one font slice (spec 2026-10-13 §8.2). See
    /// `ParleyFontContext::register_font_slice`.
    pub fn register_font_slice(
        &mut self,
        data: Vec<u8>,
        family_key: &str,
        slice_id: &str,
        display_name: Option<&str>,
    ) -> bool {
        self.context
            .register_font_slice(data, family_key, slice_id, display_name)
    }

    /// Internal slice names of a display family minus its anchor, in
    /// arrival order (the shaper's family-scoped chain). See
    /// `ParleyFontContext::slice_chain_after`.
    pub fn slice_chain_after(&self, display: &str) -> Vec<String> {
        self.context.slice_chain_after(display)
    }

    /// Names of font families registered via `register_font_data`.
    /// Does NOT include system fonts.
    pub fn registered_family_names(&self) -> &[String] {
        self.context.registered_family_names()
    }
}

impl Default for FontLoader {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for FontLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontLoader").finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_font_spec_default() {
        let spec = FontSpec::sans_serif();
        assert_eq!(spec.family, "sans-serif");
        assert_eq!(spec.weight, 400);
        assert!(!spec.italic);
    }

    #[test]
    fn test_font_spec_bold() {
        let spec = FontSpec::bold();
        assert_eq!(spec.weight, 700);
    }

    #[test]
    fn test_font_spec_italic() {
        let spec = FontSpec::italic();
        assert!(spec.italic);
    }

    #[test]
    fn test_font_spec_from_ooxml_size() {
        assert_eq!(FontSpec::from_ooxml_size(24), 12.0);
        assert_eq!(FontSpec::from_ooxml_size(32), 16.0);
    }

    #[test]
    fn test_font_loader_creation() {
        let loader = FontLoader::new();
        let _ = loader;
    }

    #[test]
    fn test_font_loader_context() {
        let mut loader = FontLoader::new();
        let _ctx = loader.parley_context();
    }
}

/// `Default` (clippy::should_implement_trait): the inherent `default()`
/// shadowed the trait method; the trait impl keeps every `FontSpec::default()`
/// call site (rword's included) compiling while satisfying the lint.
impl Default for FontSpec {
    fn default() -> Self {
        Self::sans_serif()
    }
}
