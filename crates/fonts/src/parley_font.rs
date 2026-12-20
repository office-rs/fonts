//! Parley font context wrapper
//!
//! Wraps parley::FontContext for system font discovery and loading.
//! On WASM, system fonts are unavailable so fonts must be registered
//! explicitly via `register_font_data()`.

use parley::fontique::{CollectionOptions, FamilyId, FontInfoOverride, GenericFamily};
use parley::FontContext;
use swash::{FontRef, StringId};

/// Prefix of the internal family names slice registration routes through
/// (spec 2026-10-13 §8.2). Public font-picker surfaces must filter these;
/// whole-font registrations colliding with a slice-anchored family are
/// rejected (slices win).
pub const INTERNAL_SLICE_FAMILY_PREFIX: &str = "__rwfs_";

/// Localized / legacy family aliases → canonical family keys, applied at
/// the SLICE channel's boundaries only (requirements collection and the
/// shaper's slice-chain lookup). Word on zh-CN writes the localized name
/// into rFonts (`w:eastAsia="宋体"`); whole-font registration surfaces
/// those names through the font's own name table, but the slice channel
/// is keyed by the manifest's canonical name — without this map an
/// alias-named run never matches the family its slices anchor and falls
/// through to the global fallback (renders as another font).
///
/// Keep in sync with the deliverable slice families (office-rs/fonts
/// manifests): an alias of a family we cannot deliver maps to itself, so
/// extending this table is the single seam for more.
pub static SLICE_FAMILY_ALIASES: &[(&str, &str)] = &[
    ("宋体", "SimSun"),
    // NSimSun is a separate face inside simsun.ttc; the slices deliver the
    // SimSun face — the closest deliverable rendering for a 新宋体 request.
    ("新宋体", "SimSun"),
    ("黑体", "SimHei"),
    ("微软雅黑", "Microsoft YaHei"),
    // The UI face ships in the same msyh.ttc the slices were cut from.
    ("Microsoft YaHei UI", "Microsoft YaHei"),
];

/// Canonical slice-channel family key for `name`: the manifest family its
/// slices anchor when `name` is a known localized alias, else `name` itself.
pub fn canonical_slice_family(name: &str) -> &str {
    SLICE_FAMILY_ALIASES
        .iter()
        .find(|(alias, _)| *alias == name)
        .map(|(_, canonical)| *canonical)
        .unwrap_or(name)
}

/// Per-family slice bookkeeping for the shaper's family-scoped chain:
/// which internal names belong to the family and which slice anchored its
/// display name.
#[derive(Clone)]
struct SliceFamilyChain {
    display: Option<String>,
    /// Internal name of the slice registered WITH the display name — the
    /// face fontique resolves the display family to. Skipped by
    /// `slice_chain_after` when the query names that display (already
    /// reachable); kept for alias queries, which resolve nothing.
    anchor_internal: Option<String>,
    /// Internal slice family names in arrival order (anchor included).
    internals: Vec<String>,
}

/// Wrapper around Parley's FontContext for font management
#[derive(Clone)]
pub struct ParleyFontContext {
    font_context: FontContext,
    registered_family_names: Vec<String>,
    /// Display names anchored by slice registration (the non-internal names
    /// passed to `register_font_slice`). A whole-font registration whose
    /// name-table family matches one of these is skipped in
    /// `register_font_data` — the family stays slice-owned.
    slice_anchored_families: Vec<String>,
    /// Family ids registered by SLICE registration, in arrival order. Kept
    /// separately from `whole_family_ids` so the SansSerif chain can be
    /// rebuilt in canonical order (slices first) after every slice arrives.
    slice_family_ids: Vec<FamilyId>,
    /// Family ids registered by whole-font registration (`register_font_data`),
    /// in arrival order. See `slice_family_ids`.
    whole_family_ids: Vec<FamilyId>,
    /// Slice registrations grouped by manifest family key, feeding the
    /// shaper's family-scoped chain (`slice_chain_after`).
    slice_chains: Vec<(String, SliceFamilyChain)>,
}

