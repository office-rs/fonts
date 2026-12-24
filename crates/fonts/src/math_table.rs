//! The OpenType `MATH` table (layout redesign phase 6c Task 0): constants,
//! per-glyph italic correction / top-accent attachment / extended shape, and
//! vertical/horizontal glyph constructions, read into owned data.
//!
//! # Spike decision (recorded per plan Task 0 Step 1)
//!
//! **API**: skrifa 0.50 exposes no `MATH` API at all (its only `math` touch is
//! raw table bytes — wordcraft's `fonts/src/math.rs` extracts bytes through
//! skrifa and hand-parses). read-fonts 0.47 ships the generated
//! `tables::math` — constants (with a `MathConstant` enum and ppem-aware
//! device-table resolution), glyph info, variants and assemblies. This crate
//! reads through read-fonts into **owned** data, so `MathTable` has no font
//! lifetime; the ownership model follows wordcraft (hash maps per glyph kind,
//! constructions shared nothing).
//!
//! **Font**: Noto Sans Math v3.000 (OFL), `sources/NotoSansMath-Regular.otf`,
//! upem 1000. Font facts the tests pin (probed with fontTools 4.65):
//! `ScriptPercentScaleDown` 60, `ScriptScriptPercentScaleDown` 50,
//! `AxisHeight` 278, `FractionRuleThickness` 71, `MathLeading` 150,
//! `RadicalDegreeBottomRaisePercent` 56, `DelimitedSubFormulaMinHeight` =
//! `DisplayOperatorMinHeight` = 2300, `FractionNumeratorShiftUp` 529,
//! `FractionDenominatorShiftDown` 320, `SuperscriptShiftUp` 390,
//! `SubscriptShiftDown` 210, `SubSuperscriptGapMin` 160; U+221A (gid 3195)
//! has 6 vertical variants (advances 1057…2867, the tallest an extended
//! shape) and a 3-part assembly with one extender; U+0028 (gid 1864) has 13
//! variants plus an assembly; U+1D5BF (gid 87) italics correction 63; digits
//! have none; U+1D5AA (gid 14) top-accent attachment 340.
//!
//! **Subsetting**: the plan's recipe (`fontTools.subset …
//! --no-subset-tables+=MATH`) is NOT usable for this font, for two reasons
//! discovered in the spike: fontTools 4.65 crashes subsetting it
//! (`KeyError ('bar'/'arrowup', 'Coverage', 'MathVariants')`), and keeping
//! `MATH` out of the closure would leave it referencing dropped variant
//! glyphs with renumbered glyph ids (`--retain-gids` keeps the ids but not
//! the glyphs). The golden corpus therefore ships the **full** font
//! (498 KB — no CJK-scale size problem), MATH intact by construction.

use std::collections::{HashMap, HashSet};

use read_fonts::{tables::math::StretchAxis, FontRef, TableProvider};

/// One size variant of a glyph (font units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Variant {
    pub glyph_id: u32,
    /// Advance along the stretch direction.
    pub advance: f32,
}

/// One part of a glyph assembly (font units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub glyph_id: u32,
    pub start_connector: f32,
    pub end_connector: f32,
    pub full_advance: f32,
    pub extender: bool,
}

/// The size variants of a glyph plus its optional assembly (font units).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Construction {
    pub variants: Vec<Variant>,
    pub parts: Vec<Part>,
}

