//! Word shaping: the shared per-word re-shaping pipeline used by both the
//! single-box wrap path and the chain distributor, plus the resolved-span
//! carriers, shared metrics, glyph conversion, and the font weight/family/
//! vertical-align resolvers the whole module depends on.

use std::collections::{BTreeMap, BTreeSet};

use zenith_core::{
    Diagnostic, FontProvider, FontSource, FontStyle, PropertyValue, ResolvedToken, ResolvedValue,
};
use zenith_layout::{
    FontFeature, ShapeRequest, TextDirection, TextLayoutEngine, ZenithGlyphRun, base_level,
};

use crate::ir::{Color, SceneCommand, SceneGlyph};

use super::super::util::resolve_property_dimension_px;
use super::bidi::{
    ParagraphLevels, break_pieces, is_breakable_whitespace, shape_leveled, split_whitespace_indexed,
};
use super::ctx::{NodeShape, ShapeEnv};

/// The bundled monospace family used for `code` spans and the `code` node.
pub(in crate::compile) const CODE_MONO_FAMILY: &str = "Noto Sans Mono";
/// The always-embedded proportional default family.
const SANS_FAMILY: &str = "Noto Sans";

/// Default background color for inline `code` spans: a light neutral gray
/// (#F0F0F0). Internal only — no author token required.
pub(in crate::compile) const CODE_BG: Color = Color::srgb(240, 240, 240, 255);

/// Default color for `link` spans: conventional link blue (#0066CC). Applied
/// only when the span has no explicit `fill`. Internal only.
pub(in crate::compile) const LINK_COLOR: Color = Color::srgb(0, 102, 204, 255);

/// A re-shaped word plus the visual attributes inherited from its source span.
///
/// A word may shape to multiple font-runs (per-glyph fallback) and to several
/// bidi pieces. `runs` lists the pieces in logical order, each piece's runs in
/// visual order. `advance` is their summed width.
pub(in crate::compile) struct WordToken {
    pub(in crate::compile) runs: Vec<ZenithGlyphRun>,
    /// The bidi level of each run, parallel to `runs`. Consecutive runs of one
    /// level form one piece. See [`super::bidi`].
    pub(in crate::compile) run_levels: Vec<u8>,
    pub(in crate::compile) advance: f64,
    pub(in crate::compile) color: Color,
    pub(in crate::compile) underline: bool,
    pub(in crate::compile) strikethrough: bool,
    /// Per-span highlight background color. `None` = no highlight (byte-identical
    /// to a span without it); `Some(c)` causes a background FillRect to be
    /// emitted behind the glyph run by the emit path.
    pub(in crate::compile) highlight: Option<Color>,
    /// `true` when this word was shaped from a `code=#true` span. Causes a
    /// `CODE_BG` background FillRect to be emitted behind the glyph run.
    pub(in crate::compile) code: bool,
    /// Hyperlink URL from a `link="…"` span. `None` = no link. Drives the link
    /// color + underline during resolution and is threaded onto the emitted
    /// `DrawGlyphRun` so the PDF backend can emit a clickable `/Link` annotation.
    pub(in crate::compile) link: Option<String>,
    /// Super/subscript baseline shift in pixels (negative = up; 0 = baseline).
    /// Applied per-glyph-run by [`super::emit::emit_lines`] on top of the line
    /// baseline.
    pub(in crate::compile) baseline_dy: f64,
    /// Inter-word gap before this word when it follows another word on the same
    /// line. Ignored for line-opening words and glued boundaries.
    pub(in crate::compile) gap_before_px: f64,
    /// The bidi level of the whitespace before this word. It orders the gap
    /// among the line's pieces.
    pub(in crate::compile) gap_level: u8,
    /// `true` when this word was source-adjacent to the PREVIOUS word with NO
    /// whitespace between them (e.g. a bold span `"24%"` immediately followed by
    /// a plain span `","` in the source). A glued word contributes ONLY its own
    /// advance to the line width — no preceding inter-word space — and its x is
    /// the previous word's end. The overwhelmingly common case (words separated
    /// by real whitespace, within a span or across whitespace-bounded spans) has
    /// `glued = false`, which is byte-identical to the historical behaviour.
    pub(in crate::compile) glued: bool,
    /// The exact source text this word was shaped from, plus the weight/style/
    /// size needed to RE-shape a hyphenated fragment of it. Used ONLY by the
    /// optional hyphenation path in [`super::pack::pack_lines`]; the non-hyphenate
    /// path never reads it, so default-off packing is byte-identical. `paragraph`
    /// is the 0-based paragraph index this word belongs to (newline-separated
    /// source), consumed by widow/orphan control in the chain distributor.
    pub(in crate::compile) src: WordSource,
}

