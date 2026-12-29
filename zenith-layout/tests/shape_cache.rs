//! Tests for the bounded per-render shaping cache in `RustybuzzEngine`.

use std::sync::Mutex;

use zenith_core::{BytesFontProvider, FontData, FontProvider, FontStyle, default_provider};
use zenith_layout::{
    FontFaceStore, FontFeature, KerningPairAdjustment, RustybuzzEngine, SHAPE_CACHE_BASE_CAP_BYTES,
    SHAPE_CACHE_OVERLAY_CAP_BYTES, ShapeRequest, TextDirection, TextLayoutEngine,
    effective_shape_cache_cap,
};

struct RecordingProvider<'a> {
    inner: &'a dyn FontProvider,
    noted: Mutex<Vec<(char, Option<String>)>>,
}

impl<'a> RecordingProvider<'a> {
    fn new(inner: &'a dyn FontProvider) -> Self {
        Self {
            inner,
            noted: Mutex::new(Vec::new()),
        }
    }

    fn take_noted(&self) -> Vec<(char, Option<String>)> {
        std::mem::take(&mut *self.noted.lock().expect("lock"))
    }
}

impl FontProvider for RecordingProvider<'_> {
    fn resolve(&self, families: &[String], weight: u16, style: FontStyle) -> Option<FontData> {
        self.inner.resolve(families, weight, style)
    }

    fn by_id(&self, id: &str) -> Option<FontData> {
        self.inner.by_id(id)
    }

    fn all_faces(&self) -> Vec<FontData> {
        self.inner.all_faces()
    }

    fn note_fallback_glyphs(&self, glyphs: &[(char, Option<&str>)]) {
        self.noted
            .lock()
            .expect("lock")
            .extend(glyphs.iter().map(|&(ch, id)| (ch, id.map(str::to_owned))));
    }
}

fn noto() -> Vec<String> {
    vec!["Noto Sans".to_owned()]
}

fn base_req<'a>(text: &'a str, families: &'a [String]) -> ShapeRequest<'a> {
    ShapeRequest {
        text,
        families,
        weight: 400,
        style: FontStyle::Normal,
        font_size: 16.0,
        direction: TextDirection::Ltr,
        features: &[],
        kerning_pairs: &[],
        letter_spacing_px: 0.0,
    }
}

#[test]
fn cache_matches_uncached_for_all_request_variations() {
    let inner = default_provider();
    let rec_uncached = RecordingProvider::new(&inner);
    let rec_cached = RecordingProvider::new(&inner);
    let store = FontFaceStore::new(&inner);
    let uncached = RustybuzzEngine::new(&store);
    let cached = RustybuzzEngine::with_shape_cache(&store, SHAPE_CACHE_BASE_CAP_BYTES);

    let families = noto();
    let features = [FontFeature::new("liga", 0).expect("feature")];
    let kern = [KerningPairAdjustment {
        left: "A".to_owned(),
        right: "V".to_owned(),
        adjustment_px: -1.5,
    }];

    let cases = [
        base_req("Hello Zenith", &families),
        ShapeRequest {
            text: "مرحبا بالعالم",
            direction: TextDirection::Rtl,
            ..base_req("", &families)
        },
        base_req("日本語テスト", &families),
        base_req("Hi 😀", &families),
        ShapeRequest {
            text: "AVATAR",
            kerning_pairs: &kern,
            ..base_req("", &families)
        },
        ShapeRequest {
            text: "Tracking",
            letter_spacing_px: 2.25,
            ..base_req("", &families)
        },
        ShapeRequest {
            text: "office fi fl",
            features: &features,
            ..base_req("", &families)
        },
        // Private-use char guaranteed missing from bundled fonts.
        base_req("missing \u{E000} glyph", &families),
    ];

    for req in &cases {
        let u_run = uncached.shape(req, &inner).expect("uncached shape");
        let c_run_1 = cached.shape(req, &inner).expect("cached shape miss");
        let c_run_2 = cached.shape(req, &inner).expect("cached shape hit");
        assert_eq!(u_run, c_run_1);
        assert_eq!(u_run, c_run_2);

        let u_fb = uncached
            .shape_with_fallback(req, &rec_uncached)
            .expect("uncached fb");
        let u_noted = rec_uncached.take_noted();
        let c_fb_1 = cached
            .shape_with_fallback(req, &rec_cached)
            .expect("cached fb miss");
        let c_noted_1 = rec_cached.take_noted();
        let c_fb_2 = cached
            .shape_with_fallback(req, &rec_cached)
            .expect("cached fb hit");
        let c_noted_2 = rec_cached.take_noted();

        assert_eq!(u_fb, c_fb_1);
        assert_eq!(u_fb, c_fb_2);
        assert_eq!(u_noted, c_noted_1);
        assert_eq!(u_noted, c_noted_2);
    }

    let stats = cached.shape_cache_stats().expect("stats");
    assert_eq!(stats.misses, (cases.len() * 2) as u64);
    assert_eq!(stats.hits, (cases.len() * 2) as u64);
    assert_eq!(stats.shaped_calls, (cases.len() * 2) as u64);
}