/// The `MathConstants` record. Length values are in **font units** — call
/// [`MathConstants::scaled`] to convert to px at a font size; the three
/// percentage fields pass through `scaled` unchanged.
///
/// Field names mirror the OpenType spec (read-fonts' accessors, snake-cased).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MathConstants {
    /// Units per em of the owning font (`head`); the scale `scaled` divides by.
    pub upem: f32,
    /// Percentages (or the -1 sentinel, resolved: this crate reads -1 as the
    /// 70 % / 50 % renderer defaults the spec suggests Word/TeX use).
    pub script_percent_scale_down: f32,
    pub script_script_percent_scale_down: f32,
    /// Font-unit lengths.
    pub delimited_sub_formula_min_height: f32,
    pub display_operator_min_height: f32,
    pub math_leading: f32,
    pub axis_height: f32,
    pub accent_base_height: f32,
    pub flattened_accent_base_height: f32,
    pub subscript_shift_down: f32,
    pub subscript_top_max: f32,
    pub subscript_baseline_drop_min: f32,
    pub superscript_shift_up: f32,
    pub superscript_shift_up_cramped: f32,
    pub superscript_bottom_min: f32,
    pub superscript_baseline_drop_max: f32,
    pub sub_superscript_gap_min: f32,
    pub superscript_bottom_max_with_subscript: f32,
    pub space_after_script: f32,
    pub upper_limit_gap_min: f32,
    pub upper_limit_baseline_rise_min: f32,
    pub lower_limit_gap_min: f32,
    pub lower_limit_baseline_drop_min: f32,
    pub stack_top_shift_up: f32,
    pub stack_top_display_style_shift_up: f32,
    pub stack_bottom_shift_down: f32,
    pub stack_bottom_display_style_shift_down: f32,
    pub stack_gap_min: f32,
    pub stack_display_style_gap_min: f32,
    pub stretch_stack_top_shift_up: f32,
    pub stretch_stack_bottom_shift_down: f32,
    pub stretch_stack_gap_above_min: f32,
    pub stretch_stack_gap_below_min: f32,
    pub fraction_numerator_shift_up: f32,
    pub fraction_numerator_display_style_shift_up: f32,
    pub fraction_denominator_shift_down: f32,
    pub fraction_denominator_display_style_shift_down: f32,
    pub fraction_numerator_gap_min: f32,
    pub fraction_num_display_style_gap_min: f32,
    pub fraction_rule_thickness: f32,
    pub fraction_denominator_gap_min: f32,
    pub fraction_denom_display_style_gap_min: f32,
    pub skewed_fraction_horizontal_gap: f32,
    pub skewed_fraction_vertical_gap: f32,
    pub overbar_vertical_gap: f32,
    pub overbar_rule_thickness: f32,
    pub overbar_extra_ascender: f32,
    pub underbar_vertical_gap: f32,
    pub underbar_rule_thickness: f32,
    pub underbar_extra_descender: f32,
    pub radical_vertical_gap: f32,
    pub radical_display_style_vertical_gap: f32,
    pub radical_rule_thickness: f32,
    pub radical_extra_ascender: f32,
    pub radical_kern_before_degree: f32,
    pub radical_kern_after_degree: f32,
    /// Percentage (`F2Dot14` in the table).
    pub radical_degree_bottom_raise_percent: f32,
}

impl MathConstants {
    /// The same constants in **px** at `font_size`: every font-unit length is
    /// multiplied by `font_size / upem`; the percentage fields are copied
    /// unchanged. (`upem` itself is copied through — scaling twice would be a
    /// bug; scale once at the layout boundary.)
    pub fn scaled(&self, font_size: f32) -> MathConstants {
        let factor = font_size / self.upem;
        let mut s = self.clone();
        for field in Self::unit_fields(&mut s) {
            *field *= factor;
        }
        s
    }

