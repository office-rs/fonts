//! Font registration: the `FontRegistry` and the `FontRegistrar` seam.
//!
//! Registration bookkeeping (which fonts are loaded, and an epoch that
//! changes whenever the font set does) lives here, behind the
//! [`FontRegistrar`] trait, so consumers hold a registration handle
//! without seeing the whole font stack. The pagination engine (layer 2)
//! exposes its registry through this trait instead of owning
//! registration methods of its own, and keys its shaper refresh on
//! [`FontRegistrar::font_epoch`] (layout redesign spec 2026-12-18 §4).

use crate::font_loader::FontLoader;

/// The registration seam: font data goes in, family names and an epoch
/// come out.
///
/// The epoch ([`font_epoch`](Self::font_epoch)) is the invalidation key
/// for everything derived from the font set (the layout engine's shaper
/// and its paragraph caches): it bumps ONLY when a registration actually
/// succeeded — refused bytes (garbage, duplicates) leave the font set and
/// the epoch untouched, so no cache is invalidated for nothing.
pub trait FontRegistrar {
    /// Register font data (e.g., a .ttf file) with the font context.
    ///
    /// Returns true if at least one font was successfully registered. On
    /// WASM, call this before the first layout to provide fonts since
    /// system font discovery does not work in the browser.
    fn register_font_data(&mut self, data: Vec<u8>) -> bool;

    /// Register one font slice (spec 2026-10-13 §8.2): the internal name
    /// `__rwfs_<family_key>_<slice_id>` plus, on the family's primary
    /// slice, the display name. Every registration appends to the
    /// SansSerif fallback chain so per-codepoint routing reaches all
    /// slices of the family, and is recorded per family so runs naming
    /// the family resolve through its own slices before the global
    /// fallback. Returns true when the slice was accepted.
    fn register_font_slice(
        &mut self,
        data: Vec<u8>,
        family_key: &str,
        slice_id: &str,
        display_name: Option<&str>,
    ) -> bool;

    /// Names of font families registered via [`register_font_data`]
    /// (Self::register_font_data). Does NOT include system fonts.
    fn registered_family_names(&self) -> Vec<String>;

    /// Font-set epoch: bumped by every SUCCESSFUL registration, unchanged
    /// by a refused one. Stable within a run for a fixed font set.
    fn font_epoch(&self) -> u64;
}

/// The default registrar: a [`FontLoader`] plus the font-set epoch.
#[derive(Clone, Debug)]
pub struct FontRegistry {
    loader: FontLoader,
    epoch: u64,
}

impl FontRegistry {
    /// A registry over the given loader, epoch 0.
    pub fn new(loader: FontLoader) -> Self {
        Self { loader, epoch: 0 }
    }

    /// The loader this registry registers into (the engine clones it when
    /// it builds a shaper snapshot).
    pub fn loader(&self) -> &FontLoader {
        &self.loader
    }

    /// The font-set epoch (the [`FontRegistrar::font_epoch`] mirror for
    /// internal, trait-less reads).
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
}

impl FontRegistrar for FontRegistry {
    fn register_font_data(&mut self, data: Vec<u8>) -> bool {
        let ok = self.loader.register_font_data(data);
        if ok {
            self.epoch += 1;
        }
        ok
    }

    fn register_font_slice(
        &mut self,
        data: Vec<u8>,
        family_key: &str,
        slice_id: &str,
        display_name: Option<&str>,
    ) -> bool {
        let ok = self
            .loader
            .register_font_slice(data, family_key, slice_id, display_name);
        if ok {
            self.epoch += 1;
        }
        ok
    }

    fn registered_family_names(&self) -> Vec<String> {
        self.loader.registered_family_names().to_vec()
    }

    fn font_epoch(&self) -> u64 {
        self.epoch
    }
}
