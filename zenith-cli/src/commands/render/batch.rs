//! Shared encoding for compiled batch scenes.

use crate::native::NativeConfig;
use std::path::Path;
use zenith_core::{AssetProvider, Diagnostic, DiagnosticPolicy, Document, FontProvider};
use zenith_pipeline::merge::{
    self as pm, BatchExportOptions as PipelineBatchExportOptions,
    BatchFormat as PipelineBatchFormat,
};
use zenith_scene::Scene;

pub use pm::BatchLayout;

/// Output format for merge and variant generation.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum BatchFormat {
    #[default]
    Png,
    Svg,
    Pdf,
}

impl From<BatchFormat> for PipelineBatchFormat {
    fn from(format: BatchFormat) -> Self {
        match format {
            BatchFormat::Png => Self::Png,
            BatchFormat::Svg => Self::Svg,
            BatchFormat::Pdf => Self::Pdf,
        }
    }
}

impl BatchFormat {
    pub fn extension(self) -> &'static str {
        PipelineBatchFormat::from(self).extension()
    }

    /// The file layout of one row in this format.
    pub fn layout(self) -> BatchLayout {
        PipelineBatchFormat::from(self).layout()
    }

    /// Whether this format has vector output with raster fallback captures.
    pub fn is_vector(self) -> bool {
        PipelineBatchFormat::from(self).is_vector()
    }
}

/// Output format and vector fallback resolution for batch generation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatchExportOptions {
    pub format: BatchFormat,
    pub raster_scale: f64,
    /// Explicit PDF DeviceCMYK override (`None` follows the document's `colorspace`).
    pub cmyk: Option<bool>,
    /// Optional press-sheet imposition applied to `merge --combine` PDFs.
    pub impose: Option<zenith_pipeline::render::ImposeOptions>,
}

impl Default for BatchExportOptions {
    fn default() -> Self {
        Self::from(BatchFormat::Png)
    }
}

impl From<BatchFormat> for BatchExportOptions {
    fn from(format: BatchFormat) -> Self {
        Self {
            format,
            raster_scale: 1.0,
            cmyk: None,
            impose: None,
        }
    }
}

impl From<BatchExportOptions> for PipelineBatchExportOptions {
    fn from(opts: BatchExportOptions) -> Self {
        Self {
            format: opts.format.into(),
            raster_scale: opts.raster_scale,
            cmyk: opts.cmyk,
            impose: opts.impose,
        }
    }
}

impl BatchExportOptions {
    pub fn resolved_for_doc(&self, doc: &Document) -> Self {
        let resolved = PipelineBatchExportOptions::from(*self).resolved_for_doc(doc);
        Self {
            format: self.format,
            raster_scale: resolved.raster_scale,
            cmyk: resolved.cmyk,
            impose: resolved.impose,
        }
    }

    pub(crate) fn check(self) -> Result<(), String> {
        PipelineBatchExportOptions::from(self).check()
    }
}

pub(crate) fn load_batch_policy(
    format: BatchFormat,
    doc: &Document,
    dir: Option<&Path>,
) -> Result<Option<DiagnosticPolicy>, String> {
    pm::load_batch_policy(&NativeConfig::unconfined(), format.into(), doc, dir)
}

/// Encode one scene as one file.
pub(crate) fn encode_batch_scene(
    options: BatchExportOptions,
    scene: &Scene,
    fonts: &dyn FontProvider,
    assets: &dyn AssetProvider,
    page: usize,
    policy: Option<&DiagnosticPolicy>,
) -> Result<(Vec<u8>, Vec<Diagnostic>), Vec<Diagnostic>> {
    pm::encode_batch_scene(options.into(), scene, fonts, assets, page, policy)
}