impl ParleyFontContext {
    /// Create a new font context with default system fonts
    pub fn new() -> Self {
        let font_context = FontContext::new();
        Self {
            font_context,
            registered_family_names: Vec::new(),
            slice_anchored_families: Vec::new(),
            slice_family_ids: Vec::new(),
            whole_family_ids: Vec::new(),
            slice_chains: Vec::new(),
        }
    }

    /// Create a font context without system font discovery (for WASM)
    pub fn new_no_system_fonts() -> Self {
        let collection = parley::fontique::Collection::new(CollectionOptions {
            system_fonts: false,
            ..Default::default()
        });
        let font_context = FontContext {
            collection,
            source_cache: Default::default(),
        };
        Self {
            font_context,
            registered_family_names: Vec::new(),
            slice_anchored_families: Vec::new(),
            slice_family_ids: Vec::new(),
            whole_family_ids: Vec::new(),
            slice_chains: Vec::new(),
        }
    }

    /// Get a reference to the underlying Parley FontContext
    pub fn context(&mut self) -> &mut FontContext {
        &mut self.font_context
    }

    /// Register font data (e.g., a .ttf file) with the font context.
    ///
    /// On WASM, call this after creation to provide fonts since system
    /// font discovery does not work. Registration does three things:
    ///
    /// 1. Registers the font under its primary (English) family name.
    /// 2. Re-registers the same bytes under every localized family name
    ///    found in the font's `name` table (e.g. SimSun.ttc → "宋体").
    ///    Fontique's `register_fonts` only picks the English record, so
    ///    .docx files written by Chinese Word — which often encode the
    ///    family as `w:eastAsia="宋体"` — would otherwise not match.
    /// 3. Adds the registered families to `GenericFamily::SansSerif`
    ///    (behind any slice families — see `rebuild_sans_serif_chain`) so
    ///    the default `sans-serif` family resolves to one of the
    ///    user-registered fonts; registrations accumulate across calls.
    pub fn register_font_data(&mut self, data: Vec<u8>) -> bool {
        let aliases = collect_localized_family_aliases(&data);

        // Slice precedence (spec 2026-10-13 §8.2): a whole font whose
        // name-table family is already anchored by slices registers
        // nothing — the SDK registers slices before host-provided whole
        // fonts, so the same family delivered both ways stays slice-owned
        // (routing + the picker name). Parse of the name table only; the
        // bytes never reach fontique.
        if aliases
            .iter()
            .any(|n| self.slice_anchored_families.contains(n))
        {
            return false;
        }

        let blob = parley::fontique::Blob::from(data);
        let families = self
            .font_context
            .collection
            .register_fonts(blob.clone(), None);
        if families.is_empty() {
            return false;
        }
        // fontique's `register_fonts` returns families from a HashMap —
        // RANDOM ORDER PER PROCESS (and per map instance). A multi-family
        // blob (msyh.ttc carries "Microsoft YaHei" and "Microsoft YaHei
        // UI") would otherwise land in the SansSerif fallback chain in a
        // coin-flip order, making identical conversions produce two
        // different PDFs across processes (found by the convert phase-2
        // cross-process demo). Sort this registration's families by name
        // so the recorded chain order is process-independent; the builtin
        // manifest's file order stays the outer priority.
        let mut named: Vec<(String, FamilyId)> = Vec::new();
        for (id, _) in &families {
            if let Some(name) = self.font_context.collection.family_name(*id) {
                named.push((name.to_string(), *id));
            }
        }
        named.sort_by(|a, b| a.0.cmp(&b.0));
        let primary_ids: Vec<_> = named.iter().map(|(_, id)| *id).collect();

        let mut primary_names: Vec<String> = Vec::new();
        for name in named.iter().map(|(name, _)| name) {
            if !self.registered_family_names.contains(name) {
                self.registered_family_names.push(name.clone());
            }
            primary_names.push(name.clone());
        }

        let mut alias_ids: Vec<_> = Vec::new();
        for alias in &aliases {
            if primary_names.iter().any(|p| p == alias) {
                continue;
            }
            if self.registered_family_names.contains(alias) {
                continue;
            }
            let override_info = FontInfoOverride {
                family_name: Some(alias.as_str()),
                ..Default::default()
            };
            let extra = self
                .font_context
                .collection
                .register_fonts(blob.clone(), Some(override_info));
            for (id, _) in extra {
                alias_ids.push(id);
            }
            self.registered_family_names.push(alias.clone());
        }

        // Track the ids and re-SET the SansSerif chain in canonical order
        // (slices first, whole fonts after). Earlier registrations are never
        // discarded — every id lives on in the two Vecs — and whole fonts
        // always land at the tail, behind any slice registered later.
        for id in primary_ids.into_iter().chain(alias_ids) {
            if !self.whole_family_ids.contains(&id) {
                self.whole_family_ids.push(id);
            }
        }
        self.rebuild_sans_serif_chain();
        true
    }

