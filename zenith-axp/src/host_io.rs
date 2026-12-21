//! Per-engine native host I/O for the Zenith render pipeline.
//!
//! Mirrors `zenith-cli/src/native.rs` and `zenith-cli/src/commands/fonts.rs`
//! without any process-global `OnceLock` read root, so multiple
//! [`crate::ZenithSessionEngine`] instances in one process may each confine
//! reads to their own directory.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use rayon::prelude::*;
use zenith_core::LocalFontEntry;
use zenith_pipeline::{
    ConfigFile, ConfigSource, FsConfig, FsError, FsErrorKind, Host, IgnoreWarnings,
    LocalFontSource, PageRunner, SourceFs,
};

/// Upper bound on page worker threads.
const MAX_PAGE_THREADS: usize = 8;

/// Per-engine owned native host bundle producing a [`Host<'_>`] without
/// relying on a process-global read root.
#[derive(Debug, Clone)]
pub struct ScopedHost {
    fs: NativeFs,
    config: NativeConfig,
}

impl ScopedHost {
    /// Creates an unconfined native host bundle.
    #[must_use]
    pub fn unconfined() -> Self {
        Self {
            fs: NativeFs::unconfined(),
            config: NativeConfig::unconfined(),
        }
    }

    /// Creates a native host bundle whose project reads are confined to `root`.
    #[must_use]
    pub fn confined(root: PathBuf) -> Self {
        let raw_root = lexical_root(&root);
        let canonical = canonicalize_root(root);
        Self {
            fs: NativeFs::from_roots(canonical.clone(), raw_root.clone()),
            config: NativeConfig {
                fs: NativeFs::from_roots(canonical, raw_root),
            },
        }
    }

    /// Builds a [`Host`] borrowing this bundle's scoped filesystem and config.
    #[must_use]
    pub fn as_host(&self) -> Host<'_> {
        Host::new(&self.fs, &self.config)
            .with_local_fonts(&NativeLocalFonts)
            .with_runner(&ThreadPoolRunner)
            .with_warnings(&IgnoreWarnings)
    }
}

/// Project files on local disk through `std::fs`, optionally confined to a
/// per-instance canonical root directory.
#[derive(Debug, Clone, Default)]
pub struct NativeFs {
    read_root: Option<PathBuf>,
    raw_root: Option<PathBuf>,
    cwd: Option<PathBuf>,
}

impl NativeFs {
    /// Creates an unconfined [`NativeFs`].
    #[must_use]
    pub const fn unconfined() -> Self {
        Self {
            read_root: None,
            raw_root: None,
            cwd: None,
        }
    }

    /// Creates a [`NativeFs`] confining reads to `root` (canonicalized once at construction).
    #[must_use]
    pub fn confined(root: PathBuf) -> Self {
        let raw_root = lexical_root(&root);
        Self::from_roots(canonicalize_root(root), raw_root)
    }

    fn from_roots(canonical: PathBuf, raw_root: PathBuf) -> Self {
        let cwd = std::env::current_dir().ok();
        Self {
            read_root: Some(canonical),
            raw_root: Some(raw_root),
            cwd,
        }
    }

    fn allowed<'a>(&self, path: &'a Path) -> Result<Cow<'a, Path>, FsError> {
        let Some(root) = self.read_root.as_ref() else {
            return Ok(Cow::Borrowed(path));
        };
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else if let Some(cwd) = &self.cwd {
            cwd.join(path)
        } else {
            std::env::current_dir()
                .map_err(|e| FsError::other(e.to_string()))?
                .join(path)
        };
        let lexical = zenith_pipeline::path::normalize_lexically(&absolute);
        let canonical = std::fs::canonicalize(&lexical).map_err(fs_error)?;
        let lexical_ok = lexical.starts_with(root)
            || self
                .raw_root
                .as_ref()
                .is_some_and(|raw| lexical.starts_with(raw));
        if lexical_ok && canonical.starts_with(root) {
            Ok(Cow::Owned(canonical))
        } else {
            Err(FsError::other(format!(
                "'{}' is outside the workspace root '{}'",
                path.display(),
                root.display()
            )))
        }
    }
}

impl SourceFs for NativeFs {
    fn read(&self, path: &Path) -> Result<Vec<u8>, FsError> {
        std::fs::read(self.allowed(path)?).map_err(fs_error)
    }

    fn read_to_string(&self, path: &Path) -> Result<String, FsError> {
        std::fs::read_to_string(self.allowed(path)?).map_err(fs_error)
    }

    fn exists(&self, path: &Path) -> bool {
        self.allowed(path).is_ok_and(|p| p.exists())
    }

    fn is_file(&self, path: &Path) -> bool {
        self.allowed(path).is_ok_and(|p| p.is_file())
    }

    fn refusal(&self, path: &Path) -> Option<FsError> {
        self.allowed(path)
            .err()
            .filter(|e| e.kind != FsErrorKind::NotFound)
    }
}

/// Unconfined access strictly for the user's global config at `$HOME`.
struct UserFs;

impl SourceFs for UserFs {
    fn read(&self, path: &Path) -> Result<Vec<u8>, FsError> {
        std::fs::read(path).map_err(fs_error)
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }
}

