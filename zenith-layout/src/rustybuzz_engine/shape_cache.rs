//! Bounded, deterministic, per-render shaping cache.
//!
//! Stores shaped runs and fallback results keyed by the full shaping request:
//! text plus every style field (`families`, `weight`, `style`, `font_size`
//! bits, `direction`, `features`, `kerning_pairs`, `letter_spacing_px` bits).
//!
//! Style keys are interned once and looked up by full comparison (never a
//! hash). Text is then looked up inside the style bucket by `&str` with no
//! allocation on a hit.
//!
//! Memory is strictly capped using a byte estimate covering keys and values.
//! Once the cap is reached, new insertions stop without eviction, keeping the
//! cache deterministic and simple. Entries larger than `cap / 16` are skipped.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use zenith_core::FontStyle;

use crate::engine::{
    FallbackResult, FontFeature, KerningPairAdjustment, PositionedGlyph, ShapeRequest,
    TextDirection, ZenithGlyphRun,
};

/// Default byte cap for a pre-pass shaping cache base (8 MiB).
///
/// When a render configures `max_memory_bytes`, the effective cap is
/// `min(SHAPE_CACHE_BASE_CAP_BYTES, max_memory_bytes / 16)` (via
/// [`effective_shape_cache_cap`]) so the cache never causes a document to
/// exceed its memory limit. Cache bytes are not charged to `RenderBudget`.
pub const SHAPE_CACHE_BASE_CAP_BYTES: usize = 8 * 1024 * 1024;

/// Default byte cap for a per-page shaping cache overlay (1 MiB).
///
/// When a render configures `max_memory_bytes`, the effective cap is
/// `min(SHAPE_CACHE_OVERLAY_CAP_BYTES, max_memory_bytes / 16)` (via
/// [`effective_shape_cache_cap`]) so the cache never causes a document to
/// exceed its memory limit. Cache bytes are not charged to `RenderBudget`.
pub const SHAPE_CACHE_OVERLAY_CAP_BYTES: usize = 1024 * 1024;

/// Effective shaping cache byte cap under an optional `max_memory_bytes` limit.
///
/// Returns `cap` when `max_memory_bytes` is `None`, or
/// `cap.min(max_memory_bytes / 16)` (saturating) otherwise.
#[must_use]
pub fn effective_shape_cache_cap(cap: usize, max_memory_bytes: Option<u64>) -> usize {
    match max_memory_bytes {
        Some(max) => {
            let share = usize::try_from(max / 16).unwrap_or(usize::MAX);
            cap.min(share)
        }
        None => cap,
    }
}

/// Counters recorded by a shaping cache (for tests and inspection only).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ShapeCacheStats {
    /// Cache hits across base and overlay.
    pub hits: u64,
    /// Cache misses (neither base nor overlay had the entry).
    pub misses: u64,
    /// Underlying shaper calls executed.
    pub shaped_calls: u64,
    /// Bytes retained in this cache (keys and values).
    pub bytes: usize,
}

/// A cached fallback shaping result along with the fallback glyph notes that
/// must be replayed on [`zenith_core::FontProvider::note_fallback_glyphs`] on
/// a cache hit so diagnostics stay identical.
#[derive(Clone)]
pub(super) struct CachedFallback {
    pub(super) result: FallbackResult,
    pub(super) noted: Vec<(char, Option<String>)>,
}

/// Owned style portion of a shaping request key.
#[derive(Clone)]
struct StyleKey {
    families: Box<[String]>,
    weight: u16,
    style: FontStyle,
    font_size_bits: u32,
    direction: TextDirection,
    features: Box<[FontFeature]>,
    kerning_pairs: Box<[KerningPairAdjustment]>,
    letter_spacing_bits: u32,
}

/// Borrowed view of the style portion of a shaping request key for
/// allocation-free comparison.
#[derive(Clone, Copy)]
struct StyleKeyView<'a> {
    families: &'a [String],
    weight: u16,
    style: FontStyle,
    font_size_bits: u32,
    direction: TextDirection,
    features: &'a [FontFeature],
    kerning_pairs: &'a [KerningPairAdjustment],
    letter_spacing_bits: u32,
}

impl StyleKey {
    fn view(&self) -> StyleKeyView<'_> {
        StyleKeyView {
            families: &self.families,
            weight: self.weight,
            style: self.style,
            font_size_bits: self.font_size_bits,
            direction: self.direction,
            features: &self.features,
            kerning_pairs: &self.kerning_pairs,
            letter_spacing_bits: self.letter_spacing_bits,
        }
    }
}

impl<'a> StyleKeyView<'a> {
    fn from_request(req: &ShapeRequest<'a>) -> Self {
        Self {
            families: req.families,
            weight: req.weight,
            style: req.style,
            font_size_bits: req.font_size.to_bits(),
            direction: req.direction,
            features: req.features,
            kerning_pairs: req.kerning_pairs,
            letter_spacing_bits: req.letter_spacing_px.to_bits(),
        }
    }

