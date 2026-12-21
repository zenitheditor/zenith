//! Live studio UI action capability dispatching `StudioAction` to an attached controller.

use axp_core::{Error as AxpError, InProcessOutput, InProcessProviderBuilder};

use crate::controller::StudioAction;
use crate::provider::registry::{ProviderState, mutating_annotations, register_cap};
use crate::schema::ui_action_schema;

pub(crate) fn register(
    mut b: InProcessProviderBuilder,
    state: &ProviderState,
) -> InProcessProviderBuilder {
    let st = state.clone();
    register_cap!(
        b,
        "zenith.ui.action",
        "Dispatch a live studio UI action (selection, viewport, tool, undo/redo, save/reload, command, UI tree refresh).",
        "zenith.ui.action(action: string, ...): object",
        ui_action_schema(),
        None,
        mutating_annotations(false),
        move |params, _ctx| {
            let st = st.clone();
            let params = params.clone();
            Box::pin(async move {
                let action: StudioAction =
                    serde_json::from_value(params).map_err(|err| AxpError::InvalidParams {
                        reason: format!("invalid zenith.ui.action payload: {err}"),
                    })?;
                let controller = st
                    .live_controller
                    .read()
                    .ok()
                    .and_then(|guard| guard.clone());
                let Some(controller) = controller else {
                    return Err(AxpError::InvalidParams {
                        reason: format!(
                            "no live studio controller is attached for action `{}`",
                            action.kind()
                        ),
                    });
                };
                let result = controller
                    .dispatch(action)
                    .await
                    .map_err(|reason| AxpError::JobSpawn { reason })?;
                let payload = serde_json::to_value(result).map_err(|err| AxpError::JobSpawn {
                    reason: format!("failed to serialize StudioActionResult: {err}"),
                })?;
                InProcessOutput::json(&payload)
            })
        }
    );
    b
}
