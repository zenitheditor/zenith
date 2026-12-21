//! Thin wrapper around [`zenith_pipeline::merge`] filename helpers.

pub use zenith_pipeline::merge::sanitize_filename;

use crate::commands::render::BatchFormat;

pub(super) fn row_filenames(stem: &str, page_count: usize, format: BatchFormat) -> Vec<String> {
    zenith_pipeline::merge::row_filenames(stem, page_count, format.into())
}
