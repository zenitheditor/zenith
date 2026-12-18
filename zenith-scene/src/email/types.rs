//! Public data structures for email compilation.

use std::sync::Arc;

use zenith_core::Diagnostic;

/// Preloaded image bytes supplied by the host/pipeline for CID embedding.
///
/// `zenith-scene` performs no file I/O; callers read bytes up front and pass
/// them in a deterministic `BTreeMap` keyed by asset id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreloadedEmailAsset {
    pub mime: String,
    pub bytes: Arc<[u8]>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Options controlling single-page email compilation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmailCompileOptions {
    pub page_index: usize,
    pub inline_images_as_cid: bool,
    pub max_width_px: f64,
}

impl Default for EmailCompileOptions {
    fn default() -> Self {
        Self {
            page_index: 0,
            inline_images_as_cid: true,
            max_width_px: 600.0,
        }
    }
}

/// An inline MIME attachment referenced by `cid:<cid>` in compiled HTML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmailAttachment {
    pub cid: String,
    pub mime: String,
    pub bytes: Arc<[u8]>,
}

/// Compiled HTML + plain-text email bundle with CID attachments and diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct EmailOutput {
    pub html: String,
    pub text: String,
    pub attachments: Vec<EmailAttachment>,
    pub diagnostics: Vec<Diagnostic>,
}
