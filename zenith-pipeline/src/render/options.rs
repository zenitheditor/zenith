//! Render options shared by every entry point.

use std::collections::BTreeMap;
use std::time::Duration;

use zenith_core::{DataContext, DataMode, Document, LinkPolicy, TextDirection};
use zenith_render::PdfMetadata;

use super::impose::ImposeOptions;
use crate::policy::PolicyFlags;
use crate::prepare::PreparedTemplate;

/// Upper bounds for a single library render call.
///
/// The default has no limits, so existing documents render as before. A service
/// that renders untrusted documents should start from [`RenderLimits::recommended`]
/// and attach a timeout with [`RenderLimits::with_timeout`] plus a host
/// [`Clock`](crate::Clock):
///
/// ```no_run
/// # use zenith_pipeline::RenderLimits;
/// let limits = RenderLimits::recommended().with_timeout(RenderLimits::RECOMMENDED_TIMEOUT);
/// ```
///
/// [`SpreadOptions`] and [`ViewOptions`](super::ViewOptions) do not carry a
/// `limits` field and are not bounded by `RenderLimits`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RenderLimits {
    /// Maximum number of output pages rendered in one call.
    pub max_pages: Option<usize>,
    /// Maximum estimated pixel/scene memory budget in bytes.
    pub max_memory_bytes: Option<u64>,
    /// Maximum wall time for one render call. Requires [`Host::clock`](crate::Host::clock);
    /// setting this without a host clock fails immediately with `render.clock_missing`.
    ///
    /// Markdown resolution, link validation, and shaping one single very long text node
    /// are linear in input size and are not split with budget checks.
    pub timeout: Option<Duration>,
}

impl RenderLimits {
    /// Recommended timeout (30 s) for services that supply a host [`Clock`](crate::Clock).
    pub const RECOMMENDED_TIMEOUT: Duration = Duration::from_secs(30);

    /// Bounds for services that render untrusted documents: 2,000 pages and 2 GiB.
    ///
    /// Leaves `timeout` as `None` because a timeout requires a host [`Clock`](crate::Clock).
    /// Call `.with_timeout(RenderLimits::RECOMMENDED_TIMEOUT)` and supply a clock via
    /// [`Host::with_clock`](crate::Host::with_clock) to enforce a time limit.
    #[must_use]
    pub const fn recommended() -> Self {
        Self {
            max_pages: Some(2_000),
            max_memory_bytes: Some(2 * 1024 * 1024 * 1024),
            timeout: None,
        }
    }

    /// Returns these limits with `timeout` configured.
    #[must_use]
    pub const fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Rejects a page count above `max_pages` with `render.limit_exceeded`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::PipelineError`] with code `render.limit_exceeded` (exit 2).
    pub fn check_pages(self, page_count: usize) -> Result<(), crate::PipelineError> {
        if let Some(max) = self.max_pages
            && page_count > max
        {
            return Err(crate::PipelineError::new(
                "render.limit_exceeded",
                format!("render limit exceeded: max_pages={max}"),
                2,
            ));
        }
        Ok(())
    }

    /// Rejects an estimated allocation above `max_memory_bytes` with `render.limit_exceeded`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::PipelineError`] with code `render.limit_exceeded` (exit 2).
    pub fn check_memory(self, estimated_bytes: u64) -> Result<(), crate::PipelineError> {
        if let Some(max) = self.max_memory_bytes
            && estimated_bytes > max
        {
            return Err(crate::PipelineError::new(
                "render.limit_exceeded",
                format!("render limit exceeded: max_memory_bytes={max}"),
                2,
            ));
        }
        Ok(())
    }
}