fn lexical_root(root: &Path) -> PathBuf {
    let abs = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir().map_or_else(|_| root.to_path_buf(), |cwd| cwd.join(root))
    };
    zenith_pipeline::path::normalize_lexically(&abs)
}

/// Canonicalizes `root`, falling back to lexical normalization against the
/// current working directory when the path does not exist on disk.
#[must_use]
pub fn canonicalize_root(root: PathBuf) -> PathBuf {
    std::fs::canonicalize(&root).unwrap_or_else(|_| lexical_root(&root))
}

fn fs_error(e: std::io::Error) -> FsError {
    if e.kind() == ErrorKind::NotFound {
        FsError::not_found(e.to_string())
    } else {
        FsError::other(e.to_string())
    }
}

/// The global config at `$HOME/.config/zenith/config.kdl`, or `None` when
/// `$HOME` is unset.
#[must_use]
pub fn global_config_path() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".config").join("zenith").join("config.kdl"))
}

/// Config on local disk: global config at [`global_config_path`] and the
/// nearest `.zenith.kdl` walking up from the document directory, using a
/// per-instance [`NativeFs`] for local config reads.
#[derive(Debug, Clone, Default)]
pub struct NativeConfig {
    fs: NativeFs,
}

impl NativeConfig {
    /// Creates an unconfined [`NativeConfig`].
    #[must_use]
    pub const fn unconfined() -> Self {
        Self {
            fs: NativeFs::unconfined(),
        }
    }

    /// Creates a [`NativeConfig`] confining local config reads to `root`.
    #[must_use]
    pub fn confined(root: PathBuf) -> Self {
        Self {
            fs: NativeFs::confined(root),
        }
    }
}

impl ConfigSource for NativeConfig {
    fn global(&self) -> Result<Option<ConfigFile>, String> {
        FsConfig::new(&UserFs, global_config_path()).global()
    }

    fn local(&self, start_dir: &Path) -> Result<Option<ConfigFile>, String> {
        FsConfig::new(&self.fs, None).local(start_dir)
    }
}

/// Fonts in the OS font directories, scanned through the metadata index in
/// the user cache directory.
#[derive(Debug, Clone, Copy, Default)]
pub struct NativeLocalFonts;

impl LocalFontSource for NativeLocalFonts {
    fn faces(&self, wanted: &BTreeSet<String>) -> Vec<LocalFontEntry> {
        zenith_core::filter_wanted_families(
            zenith_core::scan_font_dirs(&os_font_dirs(), font_index_path().as_deref()),
            wanted,
        )
    }

    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        std::fs::read(path).ok()
    }
}

static PAGE_POOL: LazyLock<Option<rayon::ThreadPool>> = LazyLock::new(|| {
    let threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .min(MAX_PAGE_THREADS);
    if threads <= 1 {
        return None;
    }
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .ok()
});

fn cached_page_pool() -> Option<&'static rayon::ThreadPool> {
    PAGE_POOL.as_ref()
}

/// Runs page jobs on a cached pool of `min(available_parallelism, 8)` threads.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadPoolRunner;

impl PageRunner for ThreadPoolRunner {
    fn run(&self, count: usize, job: &(dyn Fn(usize) + Sync)) {
        if count <= 1 {
            (0..count).for_each(job);
            return;
        }
        match cached_page_pool() {
            Some(pool) => pool.install(|| (0..count).into_par_iter().for_each(job)),
            None => (0..count).for_each(job),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

/// Path of the local-font metadata index file, or `None` when the user cache
/// directory cannot be named.
#[must_use]
pub fn font_index_path() -> Option<PathBuf> {
    cache_root().map(|d| d.join("zenith").join("font-index-v1.txt"))
}

#[cfg(target_os = "linux")]
fn cache_root() -> Option<PathBuf> {
    match std::env::var_os("XDG_CACHE_HOME") {
        Some(x) if !x.is_empty() => Some(PathBuf::from(x)),
        _ => home_dir().map(|h| h.join(".cache")),
    }
}

#[cfg(target_os = "macos")]
fn cache_root() -> Option<PathBuf> {
    home_dir().map(|h| h.join("Library/Caches"))
}

#[cfg(target_os = "windows")]
fn cache_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn cache_root() -> Option<PathBuf> {
    None
}

/// The OS font directories to scan for local/system fonts, most-canonical first.
#[cfg(target_os = "linux")]
#[must_use]
pub fn os_font_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
    ];
    if let Some(home) = home_dir() {
        dirs.push(home.join(".fonts"));
        dirs.push(home.join(".local/share/fonts"));
    }
    dirs
}

/// The OS font directories to scan for local/system fonts, most-canonical first.
#[cfg(target_os = "macos")]
#[must_use]
pub fn os_font_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![
        PathBuf::from("/System/Library/Fonts"),
        PathBuf::from("/Library/Fonts"),
    ];
    if let Some(home) = home_dir() {
        dirs.push(home.join("Library/Fonts"));
    }
    dirs
}

/// The OS font directories to scan for local/system fonts, most-canonical first.
#[cfg(target_os = "windows")]
#[must_use]
pub fn os_font_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(windir).join("Fonts"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("Microsoft/Windows/Fonts"));
    }
    dirs
}

/// Fallback for any other target OS: no known system font locations.
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
#[must_use]
pub fn os_font_dirs() -> Vec<PathBuf> {
    Vec::new()
}
