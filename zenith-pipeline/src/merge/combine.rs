//! In-memory PDF combiner for mail-merge runs.

use std::sync::Arc;

use zenith_core::{AssetKind, BytesAssetProvider, FontProvider};
use zenith_scene::Scene;

use super::batch::{BatchExportOptions, BatchFormat, encode_batch_pdf};
use super::run::RowResult;
use crate::render::impose_scenes;

/// Encoded combined PDF and its row accounting.
#[derive(Debug)]
pub struct CombinedBytes {
    /// Raw PDF bytes.
    pub bytes: Vec<u8>,
    /// Pages in the combined PDF.
    pub pages: usize,
    /// 0-based CSV rows in the combined PDF, in CSV order.
    pub rows: Vec<usize>,
    /// 0-based CSV rows left out because they failed, in CSV order.
    pub excluded: Vec<usize>,
}

/// Reject combine mode for a format other than PDF.
pub fn check_combine(format: BatchFormat, combine: bool) -> Result<(), String> {
    match (format, combine) {
        (_, false) | (BatchFormat::Pdf, true) => Ok(()),
        (BatchFormat::Png | BatchFormat::Svg, true) => {
            Err("combine requires PDF output. Set format to pdf".to_owned())
        }
    }
}

/// Collects the compiled pages and row images of each written row.
pub struct Combiner {
    assets: BytesAssetProvider,
    scenes: Vec<Scene>,
    rows: Vec<usize>,
}

impl Combiner {
    /// Start with the template assets. Row images layer on top.
    pub fn new(assets: BytesAssetProvider) -> Self {
        Self {
            assets,
            scenes: Vec::new(),
            rows: Vec::new(),
        }
    }

    /// Add the pages and images of one written row.
    ///
    /// Row image ids hold the row index, so rows never share an id.
    pub fn add(&mut self, row: usize, scenes: Vec<Scene>, images: Vec<(String, Arc<[u8]>)>) {
        for (id, bytes) in images {
            self.assets.register(&id, AssetKind::Image, bytes);
        }
        self.scenes.extend(scenes);
        self.rows.push(row);
    }

    /// Encode the combined PDF into memory.
    ///
    /// Row reports already carry the export advisories, so this drops them.
    pub fn finish(
        self,
        options: BatchExportOptions,
        fonts: &dyn FontProvider,
        report_rows: &[RowResult],
    ) -> Result<CombinedBytes, String> {
        let excluded: Vec<usize> = report_rows
            .iter()
            .filter(|row| row.failure.is_some())
            .map(|row| row.row)
            .collect();
        if self.scenes.is_empty() {
            return Err(
                "combined PDF not written: no row succeeded. Fix the failed rows and rerun"
                    .to_owned(),
            );
        }
        let scenes = match options.impose {
            Some(impose_opts) => impose_scenes(&self.scenes, impose_opts)
                .map_err(|err| format!("combined PDF not written: {}", err.message))?,
            None => self.scenes,
        };
        let pages: Vec<usize> = (1..=scenes.len()).collect();
        let (bytes, _advisories) =
            encode_batch_pdf(options, &scenes, &pages, fonts, &self.assets, None).map_err(
                |diagnostics| {
                    let messages: Vec<&str> =
                        diagnostics.iter().map(|d| d.message.as_str()).collect();
                    format!("combined PDF not written: {}", messages.join("; "))
                },
            )?;
        Ok(CombinedBytes {
            bytes,
            pages: scenes.len(),
            rows: self.rows,
            excluded,
        })
    }
}