/// Options of one render call. Each field has the meaning of the CLI flag
/// named beside it.
#[derive(Clone, Copy, Debug)]
pub struct RenderOptions<'a> {
    /// `--locked`: verify asset and font `sha256` and fail on a mismatch.
    pub locked: bool,
    /// Subset PDF fonts to used glyphs (`--embed-full-fonts` turns it off).
    pub subset: bool,
    /// `--allow` / `--warn` / `--deny` policy overrides.
    pub flags: &'a PolicyFlags,
    /// `--data`: the context for `(data)` references.
    pub data: Option<&'a DataContext>,
    /// Data binding mode: [`DataMode::Preview`] (default) or [`DataMode::Delivery`].
    pub data_mode: DataMode,
    /// Optional host link policy checked in [`DataMode::Delivery`] (defaults to
    /// `https` and `mailto` with any host).
    pub link_policy: Option<&'a LinkPolicy>,
    /// Optional validated BCP 47 language tag (used in email HTML and PDF `/Lang`).
    pub lang: Option<&'a str>,
    /// Optional text direction (`ltr`, `rtl`, or `auto` from `lang`).
    pub direction: Option<TextDirection>,
    /// `--construction-overlay`: append page construction guides to the
    /// scene after the canonical compile.
    pub construction_overlay: bool,
    /// `--scale`: raster output scale for PNG outputs (`1.0` = page pixels).
    /// Each axis is `max(1, round(page × scale))` pixels. Scene JSON, SVG,
    /// and PDF ignore it.
    pub scale: f64,
    /// `--raster-scale`: raster fallback resolution for SVG and PDF
    /// (`1.0` = page pixels).
    pub raster_scale: f64,
    /// Override PDF color space: `Some(true)` forces DeviceCMYK, `Some(false)`
    /// forces DeviceRGB, and `None` follows the document's `colorspace` attribute.
    pub cmyk: Option<bool>,
    /// Optional CMYK ICC profile bytes embedded as `/DestOutputProfile` in the
    /// PDF/X `/OutputIntents` dictionary when exporting CMYK PDF.
    pub icc_profile: Option<&'a [u8]>,
    /// Optional sheet imposition for multi-page PDF export (e.g. `booklet`,
    /// `trifold`, `zfold`, `spread`), with bleed, marks, duplex, creep, and signature options.
    pub impose: Option<ImposeOptions>,
    /// Optional uniform bleed margin override in px (`--bleed 3mm`).
    /// When `Some(px)`, overrides `page.bleed` for every page during PDF export.
    pub bleed_px: Option<f64>,
    /// `--expand-steps`: expand each click-step build `0..=max_step` into a
    /// distinct vector PDF page for handouts and print review.
    pub expand_steps: bool,
    /// The parse of the source the caller already holds. The render uses it
    /// instead of parsing the source again. It must be the parse of that
    /// source: the output then equals a render without it.
    pub parsed: Option<&'a Document>,
    /// Optional pre-lowering flat token overrides (`token_id -> raw_value`).
    pub token_overrides: Option<&'a BTreeMap<String, String>>,
    /// Optional deterministic PDF `/Info` metadata.
    pub pdf_metadata: Option<&'a PdfMetadata>,
    /// Safe upper bounds on pages, memory, and optional host timeout.
    pub limits: RenderLimits,
    /// Optional pre-parsed and pre-validated template produced by
    /// [`prepare_template`](crate::prepare_template).
    ///
    /// When `Some`, every render entry point skips parse, config load,
    /// validation, and import load while keeping limits, clock, assets, fonts,
    /// and text sources per render. Files (imports, config) are read at prepare
    /// time, so prepare again when they change.
    pub prepared: Option<&'a PreparedTemplate>,
}

impl<'a> RenderOptions<'a> {
    /// Defaults with `flags`: unlocked, subset fonts, no data, no overlay,
    /// scale 1, raster scale 1.
    #[must_use]
    pub fn new(flags: &'a PolicyFlags) -> Self {
        Self {
            locked: false,
            subset: true,
            flags,
            data: None,
            data_mode: DataMode::Preview,
            link_policy: None,
            lang: None,
            direction: None,
            construction_overlay: false,
            scale: 1.0,
            raster_scale: 1.0,
            cmyk: None,
            icc_profile: None,
            impose: None,
            bleed_px: None,
            expand_steps: false,
            parsed: None,
            token_overrides: None,
            pdf_metadata: None,
            limits: RenderLimits::default(),
            prepared: None,
        }
    }

    /// This options set with explicit [`RenderLimits`].
    #[must_use]
    pub fn with_limits(mut self, limits: RenderLimits) -> Self {
        self.limits = limits;
        self
    }

    /// This options set with a pre-prepared template (see [`Self::prepared`]).
    ///
    /// Files (imports, config) are read at prepare time, so prepare again
    /// when they change. Assets, fonts, and text sources are still read per
    /// render.
    #[must_use]
    pub fn with_prepared(mut self, prepared: Option<&'a PreparedTemplate>) -> Self {
        self.prepared = prepared;
        self
    }

    /// This options set with deterministic PDF `/Info` metadata.
    #[must_use]
    pub fn with_pdf_metadata(mut self, pdf_metadata: Option<&'a PdfMetadata>) -> Self {
        self.pdf_metadata = pdf_metadata;
        self
    }