/// The source text + shaping attributes a [`WordToken`] was produced from, so a
/// hyphenated fragment can be deterministically re-shaped with identical style.
#[derive(Clone)]
pub(in crate::compile) struct WordSource {
    pub(in crate::compile) text: String,
    /// The bidi level of each byte of `text`, resolved in its paragraph. A
    /// fragment reshapes with its slice. Empty reads as the base level.
    pub(in crate::compile) levels: Vec<u8>,
    pub(in crate::compile) weight: u16,
    pub(in crate::compile) style: FontStyle,
    pub(in crate::compile) font_size: f32,
    pub(in crate::compile) letter_spacing_px: f32,
    pub(in crate::compile) features: Vec<FontFeature>,
    /// 0-based paragraph index (each `\n` in the source starts a new paragraph).
    pub(in crate::compile) paragraph: usize,
    /// When this token is a hyphenation fragment, the ORIGINAL unsplit word it
    /// came from, with `true` for the head (`fragment-`) and `false` for the
    /// tail. The chain distributor uses this to MERGE an adjacent head+tail back
    /// into the original word before re-wrapping it in the next box, so a
    /// fragment is never hyphenated twice. `None` for an ordinary word.
    pub(in crate::compile) hyphen_part: Option<(String, bool)>,
}

/// Shared font metrics captured from the first successfully shaped word.
#[derive(Clone, Copy, Default)]
pub(in crate::compile) struct WordMetrics {
    pub(in crate::compile) ascent: f64,
    pub(in crate::compile) line_height: f64,
    pub(in crate::compile) space_advance: f64,
}

/// A span already resolved to color/decoration/weight/style, ready for the
/// per-word re-shaping the wrap + chain paths perform. Mirrors the private
/// `ShapedSpan` fields the wrap path consumes.
pub(in crate::compile) struct ResolvedSpan {
    pub(in crate::compile) text: String,
    pub(in crate::compile) color: Color,
    pub(in crate::compile) underline: bool,
    pub(in crate::compile) strikethrough: bool,
    /// Per-span highlight background color (`None` = no highlight).
    pub(in crate::compile) highlight: Option<Color>,
    /// `true` when this span was authored with `code=#true`. The shaper
    /// switches the family to [`CODE_MONO_FAMILY`] and the emit path emits
    /// a [`CODE_BG`] background rect (like highlight but fixed color).
    pub(in crate::compile) code: bool,
    /// Hyperlink URL (`None` = no link). Carried through to [`WordToken`] and
    /// onto the emitted `DrawGlyphRun` for the PDF `/Link` annotation.
    pub(in crate::compile) link: Option<String>,
    pub(in crate::compile) weight: u16,
    pub(in crate::compile) style: FontStyle,
    /// The span's OWN font size (reduced for super/subscript). When equal to the
    /// shared node size, shaping is byte-identical to the size-less form.
    pub(in crate::compile) font_size: f32,
    /// Super/subscript baseline shift in pixels (negative = up; 0 = baseline).
    pub(in crate::compile) baseline_dy: f64,
    /// Additional letter spacing inserted between adjacent shaped glyphs.
    pub(in crate::compile) letter_spacing_px: f32,
    /// Validated OpenType feature requests for this span. Empty keeps default
    /// shaping behavior.
    pub(in crate::compile) features: Vec<FontFeature>,
}

pub(in crate::compile) fn resolve_font_features(
    raw: Option<&str>,
    diagnostics: &mut Vec<Diagnostic>,
    node_id: &str,
    span: Option<zenith_core::Span>,
) -> Vec<FontFeature> {
    let Some(raw) = raw else {
        return Vec::new();
    };

    let mut features = Vec::new();
    for item in raw.split(',') {
        let spec = item.trim();
        if spec.is_empty() {
            continue;
        }
        let (tag, value) = match spec.split_once('=') {
            Some((tag, value_raw)) => {
                let value_trimmed = value_raw.trim();
                match value_trimmed.parse::<u32>() {
                    Ok(value) => (tag.trim(), value),
                    Err(_) => {
                        diagnostics.push(Diagnostic::warning(
                            "font.invalid_feature",
                            format!(
                                "text node '{node_id}' has OpenType feature '{spec}' with a non-u32 value"
                            ),
                            span,
                            Some(node_id.to_owned()),
                        ));
                        continue;
                    }
                }
            }
            None => (spec, 1),
        };

        match FontFeature::new(tag, value) {
            Some(feature) => features.push(feature),
            None => diagnostics.push(Diagnostic::warning(
                "font.invalid_feature",
                format!(
                    "text node '{node_id}' has OpenType feature tag '{tag}', expected exactly four ASCII bytes"
                ),
                span,
                Some(node_id.to_owned()),
            )),
        }
    }

    features
}

