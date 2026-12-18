//! Document-level compile session: prepare a document once, compile any page.
//!
//! [`DocumentPrep`] runs data binding, markdown resolution, import scopes, and
//! token resolution once. [`PageCompiler`] borrows it and builds the
//! document-wide lookups and pre-passes once (auto-layout lowering first).
//! Wiring only.

mod compile;
mod fonts;
mod label_ink;
pub(super) mod layout;
mod motion_frame;
mod page;
mod prep;

pub(in crate::compile) use label_ink::{chart_inks, label_inks};
pub use layout::LayoutStats;
pub use page::PageCompiler;
pub use prep::DocumentPrep;