    /// Every font-unit field, as mutable references. The `upem` and the three
    /// percentage fields stay out.
    fn unit_fields(c: &mut MathConstants) -> Vec<&mut f32> {
        let MathConstants {
            upem: _,
            script_percent_scale_down: _,
            script_script_percent_scale_down: _,
            radical_degree_bottom_raise_percent: _,
            delimited_sub_formula_min_height,
            display_operator_min_height,
            math_leading,
            axis_height,
            accent_base_height,
            flattened_accent_base_height,
            subscript_shift_down,
            subscript_top_max,
            subscript_baseline_drop_min,
            superscript_shift_up,
            superscript_shift_up_cramped,
            superscript_bottom_min,
            superscript_baseline_drop_max,
            sub_superscript_gap_min,
            superscript_bottom_max_with_subscript,
            space_after_script,
            upper_limit_gap_min,
            upper_limit_baseline_rise_min,
            lower_limit_gap_min,
            lower_limit_baseline_drop_min,
            stack_top_shift_up,
            stack_top_display_style_shift_up,
            stack_bottom_shift_down,
            stack_bottom_display_style_shift_down,
            stack_gap_min,
            stack_display_style_gap_min,
            stretch_stack_top_shift_up,
            stretch_stack_bottom_shift_down,
            stretch_stack_gap_above_min,
            stretch_stack_gap_below_min,
            fraction_numerator_shift_up,
            fraction_numerator_display_style_shift_up,
            fraction_denominator_shift_down,
            fraction_denominator_display_style_shift_down,
            fraction_numerator_gap_min,
            fraction_num_display_style_gap_min,
            fraction_rule_thickness,
            fraction_denominator_gap_min,
            fraction_denom_display_style_gap_min,
            skewed_fraction_horizontal_gap,
            skewed_fraction_vertical_gap,
            overbar_vertical_gap,
            overbar_rule_thickness,
            overbar_extra_ascender,
            underbar_vertical_gap,
            underbar_rule_thickness,
            underbar_extra_descender,
            radical_vertical_gap,
            radical_display_style_vertical_gap,
            radical_rule_thickness,
            radical_extra_ascender,
            radical_kern_before_degree,
            radical_kern_after_degree,
        } = c;
        vec![
            delimited_sub_formula_min_height,
            display_operator_min_height,
            math_leading,
            axis_height,
            accent_base_height,
            flattened_accent_base_height,
            subscript_shift_down,
            subscript_top_max,
            subscript_baseline_drop_min,
            superscript_shift_up,
            superscript_shift_up_cramped,
            superscript_bottom_min,
            superscript_baseline_drop_max,
            sub_superscript_gap_min,
            superscript_bottom_max_with_subscript,
            space_after_script,
            upper_limit_gap_min,
            upper_limit_baseline_rise_min,
            lower_limit_gap_min,
            lower_limit_baseline_drop_min,
            stack_top_shift_up,
            stack_top_display_style_shift_up,
            stack_bottom_shift_down,
            stack_bottom_display_style_shift_down,
            stack_gap_min,
            stack_display_style_gap_min,
            stretch_stack_top_shift_up,
            stretch_stack_bottom_shift_down,
            stretch_stack_gap_above_min,
            stretch_stack_gap_below_min,
            fraction_numerator_shift_up,
            fraction_numerator_display_style_shift_up,
            fraction_denominator_shift_down,
            fraction_denominator_display_style_shift_down,
            fraction_numerator_gap_min,
            fraction_num_display_style_gap_min,
            fraction_rule_thickness,
            fraction_denominator_gap_min,
            fraction_denom_display_style_gap_min,
            skewed_fraction_horizontal_gap,
            skewed_fraction_vertical_gap,
            overbar_vertical_gap,
            overbar_rule_thickness,
            overbar_extra_ascender,
            underbar_vertical_gap,
            underbar_rule_thickness,
            underbar_extra_descender,
            radical_vertical_gap,
            radical_display_style_vertical_gap,
            radical_rule_thickness,
            radical_extra_ascender,
            radical_kern_before_degree,
            radical_kern_after_degree,
        ]
    }
}

/// A parsed `MATH` table, in font units, owned. `None`-returning
/// construction: a font without `MATH` parses to nothing; a malformed one
/// yields empty per-glyph data rather than a panic.
#[derive(Clone, Debug, Default)]
pub struct MathTable {
    constants: MathConstants,
    min_connector_overlap: f32,
    italics: HashMap<u32, f32>,
    top_accent: HashMap<u32, f32>,
    extended_shape: HashSet<u32>,
    vertical: HashMap<u32, Construction>,
    horizontal: HashMap<u32, Construction>,
    glyph_map: HashMap<char, u32>,
}