pub(in crate::compile) fn resolve_font_feature_set(
    raw_features: Option<&str>,
    raw_alternates: Option<&str>,
    diagnostics: &mut Vec<Diagnostic>,
    node_id: &str,
    span: Option<zenith_core::Span>,
) -> Vec<FontFeature> {
    let mut features = resolve_font_features(raw_features, diagnostics, node_id, span);
    if let Some(raw_alternates) = raw_alternates {
        features.extend(resolve_font_alternates(
            raw_alternates,
            diagnostics,
            node_id,
            span,
        ));
    }

    features
}

pub(in crate::compile) fn resolve_span_font_feature_set(
    node_features: &[FontFeature],
    span_features: Option<&str>,
    span_alternates: Option<&str>,
    diagnostics: &mut Vec<Diagnostic>,
    node_id: &str,
    span: Option<zenith_core::Span>,
) -> Vec<FontFeature> {
    let mut features = node_features.to_vec();
    features.extend(resolve_font_features(
        span_features,
        diagnostics,
        node_id,
        span,
    ));
    if let Some(raw_alternates) = span_alternates {
        features.extend(resolve_font_alternates(
            raw_alternates,
            diagnostics,
            node_id,
            span,
        ));
    }
    features
}

fn resolve_font_alternates(
    raw: &str,
    diagnostics: &mut Vec<Diagnostic>,
    node_id: &str,
    span: Option<zenith_core::Span>,
) -> Vec<FontFeature> {
    let mut features = Vec::new();

    for item in raw.split(',') {
        let spec = item.trim();
        if spec.is_empty() {
            continue;
        }
        let alternate = match zenith_core::parse_font_alternate_spec(spec) {
            Ok(alternate) => alternate,
            Err(err) => {
                diagnostics.push(Diagnostic::warning(
                    "font.invalid_feature",
                    format!(
                        "text node '{node_id}' has OpenType alternate '{}': {}",
                        err.spec, err.message
                    ),
                    span,
                    Some(node_id.to_owned()),
                ));
                continue;
            }
        };
        if let Some(feature) = FontFeature::new(&alternate.tag, alternate.value) {
            features.push(feature);
        }
    }

    features
}

pub(in crate::compile) fn resolve_letter_spacing(
    prop: Option<&PropertyValue>,
    resolved: &BTreeMap<String, ResolvedToken>,
) -> f32 {
    resolve_property_dimension_px(prop, resolved, 0.0) as f32
}

/// Emit a `font.glyph_missing` warning for `node_id` when `missing` is
/// non-empty. Shared by the NOWRAP pass-1 loop and [`shape_words`] so the
/// format string and `Diagnostic` construction live in exactly one place.
pub(in crate::compile) fn emit_glyph_missing(
    diagnostics: &mut Vec<Diagnostic>,
    node_id: &str,
    span: Option<zenith_core::Span>,
    missing: &BTreeSet<char>,
) {
    if missing.is_empty() {
        return;
    }
    let chars_desc = missing
        .iter()
        .map(|&c| format!("'{}' (U+{:04X})", c, c as u32))
        .collect::<Vec<_>>()
        .join(", ");
    let mut hints: BTreeSet<&'static str> = BTreeSet::new();
    for &c in missing {
        if let Some(hint) = missing_script_hint(c) {
            hints.insert(hint);
        }
    }
    let hint_suffix = if hints.is_empty() {
        String::new()
    } else {
        format!(
            "; hint: {}",
            hints.into_iter().collect::<Vec<_>>().join(", ")
        )
    };
    diagnostics.push(Diagnostic::warning(
        "font.glyph_missing",
        format!(
            "text node '{node_id}' contains character(s) with no glyph in any registered font: \
             {chars_desc}{hint_suffix}"
        ),
        span,
        Some(node_id.to_owned()),
    ));
}

