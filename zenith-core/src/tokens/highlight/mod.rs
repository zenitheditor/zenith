//! Syntax highlighting for `code` nodes: the external `oxidoc-highlight`
//! languages plus Zenith's own KDL.

mod kdl;
mod scan;

pub use scan::{is_supported, scan, supported_languages};