#[test]
fn key_completeness_every_field_creates_distinct_entry() {
    let provider = default_provider();
    let store = FontFaceStore::new(&provider);
    let engine = RustybuzzEngine::with_shape_cache(&store, SHAPE_CACHE_BASE_CAP_BYTES);

    let fam_a = vec!["Noto Sans".to_owned()];
    let fam_b = vec!["Noto Sans".to_owned(), "Fallback".to_owned()];
    let feat = [FontFeature::new("kern", 0).expect("feat")];
    let kern = [KerningPairAdjustment {
        left: "A".to_owned(),
        right: "B".to_owned(),
        adjustment_px: -0.5,
    }];

    let r0 = base_req("AB", &fam_a);
    let variants = [
        r0.clone(),
        base_req("AC", &fam_a),
        ShapeRequest {
            families: &fam_b,
            ..r0.clone()
        },
        ShapeRequest {
            weight: 700,
            ..r0.clone()
        },
        ShapeRequest {
            style: FontStyle::Italic,
            ..r0.clone()
        },
        ShapeRequest {
            font_size: 16.5,
            ..r0.clone()
        },
        ShapeRequest {
            direction: TextDirection::Rtl,
            ..r0.clone()
        },
        ShapeRequest {
            features: &feat,
            ..r0.clone()
        },
        ShapeRequest {
            kerning_pairs: &kern,
            ..r0.clone()
        },
        ShapeRequest {
            letter_spacing_px: 0.5,
            ..r0.clone()
        },
    ];

    for (i, req) in variants.iter().enumerate() {
        engine.shape(req, &provider).expect("shape");
        let stats = engine.shape_cache_stats().expect("stats");
        assert_eq!(
            stats.shaped_calls,
            (i + 1) as u64,
            "variant {i} should miss cache"
        );
    }

    // Repeating every variant must hit.
    for req in &variants {
        engine.shape(req, &provider).expect("shape hit");
    }
    let stats = engine.shape_cache_stats().expect("stats");
    assert_eq!(stats.hits, variants.len() as u64);
    assert_eq!(stats.shaped_calls, variants.len() as u64);
}