fn missing_script_hint(ch: char) -> Option<&'static str> {
    match ch as u32 {
        0x0900..=0x097F | 0xA8E0..=0xA8FF => Some(
            "Devanagari (enable zenith-fonts-fallback/embed-indic or supply Noto Sans Devanagari)",
        ),
        0x0980..=0x09FF => {
            Some("Bengali (enable zenith-fonts-fallback/embed-indic or supply Noto Sans Bengali)")
        }
        0x0E00..=0x0E7F => {
            Some("Thai (enable zenith-fonts-fallback/embed-sea or supply Noto Sans Thai)")
        }
        0x0E80..=0x0EFF => {
            Some("Lao (enable zenith-fonts-fallback/embed-sea or supply Noto Sans Lao)")
        }
        0x1000..=0x109F | 0xAA60..=0xAA7F => {
            Some("Myanmar (enable zenith-fonts-fallback/embed-sea or supply Noto Sans Myanmar)")
        }
        0x1780..=0x17FF | 0x19E0..=0x19FF => {
            Some("Khmer (enable zenith-fonts-fallback/embed-sea or supply Noto Sans Khmer)")
        }
        0x0B80..=0x0BFF => {
            Some("Tamil (enable zenith-fonts-fallback/embed or supply Noto Sans Tamil)")
        }
        0x0600..=0x06FF | 0x0750..=0x077F => {
            Some("Arabic (enable zenith-fonts-fallback/embed or supply Noto Sans Arabic)")
        }
        0x0590..=0x05FF => {
            Some("Hebrew (enable zenith-fonts-fallback/embed or supply Noto Sans Hebrew)")
        }
        _ => None,
    }
}

/// Emit a `font.weight_fallback` warning when a fallback face's actual weight
/// differs from the requested weight by >= 200 (e.g. bold CJK falling back to
/// Regular because CJK Bold is an optional host font package).
pub(in crate::compile) fn emit_weight_fallback(
    diagnostics: &mut Vec<Diagnostic>,
    node_id: &str,
    span: Option<zenith_core::Span>,
    requested_weight: u16,
    resolved_font_id: &str,
) {
    let actual_weight = resolved_font_id
        .split('-')
        .find_map(|part| part.parse::<u16>().ok())
        .filter(|&w| (100..=900).contains(&w));
    let Some(actual) = actual_weight else {
        return;
    };
    if actual.abs_diff(requested_weight) < 200 {
        return;
    }
    let already_reported = diagnostics.iter().any(|d| {
        d.code == "font.weight_fallback"
            && d.subject_id.as_deref() == Some(node_id)
            && d.message.contains(resolved_font_id)
    });
    if already_reported {
        return;
    }
    diagnostics.push(Diagnostic::warning(
        "font.weight_fallback",
        format!(
            "text node '{node_id}': requested weight {requested_weight} is unavailable in \
             fallback face '{resolved_font_id}' (weight {actual})"
        ),
        span,
        Some(node_id.to_owned()),
    ));
}