    /// This options set with pre-lowering flat `token_overrides`.
    #[must_use]
    pub fn with_token_overrides(
        mut self,
        token_overrides: Option<&'a BTreeMap<String, String>>,
    ) -> Self {
        self.token_overrides = token_overrides;
        self
    }

    /// This options set with `locked`.
    #[must_use]
    pub fn with_locked(mut self, locked: bool) -> Self {
        self.locked = locked;
        self
    }

    /// This options set with PDF font subsetting on or off.
    #[must_use]
    pub fn with_subset(mut self, subset: bool) -> Self {
        self.subset = subset;
        self
    }

    /// This options set with `--expand-steps` on or off for PDF handouts.
    #[must_use]
    pub fn with_expand_steps(mut self, expand_steps: bool) -> Self {
        self.expand_steps = expand_steps;
        self
    }

    /// This options set with `data` as the data context.
    #[must_use]
    pub fn with_data(mut self, data: Option<&'a DataContext>) -> Self {
        self.data = data;
        self
    }

    /// This options set with `data_mode` (`Preview` or `Delivery`).
    #[must_use]
    pub fn with_data_mode(mut self, data_mode: DataMode) -> Self {
        self.data_mode = data_mode;
        self
    }

    /// This options set with `link_policy` for Delivery URL validation.
    #[must_use]
    pub fn with_link_policy(mut self, link_policy: Option<&'a LinkPolicy>) -> Self {
        self.link_policy = link_policy;
        self
    }

    /// This options set with a BCP 47 language tag.
    #[must_use]
    pub fn with_lang(mut self, lang: Option<&'a str>) -> Self {
        self.lang = lang;
        self
    }

    /// This options set with an explicit text direction (`ltr`, `rtl`, `auto`).
    #[must_use]
    pub fn with_direction(mut self, direction: Option<TextDirection>) -> Self {
        self.direction = direction;
        self
    }

    /// This options set with the construction overlay on or off.
    #[must_use]
    pub fn with_construction_overlay(mut self, construction_overlay: bool) -> Self {
        self.construction_overlay = construction_overlay;
        self
    }

    /// This options set with raster output `scale` (see [`Self::scale`]).
    #[must_use]
    pub fn with_scale(mut self, scale: f64) -> Self {
        self.scale = scale;
        self
    }

    /// This options set with `parsed` as the parse of the source (see
    /// [`Self::parsed`]).
    #[must_use]
    pub fn with_parsed(mut self, parsed: Option<&'a Document>) -> Self {
        self.parsed = parsed;
        self
    }

    /// This options set with vector fallback `raster_scale`.
    #[must_use]
    pub fn with_raster_scale(mut self, raster_scale: f64) -> Self {
        self.raster_scale = raster_scale;
        self
    }

    /// This options set with an explicit PDF CMYK override (`None` follows the document).
    #[must_use]
    pub fn with_cmyk(mut self, cmyk: Option<bool>) -> Self {
        self.cmyk = cmyk;
        self
    }

    /// This options set with an embedded CMYK ICC profile for PDF/X `/DestOutputProfile`.
    #[must_use]
    pub fn with_icc_profile(mut self, icc_profile: Option<&'a [u8]>) -> Self {
        self.icc_profile = icc_profile;
        self
    }

    /// This options set with PDF sheet imposition.
    #[must_use]
    pub fn with_impose(mut self, impose: Option<ImposeOptions>) -> Self {
        self.impose = impose;
        self
    }

    /// This options set with a uniform page bleed override in px (`--bleed`).
    #[must_use]
    pub fn with_bleed_px(mut self, bleed_px: Option<f64>) -> Self {
        self.bleed_px = bleed_px;
        self
    }
}

/// Options of [`render_png_spread`](super::render_png_spread).
#[derive(Clone, Copy, Debug)]
pub struct SpreadOptions<'a> {
    /// Verify asset `sha256` and fail on a mismatch.
    pub locked: bool,
    /// Policy overrides.
    pub flags: &'a PolicyFlags,
    /// The context for `(data)` references.
    pub data: Option<&'a DataContext>,
    /// Data binding mode: [`DataMode::Preview`] (default) or [`DataMode::Delivery`].
    pub data_mode: DataMode,
    /// Optional host link policy checked in [`DataMode::Delivery`].
    pub link_policy: Option<&'a LinkPolicy>,
    /// Append page construction guides to both compiled scenes.
    pub construction_overlay: bool,
    /// Raster output scale (`1.0` = page pixels); the gutter scales with it.
    pub scale: f64,
}
