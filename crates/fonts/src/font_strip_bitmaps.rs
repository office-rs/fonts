//! Strip bitmap-strike tables from OpenType font blobs.
//!
//! ## TODO — delete this module once Vello fixes its bitmap-strike handling.
//!
//! This is a **workaround for Vello 0.8**, not a font-data fix. Calibri's
//! EBDT/EBLC tables are perfectly valid OpenType; a correct renderer should
//! either pick outlines for ppem values without a matching strike, or fall
//! back to outlines when a bitmap's dimensions are degenerate. When Vello
//! grows that behavior (any of: `glyph_for_size` returning None for
//! out-of-range ppem, dimension-aware bitmap fallback, or an opt-out flag
//! on `DrawGlyphs`), delete this module and the two callers in
//! `parley_layout.rs` (`GlyphRun` and list marker construction).
//!
//! Track upstream at <https://github.com/linebender/vello/issues>.
//!
//! ## Why
//!
//! Vello 0.8's glyph rendering path branches on whether a font contains
//! bitmap strikes (EBDT/EBLC, CBDT/CBLC, sbix). If any are present, Vello
//! takes the `try_draw_colr` path which, for each glyph, asks skrifa
//! `bitmap_strikes.glyph_for_size(ppem, gid)` and prefers a bitmap glyph
//! over the outline. For Calibri (Bold), the EBDT strikes only cover
//! ppem 12..=19, but `glyph_for_size` happily returns the nearest strike
//! even when the requested ppem is much larger (e.g. ppem=29 → it picks
//! the ppem=19 strike). The resulting BitmapData often has degenerate
//! width/height pairs (one or both zero) which Vello renders as
//! zero-area images — i.e. invisible glyphs.
//!
//! Removing the bitmap tables forces Vello onto the outline path, which
//! works correctly. Outline rendering at large sizes is the right choice
//! anyway — Vello has no bitmap-strike support at non-strike sizes.
//!
//! ## How
//!
//! The SFNT table directory at the start of a font file maps 4-byte
//! tags (`EBDT`, `EBLC`, etc.) to (offset, length, checksum) records.
//! Rather than rebuild the whole font (which would require recomputing
//! table directory checksums and head.checksumAdjustment), we just
//! rename the tags we want to disable by clearing their first byte.
//!
//! Vello's lookup via skrifa goes through `font.bitmap_strikes()`, which
//! checks for the standard tag values. With those tags broken, skrifa
//! returns an empty BitmapStrikes, and Vello falls back to the outline
//! rendering path.
//!
//! For .ttc collections (header tag `ttcf`), we walk every face's table
//! directory; each face contains its own directory at a different offset.
//!
//! This is a best-effort patch: if the byte layout doesn't match what
//! we expect (corrupt font, future format), we return the original bytes
//! unmodified. The caller must handle this transparently.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Tags of bitmap-strike tables that confuse Vello at large rendering sizes.
const BITMAP_TABLE_TAGS: &[&[u8; 4]] = &[
    b"EBDT", b"EBLC", b"EBSC", // monochrome
    b"CBDT", b"CBLC", // color
    b"sbix", // Apple bitmap
];

/// Walk an SFNT table directory at `dir_offset` in `data`, NEUTERING the
/// tag of any bitmap-strike table by clearing its first byte.
fn neuter_bitmap_tags_in_directory(data: &mut [u8], dir_offset: usize) -> Option<()> {
    // SFNT offset table: u32 sfntVersion, u16 numTables, u16 searchRange,
    // u16 entrySelector, u16 rangeShift = 12 bytes
    let num_tables_off = dir_offset.checked_add(4)?;
    if num_tables_off + 2 > data.len() {
        return None;
    }
    let num_tables = u16::from_be_bytes([data[num_tables_off], data[num_tables_off + 1]]) as usize;

    let records_off = dir_offset.checked_add(12)?;
    // Each table record: 16 bytes (u32 tag, u32 checksum, u32 offset, u32 length)
    if records_off + num_tables * 16 > data.len() {
        return None;
    }
    for i in 0..num_tables {
        let tag_off = records_off + i * 16;
        let tag = &data[tag_off..tag_off + 4];
        if BITMAP_TABLE_TAGS.iter().any(|t| &t[..] == tag) {
            // Clear the first byte — no valid OpenType tag starts with \0.
            // skrifa's table_provider then can't find the table, so
            // bitmap_strikes() returns empty.
            data[tag_off] = 0;
        }
    }
    Some(())
}