/// Tokenise resolved spans into per-word [`WordToken`]s (one re-shape per word,
/// with per-glyph fallback) and capture the shared font metrics.
///
/// This is the SINGLE shaping routine used by both the single-box wrap path and
/// the chain distributor, so a chain member and a standalone wrapped node shape
/// identical word geometry. `node_id` is used only for diagnostics wording.
pub(in crate::compile) fn shape_words(
    spans: &[ResolvedSpan],
    families: &[String],
    shape: NodeShape,
    env: ShapeEnv,
    diagnostics: &mut Vec<Diagnostic>,
    node_id: &str,
    span: Option<zenith_core::Span>,
) -> (Vec<WordToken>, WordMetrics) {
    let font_size = shape.font_size;
    let node_base_weight = shape.base_weight;
    let node_letter_spacing_px = shape.letter_spacing_px;
    let kerning_pairs = shape.kerning_pairs;
    let direction = shape.direction;
    let engine = env.engine;
    let fonts = env.fonts;

    let mut tokens: Vec<WordToken> = Vec::new();
    let mut metrics = WordMetrics::default();
    let mut have_metrics = false;
    // Running paragraph index. Each `\n` in the source (across spans) starts a
    // new paragraph; consecutive spans without a newline keep the same index, so
    // a multi-span paragraph stays one paragraph. Widow/orphan control reads this
    // per-line; the default-off path never inspects it.
    let mut paragraph: usize = 0;
    // Accumulate chars with no glyph in any registered face across ALL words of
    // this node. Emitted as a single diagnostic after the word loop.
    let mut node_missing: BTreeSet<char> = BTreeSet::new();
    // Whether the PREVIOUS span's source text ended with whitespace. Used to
    // detect a no-whitespace span boundary: the first word of the current span is
    // GLUED to the previous word iff neither this span starts with whitespace nor
    // the previous span ended with whitespace (they were source-adjacent). `true`
    // before the first span so the very first word of the node is never glued.
    let mut prev_ends_with_ws = true;

    // Bidi levels per paragraph, over the text of every span in it. A span
    // segment's words read their levels at `segment_starts` offsets.
    let paragraphs = ParagraphLevels::new(spans, direction);
    let base = base_level(direction);
    let mut segment_index: usize = 0;

    for shaped in spans {
        // Inspect the ORIGINAL span text (before `split_whitespace` discards the
        // leading/trailing whitespace) so source-adjacency across the span
        // boundary can be detected. An empty span text leaves `prev_ends_with_ws`
        // unchanged (it contributes no words and no boundary information).
        let span_starts_with_ws = shaped
            .text
            .chars()
            .next()
            .is_some_and(is_breakable_whitespace);
        let span_ends_with_ws = shaped
            .text
            .chars()
            .next_back()
            .is_some_and(is_breakable_whitespace);
        // The first word produced from THIS span is glued to the previous word
        // only when this span is source-adjacent to the previous one: neither
        // side had whitespace at the boundary. All later words of this span are
        // separated by the real whitespace `split_whitespace` split on, so they
        // are never glued.
        let mut first_word_of_span = true;
        let span_first_glued = !span_starts_with_ws && !prev_ends_with_ws;
        if !shaped.text.is_empty() {
            prev_ends_with_ws = span_ends_with_ws;
        }
        // A super/subscript span carries its own reduced size; a baseline span
        // uses the shared node `font_size`. Metrics (ascent/line_height) are
        // captured ONLY from a full-size word so the line grid stays uniform.
        let is_vertical_align = shaped.baseline_dy != 0.0;
        let word_font_size = shaped.font_size;
        // `code` spans override the node family with the bundled mono face.
        // All other spans use the node-level `families` slice unchanged.
        let code_families_buf: Vec<String>;
        let span_families: &[String] = if shaped.code {
            code_families_buf = vec![CODE_MONO_FAMILY.to_owned()];
            &code_families_buf
        } else {
            families
        };
        // Split the span text into paragraphs on `\n`; each segment after the
        // first increments the running paragraph index. `split('\n')` always
        // yields ≥1 segment, so a span without a newline keeps `paragraph`.
        let span_space_advance = {
            let req = ShapeRequest {
                text: " ",
                families: span_families,
                weight: shaped.weight,
                style: shaped.style,
                font_size: word_font_size,
                direction: TextDirection::Ltr,
                features: &shaped.features,
                kerning_pairs: &[],
                letter_spacing_px: 0.0,
            };
            match engine.shape(&req, fonts) {
                Ok(run) => run.advance_width as f64,
                Err(_) => 0.0,
            }
        };
        let span_gap_before_px = span_space_advance + 2.0 * f64::from(shaped.letter_spacing_px);
        for (seg_idx, segment) in shaped.text.split('\n').enumerate() {
            if seg_idx > 0 {
                paragraph += 1;
            }
            let this_segment = segment_index;
            segment_index += 1;
            let segment_levels = paragraphs.segment(this_segment, segment.len());
            for (word_off, whole_word) in split_whitespace_indexed(segment) {
                // The whitespace before the word sets its gap level.
                let gap_level = paragraphs
                    .level_before(this_segment, word_off)
                    .unwrap_or(base);
                // CJK text breaks between ideographs: each piece is its own
                // token, glued to the one before it.
                for (piece_idx, (piece_off, word)) in
                    break_pieces(whole_word).into_iter().enumerate()
                {
                    let offset = word_off + piece_off;
                    let levels = segment_levels
                        .get(offset..offset + word.len())
                        .map(<[u8]>::to_vec)
                        .unwrap_or_default();
                    let req = ShapeRequest {
                        text: word,
                        families: span_families,
                        weight: shaped.weight,
                        style: shaped.style,
                        font_size: word_font_size,
                        direction,
                        features: &shaped.features,
                        kerning_pairs,
                        letter_spacing_px: shaped.letter_spacing_px,
                    };
                    match shape_leveled(engine, fonts, &req, &levels, base) {
                        Err(e) => {
                            diagnostics.push(Diagnostic::advisory(
                                "scene.text_unshaped",
                                format!(
                                    "text node '{}' could not be shaped: {}",
                                    node_id, e.message
                                ),
                                span,
                                Some(node_id.to_owned()),
                            ));
                        }
                        Ok(result) => {
                            node_missing.extend(result.missing_chars);
                            if !have_metrics
                                && !is_vertical_align
                                && let Some(first) = result.runs.first()
                            {
                                metrics.ascent = first.ascent as f64;
                                metrics.line_height = first.line_height as f64;
                                have_metrics = true;
                            }
                            // Only the FIRST word emitted from this span can be glued
                            // (to the previous span's last word). Every later word was
                            // produced by splitting on real whitespace, so it keeps the
                            // normal inter-word space. A later CJK piece of the same
                            // word is always glued.
                            let glued = piece_idx > 0 || (first_word_of_span && span_first_glued);
                            first_word_of_span = false;
                            for r in &result.runs {
                                emit_weight_fallback(
                                    diagnostics,
                                    node_id,
                                    span,
                                    shaped.weight,
                                    &r.font_id,
                                );
                            }
                            let advance: f64 =
                                result.runs.iter().map(|r| r.advance_width as f64).sum();
                            tokens.push(WordToken {
                                advance,
                                color: shaped.color,
                                underline: shaped.underline,
                                strikethrough: shaped.strikethrough,
                                highlight: shaped.highlight,
                                code: shaped.code,
                                link: shaped.link.clone(),
                                baseline_dy: shaped.baseline_dy,
                                gap_before_px: span_gap_before_px,
                                gap_level,
                                glued,
                                runs: result.runs,
                                run_levels: result.run_levels,
                                src: WordSource {
                                    text: word.to_owned(),
                                    levels,
                                    weight: shaped.weight,
                                    style: shaped.style,
                                    font_size: word_font_size,
                                    letter_spacing_px: shaped.letter_spacing_px,
                                    features: shaped.features.clone(),
                                    paragraph,
                                    hyphen_part: None,
                                },
                            });
                        }
                    }
                }
            }
        }
    }

    // Emit one warning per node listing every character that had no glyph in
    // any registered face (would silently render as .notdef / tofu).
    emit_glyph_missing(diagnostics, node_id, span, &node_missing);

    // Shape a single space once (node base weight/style) for inter-word gaps
    // and packing measurement.
    metrics.space_advance = {
        let req = ShapeRequest {
            text: " ",
            families,
            weight: node_base_weight,
            style: FontStyle::Normal,
            font_size,
            // A single space's advance is direction-independent; keep LTR so the
            // inter-word gap measurement is identical for LTR and RTL.
            direction: TextDirection::Ltr,
            features: spans.first().map_or(&[], |s| s.features.as_slice()),
            kerning_pairs: &[],
            letter_spacing_px: node_letter_spacing_px,
        };
        match engine.shape(&req, fonts) {
            Ok(run) => run.advance_width as f64,
            Err(_) => 0.0,
        }
    };

    (tokens, metrics)
}