    /// Register one font slice (spec 2026-10-13 §8.2).
    ///
    /// The slice gets the internal family name
    /// `__rwfs_<family_key>_<slice_id>`. `display_name` is passed only for
    /// a family's PRIMARY slice (the first registered): it anchors the
    /// family's display name for explicit run-family matching and the font
    /// picker, and claims the family — whole-font registrations of it are
    /// rejected from then on (slices own the family).
    ///
    /// Every slice registration REBUILDS the SansSerif fallback chain in
    /// canonical order (slices in arrival order, then whole fonts): the
    /// chain is what makes per-codepoint routing reach all slices of a
    /// family for runs with no declared family, and slices-first is what
    /// keeps a late-arriving slice from being shadowed by an
    /// earlier-registered whole font covering the same codepoints
    /// (fontique appends cannot reorder).
    ///
    /// Registrations are additionally recorded per family key: fontique
    /// resolves a named family to at most its best-match and default
    /// faces, so the family's later slices are unreachable through the
    /// display name alone — the shaper consults
    /// [`Self::slice_chain_after`] to try them before the global fallback.
    pub fn register_font_slice(
        &mut self,
        data: Vec<u8>,
        family_key: &str,
        slice_id: &str,
        display_name: Option<&str>,
    ) -> bool {
        let internal = format!("{INTERNAL_SLICE_FAMILY_PREFIX}{family_key}_{slice_id}");
        // Guard the boundary: an empty display name would register an
        // empty-string family (font-picker pollution); treat it as absent.
        let display = display_name.filter(|d| !d.is_empty());
        let names: Vec<&str> = match display {
            Some(display) => vec![internal.as_str(), display],
            None => vec![internal.as_str()],
        };

        // One Blob shared across all name registrations — `Blob::clone` is an
        // Arc clone, so no per-name byte copies of the (large) font data.
        let blob = parley::fontique::Blob::from(data);
        let mut any = false;
        for name in &names {
            let override_info = FontInfoOverride {
                family_name: Some(*name),
                ..Default::default()
            };
            let families = self
                .font_context
                .collection
                .register_fonts(blob.clone(), Some(override_info));
            if families.is_empty() {
                continue;
            }
            any = true;
            if !self.registered_family_names.iter().any(|n| n == name) {
                self.registered_family_names.push(name.to_string());
            }
            // Non-internal names anchor the family's display name — record
            // it so whole-font registrations of the same family are
            // filtered (see the guard in `register_font_data`).
            if !name.starts_with(INTERNAL_SLICE_FAMILY_PREFIX)
                && !self.slice_anchored_families.iter().any(|n| n == name)
            {
                self.slice_anchored_families.push((*name).to_string());
            }
            for (id, _) in &families {
                if !self.slice_family_ids.contains(id) {
                    self.slice_family_ids.push(*id);
                }
            }
        }
        if any {
            self.record_slice_chain(family_key, &internal, display);
            self.rebuild_sans_serif_chain();
        }
        any
    }