#[test]
fn cap_is_strict_and_oversized_entries_are_skipped() {
    let provider = default_provider();
    let store = FontFaceStore::new(&provider);
    let cap = 16 * 1024;
    let engine = RustybuzzEngine::with_shape_cache(&store, cap);
    let families = noto();

    // Long text: entry exceeds cap / 16 (1024 bytes), so it must be skipped.
    let long_text = "x".repeat(400);
    let long_req = base_req(&long_text, &families);
    let r1 = engine.shape(&long_req, &provider).expect("long shape 1");
    let r2 = engine.shape(&long_req, &provider).expect("long shape 2");
    assert_eq!(r1, r2);
    let stats = engine.shape_cache_stats().expect("stats");
    assert_eq!(stats.shaped_calls, 2, "oversized entry must not be cached");
    assert_eq!(stats.bytes, 0);

    // Fill cache with many short words until cap is hit.
    let mut cached_words = Vec::new();
    for i in 0..200 {
        let word = format!("w{i:03}");
        let req = base_req(&word, &families);
        let uncached = RustybuzzEngine::new(&store)
            .shape(&req, &provider)
            .expect("uncached");
        let got = engine.shape(&req, &provider).expect("cached");
        assert_eq!(got, uncached);
        let s = engine.shape_cache_stats().expect("stats");
        assert!(s.bytes <= cap, "bytes {} exceeded cap {cap}", s.bytes);
        cached_words.push(word);
    }

    let final_bytes = engine.shape_cache_stats().expect("stats").bytes;
    assert!(final_bytes > 0);
    assert!(final_bytes <= cap);

    // Full cache still returns exact results for every word.
    for word in &cached_words {
        let req = base_req(word, &families);
        let uncached = RustybuzzEngine::new(&store)
            .shape(&req, &provider)
            .expect("uncached");
        let got = engine.shape(&req, &provider).expect("full cache shape");
        assert_eq!(got, uncached);
    }

    assert_eq!(
        effective_shape_cache_cap(SHAPE_CACHE_BASE_CAP_BYTES, Some(16 * 1024)),
        1024
    );
    assert_eq!(
        effective_shape_cache_cap(SHAPE_CACHE_OVERLAY_CAP_BYTES, None),
        SHAPE_CACHE_OVERLAY_CAP_BYTES
    );
}

#[test]
fn errors_are_not_cached_and_base_overlay_shares_hits() {
    let empty_provider = BytesFontProvider::new();
    let empty_store = FontFaceStore::new(&empty_provider);
    let err_engine = RustybuzzEngine::with_shape_cache(&empty_store, SHAPE_CACHE_BASE_CAP_BYTES);
    let families = vec!["Missing Font".to_owned()];
    let req = base_req("hi", &families);

    assert!(err_engine.shape(&req, &empty_provider).is_err());
    assert!(err_engine.shape(&req, &empty_provider).is_err());
    let stats = err_engine.shape_cache_stats().expect("stats");
    assert_eq!(stats.hits, 0);
    assert_eq!(stats.bytes, 0);
    assert_eq!(stats.shaped_calls, 2);

    // Base + overlay: base hits do not grow overlay.
    let provider = default_provider();
    let store = FontFaceStore::new(&provider);
    let base_engine = RustybuzzEngine::with_shape_cache(&store, SHAPE_CACHE_BASE_CAP_BYTES);
    let fam = noto();
    let word = base_req("Alpha", &fam);
    base_engine.shape(&word, &provider).expect("prime base");
    let base = base_engine.into_shape_cache().expect("base cache");

    let page_engine =
        RustybuzzEngine::with_base_shape_cache(&store, &base, SHAPE_CACHE_OVERLAY_CAP_BYTES);
    page_engine.shape(&word, &provider).expect("base hit");
    let s = page_engine.shape_cache_stats().expect("overlay stats");
    assert_eq!(s.hits, 1);
    assert_eq!(s.misses, 0);
    assert_eq!(s.shaped_calls, 0);
    assert_eq!(s.bytes, 0);
}

#[test]
fn debug_does_not_leak_cached_text() {
    let provider = default_provider();
    let store = FontFaceStore::new(&provider);
    let engine = RustybuzzEngine::with_shape_cache(&store, SHAPE_CACHE_BASE_CAP_BYTES);
    let fam = noto();
    let secret = "TOP_SECRET_CUSTOMER_TEXT_99";
    let req = base_req(secret, &fam);
    engine.shape(&req, &provider).expect("shape secret");
    let cache = engine.into_shape_cache().expect("cache");
    let dbg = format!("{cache:?}");
    assert!(!dbg.contains(secret), "Debug leaked text: {dbg}");
    assert!(dbg.contains("cap_bytes"));
    assert!(dbg.contains("shaped_calls"));
}