/// Mark every [`SceneCommand::DrawGlyphRun`] in `commands` as non-selectable, so
/// the PDF backend renders them as filled glyph outlines (visually identical, but
/// not selectable / searchable / indexable) instead of extractable text. Called
/// from the `text` / `code` node compile boundary when the node declares
/// `selectable=#false`. A no-op for every other command kind.
pub(in crate::compile) fn mark_runs_unselectable(commands: &mut [SceneCommand]) {
    for cmd in commands {
        if let SceneCommand::DrawGlyphRun { selectable, .. } = cmd {
            *selectable = false;
        }
    }
}

/// Map a [`ZenithGlyphRun`]'s positioned glyphs into [`SceneGlyph`] records.
///
/// Used by every shaped-run emit site (Text, highlighted Code, plain Code) so
/// that the field mapping is defined in exactly one place.
pub(in crate::compile) fn run_to_scene_glyphs(run: &ZenithGlyphRun) -> Vec<SceneGlyph> {
    run.glyphs
        .iter()
        .map(|g| SceneGlyph {
            glyph_id: g.glyph_id,
            dx: g.x,
            dy: g.y,
            text: g.text.clone(),
        })
        .collect()
}

/// Resolve an optional font-weight property to a numeric weight (100–900).
///
/// Returns `default` when the property is absent, references a non-fontWeight
/// (or unresolved) token, or carries a dimension. The idiomatic path is a token
/// ref resolving to a `FontWeight`. A bare numeric literal (e.g. `font-weight=700`)
/// is parsed directly; an unparsable literal falls back to `default`. Mirrors
/// `resolve_property_dimension_px`.
pub(in crate::compile) fn resolve_font_weight(
    prop: Option<&PropertyValue>,
    resolved: &BTreeMap<String, ResolvedToken>,
    default: u16,
) -> u16 {
    match prop {
        Some(PropertyValue::TokenRef(token_id)) => match resolved.get(token_id.as_str()) {
            Some(rt) => match &rt.value {
                ResolvedValue::FontWeight(w) => *w as u16,
                ResolvedValue::Color(_)
                | ResolvedValue::CmykColor { .. }
                | ResolvedValue::Dimension(_)
                | ResolvedValue::Number(_)
                | ResolvedValue::FontFamily(_)
                | ResolvedValue::Gradient(_)
                | ResolvedValue::Shadow(_)
                | ResolvedValue::Filter(_)
                | ResolvedValue::Mask(_)
                | ResolvedValue::Duration(_)
                | ResolvedValue::Easing(_) => default,
            },
            None => default,
        },
        Some(PropertyValue::Literal(s)) => s.parse::<u16>().unwrap_or(default),
        // A dimension or data ref is not a weight → fall back to the default.
        Some(PropertyValue::Dimension(_)) | Some(PropertyValue::DataRef(_)) => default,
        None => default,
    }
}

