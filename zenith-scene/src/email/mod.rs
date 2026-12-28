//! Responsive table-based HTML and plain-text email compilation.
//!
//! Wiring-only root; logic lives in `types`, `validate`, `style`, `html`, and
//! `text`.

mod html;
mod style;
mod table;
mod text;
mod types;
mod validate;

pub use html::{compile_email_page, compile_email_page_with_lang};
pub use types::{EmailAttachment, EmailCompileOptions, EmailOutput, PreloadedEmailAsset};
pub use validate::{GMAIL_CLIP_BYTES, escape_html, sanitize_cid, sanitize_url};