/// Returns a copy of `data` with EBDT/EBLC/CBDT/CBLC/sbix tags neutered.
/// Returns the original (cloned) bytes if the font layout looks malformed
/// or has no bitmap tables to remove.
fn strip_bitmap_strike_tables_uncached(data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    if out.len() < 4 {
        return out;
    }

    if &out[..4] == b"ttcf" {
        // TTC: u32 tag, u32 version, u32 numFonts, [u32; numFonts] offsets
        if out.len() < 12 {
            return out;
        }
        let num_fonts = u32::from_be_bytes([out[8], out[9], out[10], out[11]]) as usize;
        let offsets_start = 12;
        if offsets_start + num_fonts * 4 > out.len() {
            return out;
        }
        // Collect offsets first so we can iterate the directory mutably.
        let offsets: Vec<u32> = (0..num_fonts)
            .map(|i| {
                let o = offsets_start + i * 4;
                u32::from_be_bytes([out[o], out[o + 1], out[o + 2], out[o + 3]])
            })
            .collect();
        for off in offsets {
            // Best effort — ignore individual failures.
            let _ = neuter_bitmap_tags_in_directory(&mut out, off as usize);
        }
    } else {
        // Single-face TTF/OTF: directory starts at offset 0.
        let _ = neuter_bitmap_tags_in_directory(&mut out, 0);
    }
    out
}

/// Cache of stripped font blobs, keyed by the original blob pointer.
///
/// Layout produces a fresh `peniko::Blob` clone for each fragment; clones
/// share both the underlying allocation and the blob id (`Blob::clone`), so
/// keying the cache by `(ptr addr, len)` and handing out CLONES of one
/// cached `Blob` keeps a single allocation + id per font face (one ~1.6 MB
/// allocation per font, not per fragment). The shared id is load-bearing:
/// `compare::font_data_eq` short-circuits identical ids, and its content
/// hash memoization is keyed by id — per-fragment `Blob::new` calls would
/// mint a fresh id per fragment and force a full multi-MB hash each.
type StripCache = Mutex<HashMap<(usize, usize), peniko::Blob<u8>>>;

fn cache() -> &'static StripCache {
    static CACHE: OnceLock<StripCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Returns a (cached) blob with bitmap-strike tables neutered.
///
/// Equality is identified by `(data.as_ptr() addr, data.len())`. Repeated
/// calls with the same Arc-shared blob return clones of the same stripped
/// `Blob` — sharing the allocation and the id.
pub fn strip_bitmap_strike_tables(data: &[u8]) -> peniko::Blob<u8> {
    let key = (data.as_ptr() as usize, data.len());
    // The strip cache mutex only guards a HashMap swap; a poisoned lock
    // cannot corrupt the cache (entries are immutable after insert) —
    // recover instead of unwrapping so a panic elsewhere degrades caching,
    // not the process.
    let mut guard = match cache().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    if let Some(existing) = guard.get(&key) {
        return existing.clone();
    }
    let stripped = peniko::Blob::new(Arc::new(strip_bitmap_strike_tables_uncached(data)));
    guard.insert(key, stripped.clone());
    stripped
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify that calibrib.ttf has EBDT/EBLC tables before stripping and
    /// none after — this is the case that triggers the original bug.
    #[test]
    fn test_calibri_bold_bitmap_tags_neutered() {
        let Ok(data) = std::fs::read("C:/Windows/Fonts/calibrib.ttf") else {
            eprintln!("skip: calibrib.ttf not available");
            return;
        };
        // Verify EBDT/EBLC are present before
        let has_table = |bytes: &[u8], tag: &[u8; 4]| -> bool {
            if bytes.len() < 14 {
                return false;
            }
            let n = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
            for i in 0..n {
                let o = 12 + i * 16;
                if o + 4 > bytes.len() {
                    return false;
                }
                if &bytes[o..o + 4] == &tag[..] {
                    return true;
                }
            }
            false
        };

        assert!(has_table(&data, b"EBDT"), "Calibri Bold should have EBDT");
        assert!(has_table(&data, b"EBLC"), "Calibri Bold should have EBLC");

        let stripped = strip_bitmap_strike_tables(&data);
        assert_eq!(
            stripped.as_ref().len(),
            data.len(),
            "size should not change"
        );
        assert!(
            !has_table(stripped.as_ref(), b"EBDT"),
            "EBDT should be neutered"
        );
        assert!(
            !has_table(stripped.as_ref(), b"EBLC"),
            "EBLC should be neutered"
        );

        // Sanity-check via swash: font still parses
        let face =
            swash::FontRef::from_index(stripped.as_ref(), 0).expect("stripped font still parses");
        assert!(face.charmap().map('M') as u32 != 0, "cmap still works");
    }

    /// Stripping a non-OpenType blob should not panic.
    #[test]
    fn test_strip_invalid_blob() {
        let bytes = vec![0u8; 10];
        let out = strip_bitmap_strike_tables(&bytes);
        assert_eq!(out.as_ref(), &bytes[..]);
    }

    /// The cache should return id-sharing clones for the same (ptr, len).
    #[test]
    fn test_strip_cache_dedups() {
        let bytes: Vec<u8> = (0..1000).map(|i| (i % 256) as u8).collect();
        let a = strip_bitmap_strike_tables(&bytes);
        let b = strip_bitmap_strike_tables(&bytes);
        assert!(
            a.id() == b.id(),
            "second call should share the cached blob id"
        );
        assert_eq!(a.as_ref(), b.as_ref(), "clones carry identical bytes");
    }
}
