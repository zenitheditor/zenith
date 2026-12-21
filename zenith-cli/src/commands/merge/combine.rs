//! Combined PDF outcome type for `zenith merge --combine`.

use std::path::PathBuf;

/// The outcome of `--combine`.
#[derive(Debug)]
pub struct CombinedResult {
    /// The combined file path as given.
    pub path: PathBuf,
    /// Pages in the written file. Zero when nothing is written.
    pub pages: usize,
    /// 0-based CSV rows in the file, in CSV order.
    pub rows: Vec<usize>,
    /// 0-based CSV rows left out because they failed, in CSV order.
    pub excluded: Vec<usize>,
    /// `None` = written. `Some(reason)` = nothing written.
    pub failure: Option<String>,
}