/// Resolve a requested font family against the provider, falling back to the
/// bundled default when the requested family is unregistered.
///
/// Returns `(family_to_use, fell_back, is_local)`:
/// - `fell_back` is `true` when the requested family was unavailable and
///   `default_family` was substituted, so the caller emits a `font.unresolved`
///   advisory and shaping proceeds with the bundled face instead of silently
///   dropping text.
/// - `is_local` is `true` when the face that was actually resolved came from a
///   local/system source ([`zenith_core::FontSource::Local`]), so the caller
///   emits a `font.local` advisory. A family can resolve cleanly from local
///   WITHOUT falling back, so `is_local` is independent of `fell_back`.
///
/// The probe weight/style match the shaping request. The bundled default is
/// always [`FontSource::Bundled`], so the fast path (and any fallback to the
/// default) is never flagged local.
///
/// A build that drops part of the bundled set (`zenith-core` without
/// `bundled-fonts-extended`) can lack `default_family` itself, for example
/// "Noto Sans Mono" for a `code` node. The result is then `("Noto Sans",
/// true, false)`: the caller emits `font.unresolved` and shapes with the
/// always-embedded Noto Sans. When even Noto Sans is absent (a custom
/// provider), the result is unchanged from the plain default path.
pub(in crate::compile) fn resolve_family_with_fallback(
    fonts: &dyn FontProvider,
    requested: &str,
    default_family: &str,
    weight: u16,
    style: FontStyle,
) -> (String, bool, bool) {
    if requested.eq_ignore_ascii_case(default_family) {
        let probe = |family: &str| fonts.resolve(&[family.to_owned()], weight, style).is_some();
        if probe(default_family) {
            return (requested.to_owned(), false, false);
        }
        if !default_family.eq_ignore_ascii_case(SANS_FAMILY) && probe(SANS_FAMILY) {
            return (SANS_FAMILY.to_owned(), true, false);
        }
        return (requested.to_owned(), false, false);
    }
    match fonts.resolve(&[requested.to_owned()], weight, style) {
        Some(data) => {
            let is_local = data.source == FontSource::Local;
            (requested.to_owned(), false, is_local)
        }
        None => (default_family.to_owned(), true, false),
    }
}

/// Resolve a font-family [`PropertyValue`] to a raw family name string.
///
/// Priority: `TokenRef → FontFamily` value → else `default`; `Literal` → that
/// string; `Dimension` → `default` (not a family name); absent → `default`.
/// This extraction step is shared by [`super::text_node::compile_text`] and
/// [`super::super::chain`]'s style resolver so the two code paths stay
/// byte-identical.
pub(in crate::compile) fn resolve_font_family_name(
    prop: Option<&PropertyValue>,
    resolved: &BTreeMap<String, ResolvedToken>,
    default: &str,
) -> String {
    match prop {
        Some(PropertyValue::TokenRef(token_id)) => match resolved.get(token_id.as_str()) {
            Some(rt) => match &rt.value {
                ResolvedValue::FontFamily(name) => name.clone(),
                ResolvedValue::Color(_)
                | ResolvedValue::CmykColor { .. }
                | ResolvedValue::Dimension(_)
                | ResolvedValue::Number(_)
                | ResolvedValue::FontWeight(_)
                | ResolvedValue::Gradient(_)
                | ResolvedValue::Shadow(_)
                | ResolvedValue::Filter(_)
                | ResolvedValue::Mask(_)
                | ResolvedValue::Duration(_)
                | ResolvedValue::Easing(_) => default.to_owned(),
            },
            None => default.to_owned(),
        },
        Some(PropertyValue::Literal(name)) => name.clone(),
        Some(PropertyValue::Dimension(_)) | Some(PropertyValue::DataRef(_)) | None => {
            default.to_owned()
        }
    }
}

/// Superscript/subscript font-size scale factor applied to a span's resolved
/// size (deterministic). A `vertical-align="super"`/`"sub"` span is typeset at
/// `0.65 ×` the full font size.
const VALIGN_SCALE: f64 = 0.65;
/// Superscript baseline shift as a fraction of the FULL font size: the baseline
/// is raised (negative = up) by `0.34 × full_font_size`.
const VALIGN_SUPER_SHIFT: f64 = 0.34;
/// Subscript baseline shift as a fraction of the FULL font size: the baseline is
/// lowered by `0.16 × full_font_size`.
const VALIGN_SUB_SHIFT: f64 = 0.16;