    /// Internal family names of `display`'s slices, in registration
    /// (arrival) order. Empty when `display` is not a slice-anchored
    /// family. The shaper inserts these right after the named family in a
    /// run's font stack, so chars covered by the family's own later slices
    /// shape from them BEFORE the global SansSerif fallback — where other
    /// families' earlier-registered slices would otherwise win the
    /// cross-family race.
    ///
    /// Alias-tolerant: both the query and the anchored display name
    /// canonicalize through [`canonical_slice_family`], so a run naming
    /// 宋体 finds the SimSun-anchored chain (and a custom manifest
    /// anchored under the localized name answers to "SimSun" alike).
    pub fn slice_chain_after(&self, display: &str) -> Vec<String> {
        let canonical = canonical_slice_family(display);
        let Some((_, entry)) = self.slice_chains.iter().find(|(_, entry)| {
            entry
                .display
                .as_deref()
                .is_some_and(|d| canonical_slice_family(d) == canonical)
        }) else {
            return Vec::new();
        };
        // Drop the anchor internal ONLY when the query names the anchored
        // display itself: fontique resolves that name to the anchor slice,
        // so re-listing it is redundant. An ALIAS query resolves nothing —
        // the anchor must stay in the chain or the anchor slice's chars
        // fall through to the global chain.
        let anchor_resolved = entry.display.as_deref() == Some(display);
        entry
            .internals
            .iter()
            .filter(|n| !(anchor_resolved && Some(n.as_str()) == entry.anchor_internal.as_deref()))
            .cloned()
            .collect()
    }

    /// Record the slice under its family key for the family-scoped chain.
    /// `internals` stays deduped (the runtime never re-registers a covered
    /// slice, but a defensive dedup keeps the chain clean); the first
    /// slice registered WITH a display name becomes the chain's anchor.
    fn record_slice_chain(&mut self, family_key: &str, internal: &str, display: Option<&str>) {
        let entry = match self
            .slice_chains
            .iter_mut()
            .find(|(key, _)| key == family_key)
        {
            Some((_, entry)) => entry,
            None => {
                self.slice_chains.push((
                    family_key.to_string(),
                    SliceFamilyChain {
                        display: None,
                        anchor_internal: None,
                        internals: Vec::new(),
                    },
                ));
                // The push above always extends the Vec; the `None` arm
                // is unreachable but kept total for the deny-set (no
                // unwrap/expect).
                match self.slice_chains.last_mut() {
                    Some((_, entry)) => entry,
                    None => return,
                }
            }
        };
        if !entry.internals.iter().any(|n| n == internal) {
            entry.internals.push(internal.to_string());
        }
        if display.is_some() && entry.display.is_none() {
            entry.display = display.map(str::to_string);
            entry.anchor_internal = Some(internal.to_string());
        }
    }

    /// Reset the SansSerif generic's registered-family list to the canonical
    /// order: slices in arrival order, then whole fonts. Fontique resolves
    /// `ours` before system families, so on native the system sans-serif set
    /// still follows as the final fallback.
    fn rebuild_sans_serif_chain(&mut self) {
        let ids = self
            .slice_family_ids
            .iter()
            .copied()
            .chain(self.whole_family_ids.iter().copied());
        self.font_context
            .collection
            .set_generic_families(GenericFamily::SansSerif, ids);
    }

    /// Names of font families registered via `register_font_data`,
    /// including localized aliases (e.g. both "SimSun" and "宋体").
    /// Does NOT include system fonts. Raw registry view: internal slice
    /// names (`__rwfs_*`) are listed too — public font-picker surfaces
    /// filter them (see [`INTERNAL_SLICE_FAMILY_PREFIX`]).
    pub fn registered_family_names(&self) -> &[String] {
        &self.registered_family_names
    }
}