impl MathTable {
    /// The `MATH` data of a font, or `None` when the font (at `index`, for
    /// collections) has no `MATH` table or cannot be read at all.
    pub fn from_font(data: &[u8], index: u32) -> Option<Self> {
        let font = FontRef::from_index(data, index).ok()?;
        let math = font.math().ok()?;
        let upem = font.head().ok()?.units_per_em().max(16) as f32;

        let constants = Self::read_constants(&math, upem);
        let min_connector_overlap = math
            .math_variants()
            .map(|v| v.min_connector_overlap().to_u16() as f32)
            .unwrap_or(0.0);

        let mut italics = HashMap::new();
        let mut top_accent = HashMap::new();
        let mut extended_shape = HashSet::new();
        if let Ok(info) = math.math_glyph_info() {
            if let Some(Ok(corrections)) = info.math_italics_correction_info() {
                if let Ok(coverage) = corrections.coverage() {
                    for (i, glyph) in coverage.iter().enumerate() {
                        if let Some(record) = corrections.italics_correction().get(i) {
                            italics.insert(glyph.to_u32(), record.value().to_i16() as f32);
                        }
                    }
                }
            }
            if let Some(Ok(attachment)) = info.math_top_accent_attachment() {
                if let Ok(coverage) = attachment.top_accent_coverage() {
                    for (i, glyph) in coverage.iter().enumerate() {
                        if let Some(record) = attachment.top_accent_attachment().get(i) {
                            top_accent.insert(glyph.to_u32(), record.value().to_i16() as f32);
                        }
                    }
                }
            }
            if let Some(Ok(coverage)) = info.extended_shape_coverage() {
                extended_shape.extend(coverage.iter().map(|g| g.to_u32()));
            }
        }

        let mut vertical = HashMap::new();
        let mut horizontal = HashMap::new();
        if let Ok(variants) = math.math_variants() {
            if let Some(coverage) = variants.vert_glyph_coverage().and_then(|c| c.ok()) {
                for glyph in coverage.iter() {
                    if let Some(construction) =
                        variants.glyph_construction(glyph, StretchAxis::Vertical)
                    {
                        vertical.insert(glyph.to_u32(), read_construction(&construction));
                    }
                }
            }
            if let Some(coverage) = variants.horiz_glyph_coverage().and_then(|c| c.ok()) {
                for glyph in coverage.iter() {
                    if let Some(construction) =
                        variants.glyph_construction(glyph, StretchAxis::Horizontal)
                    {
                        horizontal.insert(glyph.to_u32(), read_construction(&construction));
                    }
                }
            }
        }

        let glyph_map = font
            .cmap()
            .ok()
            .and_then(|cmap| cmap.best_subtable())
            .map(|(_, _, subtable)| {
                // The full repertoire is small enough to copy eagerly; this
                // keeps MathTable owned and lookups allocation-free.
                subtable
                    .iter()
                    .filter_map(|(ch, glyph)| Some((char::from_u32(ch)?, glyph.to_u32())))
                    .collect()
            })
            .unwrap_or_default();

        Some(Self {
            constants,
            min_connector_overlap,
            italics,
            top_accent,
            extended_shape,
            vertical,
            horizontal,
            glyph_map,
        })
    }

    /// The `MathConstants` record in font units — call
    /// [`MathConstants::scaled`] for px.
    pub fn constants(&self) -> MathConstants {
        self.constants.clone()
    }

    /// `minConnectorOverlap` of the `MathVariants` table, in font units:
    /// how far assembly connectors must overlap when stacking parts.
    pub fn min_connector_overlap(&self) -> f32 {
        self.min_connector_overlap
    }

    /// The italics correction of a glyph in font units; 0 where the table
    /// does not cover it.
    pub fn italic_correction(&self, glyph_id: u32) -> f32 {
        self.italics.get(&glyph_id).copied().unwrap_or(0.0)
    }

    /// The horizontal position an accent sits above the glyph at, in font
    /// units; `None` where the table does not cover it.
    pub fn top_accent_attachment(&self, glyph_id: u32) -> Option<f32> {
        self.top_accent.get(&glyph_id).copied()
    }