    fn to_owned(self) -> StyleKey {
        StyleKey {
            families: self.families.to_vec().into_boxed_slice(),
            weight: self.weight,
            style: self.style,
            font_size_bits: self.font_size_bits,
            direction: self.direction,
            features: self.features.to_vec().into_boxed_slice(),
            kerning_pairs: self.kerning_pairs.to_vec().into_boxed_slice(),
            letter_spacing_bits: self.letter_spacing_bits,
        }
    }

    fn cmp_view(&self, other: &StyleKeyView<'_>) -> Ordering {
        self.weight
            .cmp(&other.weight)
            .then_with(|| self.style.cmp(&other.style))
            .then_with(|| self.font_size_bits.cmp(&other.font_size_bits))
            .then_with(|| self.direction.cmp(&other.direction))
            .then_with(|| self.letter_spacing_bits.cmp(&other.letter_spacing_bits))
            .then_with(|| self.families.cmp(other.families))
            .then_with(|| self.features.cmp(other.features))
            .then_with(|| cmp_kerning_pairs(self.kerning_pairs, other.kerning_pairs))
    }
}

fn cmp_kerning_pairs(a: &[KerningPairAdjustment], b: &[KerningPairAdjustment]) -> Ordering {
    for (left, right) in a.iter().zip(b.iter()) {
        let ord = left
            .left
            .cmp(&right.left)
            .then_with(|| left.right.cmp(&right.right))
            .then_with(|| {
                left.adjustment_px
                    .to_bits()
                    .cmp(&right.adjustment_px.to_bits())
            });
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.len().cmp(&b.len())
}

#[derive(Default)]
struct StyleBucket {
    runs: BTreeMap<String, ZenithGlyphRun>,
    fallbacks: BTreeMap<String, CachedFallback>,
}

/// Bounded per-render shaping cache.
///
/// Immutable after pre-passes complete; share `&ShapeCache` across page
/// compiles on multiple threads without locking.
pub struct ShapeCache {
    cap_bytes: usize,
    max_entry_bytes: usize,
    bytes: usize,
    /// Interned style keys sorted by full key comparison, mapping to bucket index.
    styles: Vec<(StyleKey, usize)>,
    /// Per-style-id text-keyed caches.
    buckets: Vec<StyleBucket>,
    stats: ShapeCacheStats,
}

impl std::fmt::Debug for ShapeCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let stats = self.stats();
        f.debug_struct("ShapeCache")
            .field("cap_bytes", &self.cap_bytes)
            .field("max_entry_bytes", &self.max_entry_bytes)
            .field("bytes", &stats.bytes)
            .field("styles", &self.styles.len())
            .field("hits", &stats.hits)
            .field("misses", &stats.misses)
            .field("shaped_calls", &stats.shaped_calls)
            .finish()
    }
}

impl Default for ShapeCache {
    fn default() -> Self {
        Self::new(0)
    }
}

impl ShapeCache {
    /// Create an empty shaping cache capped at `cap_bytes`.
    #[must_use]
    pub fn new(cap_bytes: usize) -> Self {
        Self {
            cap_bytes,
            max_entry_bytes: cap_bytes / 16,
            bytes: 0,
            styles: Vec::new(),
            buckets: Vec::new(),
            stats: ShapeCacheStats::default(),
        }
    }

    /// Snapshot of cache counters.
    #[must_use]
    pub fn stats(&self) -> ShapeCacheStats {
        let mut s = self.stats;
        s.bytes = self.bytes;
        s
    }

    /// Configured byte cap.
    #[must_use]
    pub const fn cap_bytes(&self) -> usize {
        self.cap_bytes
    }

    /// Maximum bytes allowed for a single cached entry (`cap_bytes / 16`).
    #[must_use]
    pub const fn max_entry_bytes(&self) -> usize {
        self.max_entry_bytes
    }

    /// Current retained byte count.
    #[must_use]
    pub const fn bytes(&self) -> usize {
        self.bytes
    }

    /// Look up a cached `shape` result without allocating.
    pub(super) fn get_run(&self, req: &ShapeRequest<'_>) -> Option<&ZenithGlyphRun> {
        let view = StyleKeyView::from_request(req);
        let style_id = self.find_style(&view)?;
        self.buckets.get(style_id)?.runs.get(req.text)
    }

    /// Look up a cached `shape_with_fallback` result without allocating.
    pub(super) fn get_fallback(&self, req: &ShapeRequest<'_>) -> Option<&CachedFallback> {
        let view = StyleKeyView::from_request(req);
        let style_id = self.find_style(&view)?;
        self.buckets.get(style_id)?.fallbacks.get(req.text)
    }

    /// Record a cache hit on this cache's counters.
    pub(super) fn record_hit(&mut self) {
        self.stats.hits = self.stats.hits.saturating_add(1);
    }

    /// Record a cache miss and shaper call on this cache's counters.
    pub(super) fn record_miss_and_shape(&mut self) {
        self.stats.misses = self.stats.misses.saturating_add(1);
        self.stats.shaped_calls = self.stats.shaped_calls.saturating_add(1);
    }

