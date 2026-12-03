//! Per-series node tags for chart `series` reveal.
//!
//! When node groups or motion are on, every pass that draws one series
//! (bars, area fill, line, markers, value labels) is wrapped in
//! `BeginNode { id: "<chart>#series/<index>/<label>" }`. The HTML presenter
//! toggles those groups and the raster motion compile strips hidden ones.
//! Draw order is unchanged, and charts compile byte-identically otherwise.

use zenith_core::ChartSeries;

use crate::compile::ctx::NodeCtx;
use crate::ir::SceneCommand;

/// The id prefix of every series tag of `chart_id`.
#[must_use]
pub(in crate::compile) fn series_prefix(chart_id: &str) -> String {
    format!("{chart_id}#series/")
}

/// Wraps series draws in node tags when tagging is on.
#[derive(Debug, Clone, Copy)]
pub(super) struct SeriesTag<'a> {
    chart_id: &'a str,
    enabled: bool,
}

impl<'a> SeriesTag<'a> {
    pub(super) fn new(chart_id: &'a str, cx: NodeCtx<'_>) -> Self {
        Self {
            chart_id,
            enabled: cx.emit_node_groups || cx.motion_states.is_some(),
        }
    }

    /// Open the tag of series `index`.
    pub(super) fn begin(
        self,
        commands: &mut Vec<SceneCommand>,
        index: usize,
        series: &ChartSeries,
    ) {
        if self.enabled {
            commands.push(SceneCommand::BeginNode {
                id: format!(
                    "{}{index}/{}",
                    series_prefix(self.chart_id),
                    series.label.as_deref().unwrap_or("")
                ),
                motion_key: None,
            });
        }
    }

    /// Close the tag opened by [`SeriesTag::begin`].
    pub(super) fn end(self, commands: &mut Vec<SceneCommand>) {
        if self.enabled {
            commands.push(SceneCommand::EndNode);
        }
    }
}

/// Whether the tag suffix `rest` (`"<index>/<label>"`) matches a `series`
/// spec: `all`, the index, or the label.
#[must_use]
pub(in crate::compile) fn series_matches(rest: &str, spec: &str) -> bool {
    let (index, label) = rest.split_once('/').unwrap_or((rest, ""));
    spec == "all" || spec == index || (!label.is_empty() && spec == label)
}
