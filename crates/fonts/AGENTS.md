# office-rs-fonts

> Auto-loaded when you work in this subtree. Cross-cutting rules live in the
> root `AGENTS.md`; font delivery channels, slice routing, the style-cascade
> font resolution and line boxes in `docs/agents/fonts.md`.

The font stack (layout redesign spec
`2026-12-18-layout-architecture-redesign-design.md` §3.8/§4), layer 1 beside
`rword-dom`. Its charter is **the Parley boundary**: font registration and
shaping touch Parley/fontique/swash only inside this crate — `rword-layout`
shapes through `TextShaper`/`ShapedLayout` here, and phase 3 drops `parley`
from the layout crate's Cargo.toml entirely (until then the wrap planner and
line read-back keep direct `parley::` sites, folded in phases 2–3;
`cargo xtask layers` machine-checks WORKSPACE edges only — an external dep
like `parley` in the Cargo.toml is invisible to it, enumerating that is
phase 3). It
moved here from `rword-layout` as a pure move (phase 1): `parley_font.rs`
(fontique context — whole-font and slice registration, localized aliases,
the SansSerif fallback chain), `font_loader.rs` (`FontLoader` / `FontSpec`),
`registry.rs` (the `FontRegistry` + the `FontRegistrar` seam with the
font-set epoch), `system_fonts.rs` (native font-directory scan),
`shaped_text.rs` (`shape_line` -> `ShapedText`: the owned cluster stream —
per-cluster advance/break flags/cluster-relative glyphs — the layout breaker
consumes; shaped at `f32::MAX` so Parley never wraps, soft-break
opportunities come from `unicode-linebreak`, spec §7.1),
`font_strip_bitmaps.rs` (the Vello 0.8 bitmap-strike workaround),
`text_shaper.rs` (`TextShaper` and the `RWORD_PHASE` registers), `glyph.rs`
(`Glyph` / `GlyphFont` / `GlyphRun` / `PreeditLayout` / `LabelLayout`).

- **No workspace dependency of any kind — dev-dependencies included.** A
  dev-dependency on `rword-layout` would be a layer-1 → layer-3 cycle; a
  test that must drive `ParleyLayoutEngine` therefore lives in the layout
  crate (`crates/layout/src/parley_font_tests.rs`), not here.
- **Single-instance ownership stays with the engine**: the crate draws the
  type and dependency boundary, not instance ownership — the layout engine
  holds the one `FontRegistry` (exposed to hosts as `&mut dyn
  FontRegistrar` via `LayoutEngine::fonts()`) and the one shaper slot.
  `FontRegistrar::font_epoch` bumps ONLY on successful registration; the
  engine's `lock_shaper()` compares epochs and rebuilds its shaper lazily,
  so refused bytes invalidate nothing.
- **wasm**: `system_fonts.rs` is `#[cfg]`-gated — `system_font_families()`
  is empty in the browser (no directory scan), hosts must register via
  `register_font_data`/`register_font_slice` before the first layout.
- `GlyphFont.data` is `Arc<Vec<u8>>` — never clone the inner bytes (OOM on
  wasm).
- `parley` sits in two mutually exclusive target tables (ohos gets it
  without the `system` feature), mirrored from `crates/layout/Cargo.toml`;
  change both tables together.
- Tests that read the web-app's git-ignored fonts
  (`../../crates/web-app/public/fonts/*.ttc`; the cwd of a unit test is this
  crate) skip when they are absent — a fresh worktree needs them copied in
  (docs/agents/commands.md §Dev-machine pitfalls).
- `rword-layout` re-exports this crate's root names and its `parley_font`
  / `font_loader` / `font_strip_bitmaps` / `text_shaper` module paths
  (`rword_layout::text_shaper::…`) until its consumers depend on it
  directly; new font API lands here first.
- `publish = false`: the publish surface is decided in phase 5 (spec §3.8).
- **Vertical text (phase 6b)**: `vertical.rs` shapes a `tbRl` line
  horizontally with `vert`/`vrt2` GSUB pushed as whole-line defaults (Parley
  0.8 forwards `StyleProperty::FontFeatures` to harfrust; there is no
  per-range feature application — vertical paragraphs have no horizontal
  runs, so whole-line is exact, ★ recorded per plan Task 0 Step 1) and tags
  every cluster `Upright`/`Rotated` by SCRIPT (`classify_vertical` — never
  by font coverage). `cluster.advance` under `shape_line_vertical` carries
  the VERTICAL advance (vmtx via swash `glyph_metrics().scale(size)`, else
  1 em — not swash's synthesized ascent+descent), so the layout breaker
  consumes the stream mode-agnostically; `VerticalInfo.v_origin` is the
  cell-top→baseline offset (VORG, else tsb+ymax, else hhea ascent).
  Classification of ambiguous characters (`〜`, `…`, `—`, curly quotes,
  halfwidth kana) is on the phase 6b WPS 对拍 list.

- **Math tables (phase 6c)**: `math_table.rs` reads the OpenType `MATH` table
  into owned data (`MathTable`: `MathConstants` + per-glyph italics
  correction / top-accent attachment / extended shape + vertical/horizontal
  `Construction`s + a full `cmap` char map). **read-fonts 0.47 is a direct
  dependency** — the spike ruled skrifa out (0.50 has no MATH API beyond raw
  table bytes) and hand-parsing out (read-fonts' generated `tables::math` is
  bounds-checked and ppem-aware). Values stay in font units; `MathConstants`
  carries `upem` and `scaled(font_size)` converts to px (the three
  percentage fields pass through unchanged; the `-1` script-percentage
  sentinel resolves to 70 %/50 %). `sources/NotoSansMath-Regular.otf`
  (v3.000, OFL) is the golden math font — shipped FULL: fontTools 4.65
  crashes subsetting this font's `MathVariants` closure, and
  `--no-subset-tables+=MATH` alone would leave the table referencing
  dropped/renumbered glyphs. Tests pin probed font facts
  (`math_table_tests.rs`).