/// Read the font's `name` table and collect every distinct family name
/// across all locales (e.g. en-US "SimSun" + zh-CN "宋体"). Includes the
/// English name too — the caller filters that out against the primary
/// names returned by `register_fonts`.
///
/// For .ttc (collections), iterates every face. Returns names in insertion
/// order with duplicates removed; empty on parse failure (best-effort).
pub(crate) fn collect_localized_family_aliases(data: &[u8]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |name: String| {
        if !name.is_empty() && !out.contains(&name) {
            out.push(name);
        }
    };

    let mut faces: Vec<FontRef<'_>> = Vec::new();
    if data.len() >= 4 && &data[..4] == b"ttcf" {
        if data.len() >= 12 {
            let num_fonts = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
            for i in 0..num_fonts {
                let off_idx = 12 + i * 4;
                if off_idx + 4 > data.len() {
                    break;
                }
                let offset = u32::from_be_bytes([
                    data[off_idx],
                    data[off_idx + 1],
                    data[off_idx + 2],
                    data[off_idx + 3],
                ]);
                if let Some(face) = FontRef::from_offset(data, offset) {
                    faces.push(face);
                }
            }
        }
    } else if let Some(face) = FontRef::from_index(data, 0) {
        faces.push(face);
    }

    for face in faces {
        for s in face.localized_strings() {
            let id = s.id();
            if id != StringId::Family && id != StringId::TypographicFamily {
                continue;
            }
            if !s.is_decodable() {
                continue;
            }
            let name: String = s.chars().collect();
            push(name);
        }
    }

    out
}

impl Default for ParleyFontContext {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for ParleyFontContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParleyFontContext").finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Determinism regression (convert spec §6.2): fontique's
    /// `register_fonts` returns families from a HashMap — random order
    /// per map instance. A multi-family blob (msyh.ttc: "Microsoft
    /// YaHei" + "Microsoft YaHei UI") must be recorded in a STABLE order,
    /// or the SansSerif fallback chain flips per process and identical
    /// conversions emit two different PDFs. Skip-when-absent on the
    /// git-ignored local fonts dir.
    #[test]
    fn multi_family_blob_records_deterministic_order() {
        let msyh = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../web-app/public/fonts/msyh.ttc");
        let Ok(bytes) = std::fs::read(&msyh) else {
            eprintln!("skipping: msyh.ttc not available");
            return;
        };
        let mut a = ParleyFontContext::new();
        let mut b = ParleyFontContext::new();
        assert!(a.register_font_data(bytes.clone()));
        assert!(b.register_font_data(bytes));
        assert_eq!(
            a.registered_family_names(),
            b.registered_family_names(),
            "same bytes must record families in the same order"
        );
    }

    #[test]
    fn test_parley_font_context_creation() {
        let ctx = ParleyFontContext::new();
        let _ = ctx;
    }

    #[test]
    fn test_parley_font_context_default() {
        let ctx = ParleyFontContext::default();
        let _ = ctx;
    }

    #[test]
    fn test_parley_font_context_access() {
        let mut ctx = ParleyFontContext::new();
        let _fc = ctx.context();
    }

    /// Registration must surface localized family aliases (e.g. "宋体")
    /// so .docx files written by Chinese Word can match the registered font.
    #[test]
    fn test_register_font_data_exposes_localized_aliases() {
        let Ok(bytes) = std::fs::read("../../crates/web-app/public/fonts/simsun.ttc") else {
            eprintln!("skipping: simsun.ttc not available");
            return;
        };
        let mut ctx = ParleyFontContext::new_no_system_fonts();
        assert!(ctx.register_font_data(bytes), "registration should succeed");
        let names = ctx.registered_family_names();
        assert!(
            names.iter().any(|n| n == "SimSun"),
            "expected English name 'SimSun' in {:?}",
            names
        );
        assert!(
            names.iter().any(|n| n == "宋体"),
            "expected localized alias '宋体' in {:?}",
            names
        );
        assert!(
            ctx.font_context.collection.family_id("宋体").is_some(),
            "'宋体' should resolve to a FamilyId"
        );
    }