    /// Insert a `shape` result if within entry and total caps.
    ///
    /// Returns `true` if inserted, `false` if skipped due to cap.
    pub(super) fn insert_run(&mut self, req: &ShapeRequest<'_>, run: ZenithGlyphRun) -> bool {
        if self.cap_bytes == 0 {
            return false;
        }
        let view = StyleKeyView::from_request(req);
        let entry_bytes = size_of::<String>()
            .saturating_add(req.text.len())
            .saturating_add(run_bytes(&run));
        if entry_bytes > self.max_entry_bytes {
            return false;
        }
        let Some((style_id, style_cost)) = self.ensure_style_for_insert(view, entry_bytes) else {
            return false;
        };
        let Some(bucket) = self.buckets.get_mut(style_id) else {
            return false;
        };
        if bucket.runs.contains_key(req.text) {
            return false;
        }
        bucket.runs.insert(req.text.to_owned(), run);
        self.bytes = self
            .bytes
            .saturating_add(style_cost)
            .saturating_add(entry_bytes);
        true
    }

    /// Insert a `shape_with_fallback` result if within entry and total caps.
    ///
    /// Returns `true` if inserted, `false` if skipped due to cap.
    pub(super) fn insert_fallback(
        &mut self,
        req: &ShapeRequest<'_>,
        entry: CachedFallback,
    ) -> bool {
        if self.cap_bytes == 0 {
            return false;
        }
        let view = StyleKeyView::from_request(req);
        let entry_bytes = size_of::<String>()
            .saturating_add(req.text.len())
            .saturating_add(fallback_bytes(&entry));
        if entry_bytes > self.max_entry_bytes {
            return false;
        }
        let Some((style_id, style_cost)) = self.ensure_style_for_insert(view, entry_bytes) else {
            return false;
        };
        let Some(bucket) = self.buckets.get_mut(style_id) else {
            return false;
        };
        if bucket.fallbacks.contains_key(req.text) {
            return false;
        }
        bucket.fallbacks.insert(req.text.to_owned(), entry);
        self.bytes = self
            .bytes
            .saturating_add(style_cost)
            .saturating_add(entry_bytes);
        true
    }

    fn find_style(&self, view: &StyleKeyView<'_>) -> Option<usize> {
        let idx = self
            .styles
            .binary_search_by(|(k, _)| k.view().cmp_view(view))
            .ok()?;
        self.styles.get(idx).map(|&(_, id)| id)
    }

    /// Return `(style_id, style_key_bytes_added)` if inserting `entry_bytes`
    /// fits within `cap_bytes`. Never interns a style if the entry won't fit.
    fn ensure_style_for_insert(
        &mut self,
        view: StyleKeyView<'_>,
        entry_bytes: usize,
    ) -> Option<(usize, usize)> {
        match self
            .styles
            .binary_search_by(|(k, _)| k.view().cmp_view(&view))
        {
            Ok(idx) => {
                if self.bytes.saturating_add(entry_bytes) > self.cap_bytes {
                    return None;
                }
                let id = self.styles.get(idx).map(|&(_, id)| id)?;
                Some((id, 0))
            }
            Err(insert_idx) => {
                let owned = view.to_owned();
                let style_cost = style_key_bytes(&owned);
                let total_cost = style_cost.saturating_add(entry_bytes);
                if self.bytes.saturating_add(total_cost) > self.cap_bytes {
                    return None;
                }
                let id = self.buckets.len();
                self.buckets.push(StyleBucket::default());
                self.styles.insert(insert_idx, (owned, id));
                Some((id, style_cost))
            }
        }
    }
}

fn style_key_bytes(key: &StyleKey) -> usize {
    let mut bytes = size_of::<StyleKey>();
    for fam in &key.families {
        bytes = bytes
            .saturating_add(size_of::<String>())
            .saturating_add(fam.len());
    }
    bytes = bytes.saturating_add(key.features.len().saturating_mul(size_of::<FontFeature>()));
    for kp in &key.kerning_pairs {
        bytes = bytes
            .saturating_add(size_of::<KerningPairAdjustment>())
            .saturating_add(kp.left.len())
            .saturating_add(kp.right.len());
    }
    bytes
}

fn run_bytes(run: &ZenithGlyphRun) -> usize {
    let mut bytes = size_of::<ZenithGlyphRun>()
        .saturating_add(run.font_id.len())
        .saturating_add(
            run.glyphs
                .len()
                .saturating_mul(size_of::<PositionedGlyph>()),
        );
    for g in &run.glyphs {
        bytes = bytes.saturating_add(g.text.len());
    }
    bytes
}

fn fallback_bytes(fb: &CachedFallback) -> usize {
    let mut bytes = size_of::<CachedFallback>();
    for run in &fb.result.runs {
        bytes = bytes.saturating_add(run_bytes(run));
    }
    bytes = bytes.saturating_add(
        fb.result
            .missing_chars
            .len()
            .saturating_mul(size_of::<char>()),
    );
    for (_, id) in &fb.noted {
        bytes = bytes.saturating_add(size_of::<(char, Option<String>)>());
        if let Some(s) = id {
            bytes = bytes.saturating_add(s.len());
        }
    }
    bytes
}
