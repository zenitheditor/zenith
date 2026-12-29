//! The native host of the render pipeline: `std::fs` files, `$HOME` config,
//! OS font directories, a bounded page thread pool, and stderr warnings.
//!
//! Every CLI command that parses, validates, compiles, or renders passes
//! [`host`] to `zenith-pipeline`. The browser editor passes an in-memory
//! host instead, so both report the same diagnostics and bytes.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use zenith_pipeline::{Clock, Host, WarningSink};

pub use zenith_axp::host_io::{
    NativeConfig, NativeFs, NativeLocalFonts, ThreadPoolRunner, font_index_path,
    global_config_path, os_font_dirs,
};

static DEFAULT_FS: NativeFs = NativeFs::unconfined();
static DEFAULT_CONFIG: NativeConfig = NativeConfig::unconfined();
static CLOCK_ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);
static DEFAULT_CLOCK: NativeClock = NativeClock;

/// Monotonic clock backed by [`std::time::Instant`].
struct NativeClock;

impl Clock for NativeClock {
    fn now(&self) -> Duration {
        CLOCK_ORIGIN.elapsed()
    }
}

/// The native host: [`NativeFs`], [`NativeConfig`], [`NativeLocalFonts`],
/// [`ThreadPoolRunner`], and [`StderrWarnings`].
#[must_use]
pub fn host() -> Host<'static> {
    Host::new(&DEFAULT_FS, &DEFAULT_CONFIG)
        .with_local_fonts(&NativeLocalFonts)
        .with_runner(&ThreadPoolRunner)
        .with_warnings(&StderrWarnings)
        .with_clock(&DEFAULT_CLOCK)
}

/// Prints each warning to stderr as `warning: <message>`.
#[derive(Debug, Clone, Copy, Default)]
pub struct StderrWarnings;

impl WarningSink for StderrWarnings {
    fn warn(&self, message: &str) {
        eprintln!("warning: {message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use zenith_pipeline::{ConfigSource, FsErrorKind, PageRunner, SourceFs};

    #[test]
    fn missing_file_is_not_found_with_os_text() {
        let fs = NativeFs::unconfined();
        let err = fs
            .read(Path::new("/no/such/zenith/file.zen"))
            .expect_err("missing");
        assert_eq!(err.kind, FsErrorKind::NotFound);
        let os_text = std::fs::read("/no/such/zenith/file.zen")
            .expect_err("missing")
            .to_string();
        assert_eq!(err.message, os_text);
    }

    #[test]
    fn directory_read_is_other() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fs = NativeFs::unconfined();
        let err = fs.read(dir.path()).expect_err("directory");
        assert_eq!(err.kind, FsErrorKind::Other);
        assert!(fs.exists(dir.path()));
        assert!(!fs.is_file(dir.path()));
    }

    #[test]
    fn local_config_walks_up_on_disk() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(".zenith.kdl"), b"diagnostics {}\n").expect("write");
        let nested = dir.path().join("a").join("b");
        std::fs::create_dir_all(&nested).expect("mkdir");
        let found = NativeConfig::unconfined()
            .local(&nested)
            .expect("read")
            .expect("found");
        assert_eq!(found.path, dir.path().join(".zenith.kdl"));
    }

    #[test]
    fn thread_pool_runs_every_job_once() {
        let hits: Vec<AtomicUsize> = (0..32).map(|_| AtomicUsize::new(0)).collect();
        ThreadPoolRunner.run(32, &|i| {
            if let Some(h) = hits.get(i) {
                h.fetch_add(1, Ordering::SeqCst);
            }
        });
        assert!(hits.iter().all(|h| h.load(Ordering::SeqCst) == 1));
    }
}