    /// Slice precedence (spec 2026-10-13 §8.2): a whole-font registration
    /// whose name-table family is already slice-anchored is rejected — the
    /// bytes never reach fontique, no aliases join the picker list or the
    /// SansSerif chain, and the family stays slice-owned.
    #[test]
    fn test_whole_font_registration_yields_to_slice_anchored_family() {
        let Ok(bytes) = std::fs::read("../../crates/web-app/public/fonts/simsun.ttc") else {
            eprintln!("skipping: simsun.ttc not available");
            return;
        };
        let mut ctx = ParleyFontContext::new_no_system_fonts();
        // Slices first: the primary slice anchors the display name.
        assert!(ctx.register_font_slice(bytes.clone(), "simsun", "common-0", Some("SimSun")));
        // The whole font of the same family registers nothing.
        assert!(
            !ctx.register_font_data(bytes),
            "whole font must yield to the slice-anchored family"
        );
        assert!(
            !ctx.registered_family_names().iter().any(|n| n == "宋体"),
            "rejected whole font must not contribute aliases: {:?}",
            ctx.registered_family_names()
        );
    }

    /// Order independence of slice precedence: a whole font registered
    /// BEFORE the slices still counts once the family is anchored — later
    /// whole-font registrations of that family are filtered (the already
    /// registered one keeps rendering; fontique registration is
    /// append-only and cannot be undone retroactively).
    #[test]
    fn test_slice_anchor_filters_later_whole_font_registrations() {
        let Ok(bytes) = std::fs::read("../../crates/web-app/public/fonts/simsun.ttc") else {
            eprintln!("skipping: simsun.ttc not available");
            return;
        };
        let mut ctx = ParleyFontContext::new_no_system_fonts();
        assert!(
            ctx.register_font_data(bytes.clone()),
            "first whole-font registration is unaffected"
        );
        assert!(ctx.register_font_slice(bytes.clone(), "simsun", "common-0", Some("SimSun")));
        assert!(
            !ctx.register_font_data(bytes),
            "whole-font registration after anchoring must be filtered"
        );
    }

    /// On native (system fonts loaded), fontique's dwrite backend aliases
    /// localized family names. Verify "宋体" resolves.
    #[test]
    fn test_native_system_fonts_resolve_chinese_alias() {
        let mut ctx = ParleyFontContext::new();
        let id = ctx.font_context.collection.family_id("宋体");
        if let Some(id) = id {
            let name = ctx.font_context.collection.family_name(id);
            eprintln!("'宋体' resolves to family: {:?}", name);
        } else {
            eprintln!("skipping: '宋体' not in system fonts");
        }
    }

