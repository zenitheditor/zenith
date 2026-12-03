//! Render command dispatch.
mod frames;
mod output;
mod run;
mod svg;
mod video;
pub(super) use run::dispatch_render;