/// Resolve a span's `vertical-align` into `(span_font_size, baseline_dy)`.
///
/// `node_font_size` is the full (node-resolved) size. For `"super"`/`"sub"` the
/// span size is reduced by [`VALIGN_SCALE`] and the baseline is shifted by a
/// fraction of the FULL size ([`VALIGN_SUPER_SHIFT`] up / [`VALIGN_SUB_SHIFT`]
/// down). Any other / absent value returns the full size and a zero shift, so a
/// span without vertical-align is byte-identical to before.
pub(in crate::compile) fn resolve_vertical_align(
    vertical_align: Option<&str>,
    node_font_size: f32,
) -> (f32, f64) {
    let full = node_font_size as f64;
    match vertical_align {
        Some("super") => ((full * VALIGN_SCALE) as f32, -(full * VALIGN_SUPER_SHIFT)),
        Some("sub") => ((full * VALIGN_SCALE) as f32, full * VALIGN_SUB_SHIFT),
        _ => (node_font_size, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_alternates_lower_to_layout_features() {
        let mut diagnostics = Vec::new();
        let features = resolve_font_feature_set(
            Some("liga=0"),
            Some("styleset(2),character-variant(3)=4,stylistic"),
            &mut diagnostics,
            "text.alt",
            None,
        );

        assert!(
            diagnostics.is_empty(),
            "unexpected diagnostics: {diagnostics:?}"
        );
        let pairs: Vec<_> = features
            .iter()
            .map(|feature| (feature.tag(), feature.value()))
            .collect();
        assert_eq!(
            pairs,
            vec![(*b"liga", 0), (*b"ss02", 1), (*b"cv03", 4), (*b"salt", 1)]
        );
    }

    #[test]
    fn invalid_font_alternates_emit_font_feature_warning() {
        let mut diagnostics = Vec::new();
        let features = resolve_font_feature_set(
            None,
            Some("styleset(0),stylistic=on"),
            &mut diagnostics,
            "text.alt",
            None,
        );

        assert!(features.is_empty());
        assert_eq!(
            diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.code == "font.invalid_feature")
                .count(),
            2
        );
    }

    #[test]
    fn span_font_alternates_inherit_node_features() {
        let mut diagnostics = Vec::new();
        let node_features = resolve_font_feature_set(
            Some("liga=0"),
            Some("stylistic=on"),
            &mut diagnostics,
            "text.alt",
            None,
        );
        assert_eq!(diagnostics.len(), 1);

        let features = resolve_span_font_feature_set(
            &node_features,
            None,
            Some("character-variant(2)=3,styleset(1)"),
            &mut diagnostics,
            "text.alt",
            None,
        );

        assert_eq!(
            diagnostics
                .iter()
                .filter(|d| d.code == "font.invalid_feature")
                .count(),
            1,
            "unexpected diagnostics: {diagnostics:?}"
        );
        let pairs: Vec<_> = features
            .iter()
            .map(|feature| (feature.tag(), feature.value()))
            .collect();
        assert_eq!(pairs, vec![(*b"liga", 0), (*b"cv02", 3), (*b"ss01", 1)]);
    }

    fn sans_only() -> zenith_core::BytesFontProvider {
        let sans = zenith_core::default_provider()
            .resolve(&["Noto Sans".to_owned()], 400, FontStyle::Normal)
            .expect("bundled sans");
        let mut provider = zenith_core::BytesFontProvider::new();
        provider.register(
            "Noto Sans",
            400,
            FontStyle::Normal,
            sans.bytes,
            0,
            FontSource::Bundled,
        );
        provider
    }

    #[test]
    fn missing_default_mono_falls_back_to_sans_with_a_notice() {
        let (family, fell_back, is_local) = resolve_family_with_fallback(
            &sans_only(),
            CODE_MONO_FAMILY,
            CODE_MONO_FAMILY,
            400,
            FontStyle::Normal,
        );
        assert_eq!(family, "Noto Sans");
        assert!(fell_back, "the caller must emit font.unresolved");
        assert!(!is_local);
    }

    #[test]
    fn present_default_family_keeps_the_fast_path() {
        let (family, fell_back, is_local) = resolve_family_with_fallback(
            &sans_only(),
            "noto sans",
            "Noto Sans",
            400,
            FontStyle::Normal,
        );
        assert_eq!(family, "noto sans");
        assert!(!fell_back);
        assert!(!is_local);
    }

    #[test]
    fn empty_provider_keeps_the_requested_default() {
        let empty = zenith_core::BytesFontProvider::new();
        let (family, fell_back, _) = resolve_family_with_fallback(
            &empty,
            CODE_MONO_FAMILY,
            CODE_MONO_FAMILY,
            400,
            FontStyle::Normal,
        );
        assert_eq!(family, CODE_MONO_FAMILY);
        assert!(!fell_back);
    }
}