    /// Whether the glyph is an extended shape: tall enough that a following
    /// script positions against its own height rather than the font's.
    pub fn is_extended_shape(&self, glyph_id: u32) -> bool {
        self.extended_shape.contains(&glyph_id)
    }

    /// Vertical size variants of a glyph, smallest first.
    pub fn vertical_variants(&self, glyph_id: u32) -> Vec<Variant> {
        self.vertical
            .get(&glyph_id)
            .map(|c| c.variants.clone())
            .unwrap_or_default()
    }

    /// Horizontal size variants of a glyph, smallest first.
    pub fn horizontal_variants(&self, glyph_id: u32) -> Vec<Variant> {
        self.horizontal
            .get(&glyph_id)
            .map(|c| c.variants.clone())
            .unwrap_or_default()
    }

    /// The parts of the glyph's vertical assembly (stretch stack), bottom to
    /// top; `None` when the glyph has no assembly.
    pub fn vertical_assembly(&self, glyph_id: u32) -> Option<Vec<Part>> {
        self.vertical.get(&glyph_id).map(|c| c.parts.clone())
    }

    /// The parts of the glyph's horizontal assembly, left to right; `None`
    /// when the glyph has no assembly.
    pub fn horizontal_assembly(&self, glyph_id: u32) -> Option<Vec<Part>> {
        self.horizontal.get(&glyph_id).map(|c| c.parts.clone())
    }

    /// The glyph id of `ch` in the font's `cmap`.
    pub fn glyph_index(&self, ch: char) -> Option<u32> {
        self.glyph_map.get(&ch).copied()
    }

