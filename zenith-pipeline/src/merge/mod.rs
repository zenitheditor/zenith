//! Wasm-safe mail-merge engine over [`Host`](crate::Host) I/O traits.

mod batch;
mod bindings;
mod blocking;
mod combine;
mod manifest;
mod names;
mod run;

pub use batch::{
    BatchExportOptions, BatchFormat, BatchLayout, encode_batch_pdf, encode_batch_scene,
    load_batch_policy,
};
pub use combine::{CombinedBytes, Combiner, check_combine};
pub use manifest::{ManifestCombinedData, ManifestRowData, MergeManifestData, build_manifest_data};
pub use names::{row_filenames, sanitize_filename};
pub use run::{
    MergeError, MergeInput, MergeReport, RowOutput, RowResult, run_merge, run_merge_with_combine,
};