    /// Spike (headless-export plan Task 1): when a family name exists both
    /// as a memory-registered font and a system font, which source does
    /// fontique select?
    ///
    /// Setup: register times.ttf bytes (a memory blob) under the override
    /// family name "Arial" — a name that also exists as a Windows system
    /// family — then observe the winner at two levels:
    ///
    /// A. Name resolution: `family_id("Arial")` before vs after registration,
    ///    plus the data origin of every font in the resolved family
    ///    (`FontInfo::source().kind`: Memory = registered blob, Path =
    ///    system font file).
    /// B. Shaping: shape "Hello" naming family "Arial" through the crate's
    ///    own `TextShaper` on the SAME font context and compare the shaped
    ///    run's font bytes against the registered blob.
    ///
    /// The observed conclusion is recorded in
    /// docs/superpowers/plans/2026-10-14-headless-export.md ("实验结论").
    #[test]
    fn test_spike_registered_vs_system_same_family_priority() {
        use crate::font_loader::{FontLoader, FontSpec};
        use crate::text_shaper::{RunStyleInfo, TextShaper};
        use parley::fontique::SourceKind;

        let Ok(bytes) = std::fs::read("../../crates/web-app/public/fonts/times.ttf") else {
            eprintln!("skipping: times.ttf not available");
            return;
        };

        // Native loader: system font discovery ON, so "Arial" pre-exists as
        // a system family. Without a system "Arial" there is no collision to
        // observe — skip (e.g. on a CI machine without Arial).
        let mut loader = FontLoader::new();
        let Some(system_id) = loader
            .context()
            .font_context
            .collection
            .family_id("Arial")
            .map(|id| id.to_u64())
        else {
            eprintln!("skipping: no system 'Arial' family on this machine");
            return;
        };

        // Register the times.ttf bytes under the colliding family name.
        let blob = parley::fontique::Blob::from(bytes.clone());
        let registered_ids: Vec<u64> = {
            let collection = &mut loader.context().font_context.collection;
            collection
                .register_fonts(
                    blob,
                    Some(FontInfoOverride {
                        family_name: Some("Arial"),
                        ..Default::default()
                    }),
                )
                .iter()
                .map(|(id, _)| id.to_u64())
                .collect()
        };
        eprintln!("register_fonts returned family ids: {registered_ids:?}");

        // Probe A: which family does the name resolve to now, and where do
        // its fonts come from?
        let resolved_id = loader
            .context()
            .font_context
            .collection
            .family_id("Arial")
            .expect("Arial must resolve (system or registered)")
            .to_u64();
        eprintln!("family_id('Arial') before registration: {system_id} (system)");
        eprintln!("family_id('Arial') after registration:  {resolved_id}");

        let pfc = loader.context();
        let fcx = &mut pfc.font_context;
        let family = fcx
            .collection
            .family_by_name("Arial")
            .expect("resolved family info for 'Arial'");
        let origins: Vec<&str> = family
            .fonts()
            .iter()
            .map(|f| match f.source().kind {
                SourceKind::Memory(_) => "Memory (registered blob)",
                _ => "Path (system font file)",
            })
            .collect();
        eprintln!("resolved family '{}' fonts: {:?}", family.name(), origins);
        // The family's default font is what plain lookups shape with; verify
        // byte identity with the registered blob.
        let default_font = family.default_font().expect("family has a default font");
        let default_blob = default_font
            .load(Some(&mut fcx.source_cache))
            .expect("default font loads");
        let default_matches_blob = default_blob.data() == bytes.as_slice();
        eprintln!(
            "default font bytes == registered times.ttf bytes: {default_matches_blob} ({} B vs {} B)",
            default_blob.data().len(),
            bytes.len()
        );

        // Probe B: end-to-end shaping on the same font context.
        let mut shaper = TextShaper::new(loader);
        let spec = FontSpec::new("Arial", 400, false).with_size(16.0);
        let style = RunStyleInfo {
            byte_start: 0,
            byte_end: 5,
            font_size: Some(16.0),
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            font_family: Some(vec!["Arial".to_string()]),
        };
        let shaped = shaper.shape_text_with_styles("Hello", f32::MAX, &spec, &[style], &[]);
        let shaped_fonts: Vec<Vec<u8>> = shaped
            .layout
            .lines()
            .flat_map(|line| line.runs())
            .map(|run| run.font().data.data().to_vec())
            .collect();
        assert!(
            !shaped_fonts.is_empty(),
            "'Hello' must shape to at least one run"
        );
        for (i, font_bytes) in shaped_fonts.iter().enumerate() {
            eprintln!(
                "shaped run {i}: {} B, matches registered blob: {}",
                font_bytes.len(),
                font_bytes == &bytes
            );
        }
        let shaping_picks_registered = shaped_fonts.iter().all(|fb| fb == &bytes);

        // Verdict: registered wins iff name lookup switched to the registered
        // family AND shaping selected the registered bytes.
        let id_switched = resolved_id != system_id;
        eprintln!(
            "SPIKE RESULT: registered_wins={} (id_switched={id_switched}, default_blob={default_matches_blob}, shaping_blob={shaping_picks_registered})",
            id_switched && default_matches_blob && shaping_picks_registered
        );
    }
}