    fn read_constants(math: &read_fonts::tables::math::Math<'_>, upem: f32) -> MathConstants {
        let Ok(c) = math.math_constants() else {
            // A MATH table without its constants subtable: fall back to the
            // documented defaults, zero lengths.
            return MathConstants {
                upem,
                script_percent_scale_down: 70.0,
                script_script_percent_scale_down: 50.0,
                radical_degree_bottom_raise_percent: 25.0,
                ..Default::default()
            };
        };
        // The -1 sentinel on the script percentages means "unspecified"; this
        // crate resolves it to the 70 % / 50 % defaults (see the field docs).
        let script_percent_scale_down = match c.script_percent_scale_down() {
            -1 => 70.0,
            v => v as f32,
        };
        let script_script_percent_scale_down = match c.script_script_percent_scale_down() {
            -1 => 50.0,
            v => v as f32,
        };
        let record = |field: &read_fonts::tables::math::MathValueRecord| field.value().to_i16() as f32;
        MathConstants {
            upem,
            script_percent_scale_down,
            script_script_percent_scale_down,
            delimited_sub_formula_min_height: c.delimited_sub_formula_min_height().to_u16() as f32,
            display_operator_min_height: c.display_operator_min_height().to_u16() as f32,
            math_leading: record(c.math_leading()),
            axis_height: record(c.axis_height()),
            accent_base_height: record(c.accent_base_height()),
            flattened_accent_base_height: record(c.flattened_accent_base_height()),
            subscript_shift_down: record(c.subscript_shift_down()),
            subscript_top_max: record(c.subscript_top_max()),
            subscript_baseline_drop_min: record(c.subscript_baseline_drop_min()),
            superscript_shift_up: record(c.superscript_shift_up()),
            superscript_shift_up_cramped: record(c.superscript_shift_up_cramped()),
            superscript_bottom_min: record(c.superscript_bottom_min()),
            superscript_baseline_drop_max: record(c.superscript_baseline_drop_max()),
            sub_superscript_gap_min: record(c.sub_superscript_gap_min()),
            superscript_bottom_max_with_subscript: record(c.superscript_bottom_max_with_subscript()),
            space_after_script: record(c.space_after_script()),
            upper_limit_gap_min: record(c.upper_limit_gap_min()),
            upper_limit_baseline_rise_min: record(c.upper_limit_baseline_rise_min()),
            lower_limit_gap_min: record(c.lower_limit_gap_min()),
            lower_limit_baseline_drop_min: record(c.lower_limit_baseline_drop_min()),
            stack_top_shift_up: record(c.stack_top_shift_up()),
            stack_top_display_style_shift_up: record(c.stack_top_display_style_shift_up()),
            stack_bottom_shift_down: record(c.stack_bottom_shift_down()),
            stack_bottom_display_style_shift_down: record(c.stack_bottom_display_style_shift_down()),
            stack_gap_min: record(c.stack_gap_min()),
            stack_display_style_gap_min: record(c.stack_display_style_gap_min()),
            stretch_stack_top_shift_up: record(c.stretch_stack_top_shift_up()),
            stretch_stack_bottom_shift_down: record(c.stretch_stack_bottom_shift_down()),
            stretch_stack_gap_above_min: record(c.stretch_stack_gap_above_min()),
            stretch_stack_gap_below_min: record(c.stretch_stack_gap_below_min()),
            fraction_numerator_shift_up: record(c.fraction_numerator_shift_up()),
            fraction_numerator_display_style_shift_up: record(
                c.fraction_numerator_display_style_shift_up(),
            ),
            fraction_denominator_shift_down: record(c.fraction_denominator_shift_down()),
            fraction_denominator_display_style_shift_down: record(
                c.fraction_denominator_display_style_shift_down(),
            ),
            fraction_numerator_gap_min: record(c.fraction_numerator_gap_min()),
            fraction_num_display_style_gap_min: record(c.fraction_num_display_style_gap_min()),
            fraction_rule_thickness: record(c.fraction_rule_thickness()),
            fraction_denominator_gap_min: record(c.fraction_denominator_gap_min()),
            fraction_denom_display_style_gap_min: record(c.fraction_denom_display_style_gap_min()),
            skewed_fraction_horizontal_gap: record(c.skewed_fraction_horizontal_gap()),
            skewed_fraction_vertical_gap: record(c.skewed_fraction_vertical_gap()),
            overbar_vertical_gap: record(c.overbar_vertical_gap()),
            overbar_rule_thickness: record(c.overbar_rule_thickness()),
            overbar_extra_ascender: record(c.overbar_extra_ascender()),
            underbar_vertical_gap: record(c.underbar_vertical_gap()),
            underbar_rule_thickness: record(c.underbar_rule_thickness()),
            underbar_extra_descender: record(c.underbar_extra_descender()),
            radical_vertical_gap: record(c.radical_vertical_gap()),
            radical_display_style_vertical_gap: record(c.radical_display_style_vertical_gap()),
            radical_rule_thickness: record(c.radical_rule_thickness()),
            radical_extra_ascender: record(c.radical_extra_ascender()),
            radical_kern_before_degree: record(c.radical_kern_before_degree()),
            radical_kern_after_degree: record(c.radical_kern_after_degree()),
            radical_degree_bottom_raise_percent: c.radical_degree_bottom_raise_percent() as f32,
        }
    }
}

fn read_construction(construction: &read_fonts::tables::math::MathGlyphConstruction<'_>) -> Construction {
    let variants = construction
        .math_glyph_variant_records()
        .iter()
        .map(|r| Variant {
            glyph_id: r.variant_glyph().to_u32(),
            advance: r.advance_measurement().to_u16() as f32,
        })
        .collect();
    let parts = construction
        .glyph_assembly()
        .and_then(|a| a.ok())
        .map(|assembly| {
            assembly
                .part_records()
                .iter()
                .map(|p| Part {
                    glyph_id: p.glyph_id().to_u32(),
                    start_connector: p.start_connector_length().to_u16() as f32,
                    end_connector: p.end_connector_length().to_u16() as f32,
                    full_advance: p.full_advance().to_u16() as f32,
                    extender: p.part_flags().contains(read_fonts::tables::math::PartFlags::EXTENDER_FLAG),
                })
                .collect()
        })
        .unwrap_or_default();
    Construction { variants, parts }
}
