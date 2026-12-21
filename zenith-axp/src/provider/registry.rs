//! Capability registry, grant helpers, path confinement helpers, and provider builder.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use axp_core::{
    Error as AxpError, InProcessProvider, InvocationContext, Provider, RuntimeCapability,
};
use axp_proto::CapabilityAnnotations;
pub use axp_studio::{
    PathConfinement, resolve_workspace_input_path, resolve_workspace_output_path,
};
use serde_json::Value;

use crate::controller::LiveStudioController;
use crate::engine::ZenithSessionEngine;
use crate::error::ZenithAxpError;
use crate::provider::{doc, editor, merge, render, ui, workspace};

/// Canonical list of all 22 Zenith capability names exposed by the `"zenith"` provider.
pub const ZENITH_CAPABILITY_NAMES: &[&str] = &[
    "zenith.schema.get",
    "zenith.fonts.list",
    "zenith.doc.validate",
    "zenith.doc.inspect",
    "zenith.doc.tokens",
    "zenith.doc.fmt",
    "zenith.doc.fix",
    "zenith.doc.tx",
    "zenith.doc.theme_new",
    "zenith.render.page",
    "zenith.perceive.page",
    "zenith.merge.run",
    "zenith.editor.open",
    "zenith.editor.command",
    "zenith.editor.render",
    "zenith.editor.sessions",
    "zenith.editor.close",
    "zenith.workspace.scratch",
    "zenith.workspace.candidate",
    "zenith.workspace.promote",
    "zenith.workspace.finalize",
    "zenith.ui.action",
];

/// Returns `RuntimeCapability::Tool(...)` grants for every Zenith in-process capability.
#[must_use]
pub fn all_zenith_capabilities() -> Vec<RuntimeCapability> {
    ZENITH_CAPABILITY_NAMES
        .iter()
        .map(|name| RuntimeCapability::Tool((*name).to_owned()))
        .collect()
}

/// Returns full default session capability grants for Zenith sessions:
/// every Zenith tool capability plus wildcard artifact read and workspace fs grants.
#[must_use]
pub fn all_zenith_session_capabilities() -> Vec<RuntimeCapability> {
    let mut caps = all_zenith_capabilities();
    caps.push(RuntimeCapability::ArtifactRead(None));
    caps.push(RuntimeCapability::FsReadWorkspace(PathBuf::new()));
    caps.push(RuntimeCapability::FsWriteWorkspace(PathBuf::new()));
    caps
}

/// Returns full default session capability grants as wire [`axp_proto::Capability`] values.
#[must_use]
pub fn all_zenith_session_wire_capabilities() -> Vec<axp_proto::Capability> {
    all_zenith_session_capabilities()
        .into_iter()
        .map(|cap| axp_proto::Capability(cap.to_string()))
        .collect()
}

pub(crate) fn read_only_annotations() -> Option<CapabilityAnnotations> {
    Some(
        CapabilityAnnotations::new()
            .with_read_only(true)
            .with_destructive(false)
            .with_idempotent(true)
            .with_requires_approval(false),
    )
}

pub(crate) fn mutating_annotations(idempotent: bool) -> Option<CapabilityAnnotations> {
    Some(
        CapabilityAnnotations::new()
            .with_read_only(false)
            .with_destructive(false)
            .with_idempotent(idempotent)
            .with_requires_approval(false),
    )
}

pub(crate) fn destructive_approval_annotations() -> Option<CapabilityAnnotations> {
    Some(
        CapabilityAnnotations::new()
            .with_read_only(false)
            .with_destructive(true)
            .with_idempotent(false)
            .with_requires_approval(true),
    )
}

pub(crate) fn optional_str<'a>(params: &'a Value, field: &str) -> Option<&'a str> {
    params
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn optional_bool(params: &Value, field: &str) -> Result<Option<bool>, AxpError> {
    match params.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(v)) => Ok(Some(*v)),
        Some(_) => Err(AxpError::InvalidParams {
            reason: format!("parameter `{field}` must be a boolean"),
        }),
    }
}

pub(crate) fn required_string<'a>(params: &'a Value, field: &str) -> Result<&'a str, AxpError> {
    params
        .get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AxpError::InvalidParams {
            reason: format!("missing or empty string parameter `{field}`"),
        })
}

pub(crate) fn optional_usize(params: &Value, field: &str) -> Result<Option<usize>, AxpError> {
    let Some(raw) = params.get(field) else {
        return Ok(None);
    };
    if raw.is_null() {
        return Ok(None);
    }
    let Some(val) = raw.as_u64() else {
        return Err(AxpError::InvalidParams {
            reason: format!("parameter `{field}` must be a non-negative integer"),
        });
    };
    usize::try_from(val)
        .map(Some)
        .map_err(|_| AxpError::InvalidParams {
            reason: format!("parameter `{field}` exceeds usize::MAX ({val})"),
        })
}

pub(crate) fn optional_f64(params: &Value, field: &str) -> Option<f64> {
    params.get(field).and_then(Value::as_f64)
}

pub(crate) fn resolve_read_root(
    confinement: &PathConfinement,
    ctx: &InvocationContext,
) -> Result<PathBuf, AxpError> {
    if let Some(root) = &confinement.read_root {
        return Ok(root.clone());
    }
    if let Some(ws) = ctx.workspace.as_ref() {
        return Ok(ws.root().to_path_buf());
    }
    Err(AxpError::InvalidParams {
        reason: "no workspace root configured for filesystem access".to_owned(),
    })
}

pub(crate) fn resolve_write_root(
    confinement: &PathConfinement,
    ctx: &InvocationContext,
) -> Result<PathBuf, AxpError> {
    if let Some(root) = &confinement.write_root {
        return Ok(root.clone());
    }
    if let Some(ws) = ctx.workspace.as_ref() {
        return Ok(ws.root().to_path_buf());
    }
    Err(AxpError::InvalidParams {
        reason: "no workspace root configured for filesystem write access".to_owned(),
    })
}

pub(crate) fn require_fs_grant(
    enforce_fs_grants: bool,
    ctx: &InvocationContext,
    target: &Path,
    write: bool,
) -> Result<(), AxpError> {
    if !enforce_fs_grants {
        return Ok(());
    }
    let abs_cap = if write {
        RuntimeCapability::FsWrite(target.to_path_buf())
    } else {
        RuntimeCapability::FsRead(target.to_path_buf())
    };
    if ctx.effective_capabilities.permits(&abs_cap) {
        return Ok(());
    }
    if let Some(ws) = ctx.workspace.as_ref() {
        let ws_root = std::fs::canonicalize(ws.root()).unwrap_or_else(|_| ws.root().to_path_buf());
        if let Ok(rel) = target.strip_prefix(&ws_root) {
            let rel_cap = if write {
                RuntimeCapability::FsWriteWorkspace(rel.to_path_buf())
            } else {
                RuntimeCapability::FsReadWorkspace(rel.to_path_buf())
            };
            if ctx.effective_capabilities.permits(&rel_cap) {
                return Ok(());
            }
        }
    }
    Err(AxpError::CapabilityDenied {
        required: if write {
            "fs.write($workspace)".to_owned()
        } else {
            "fs.read($workspace)".to_owned()
        },
    })
}

/// Deferred source resolution so blocking file reads run on `spawn_blocking`.
pub(crate) enum ResolvedSourceParam {
    Ready(Option<String>, Option<PathBuf>),
    ReadFile { path: PathBuf, dir: Option<PathBuf> },
}

impl ResolvedSourceParam {
    pub(crate) async fn load(self) -> Result<(Option<String>, Option<PathBuf>), AxpError> {
        match self {
            Self::Ready(src, dir) => Ok((src, dir)),
            Self::ReadFile { path, dir } => {
                let text = tokio::task::spawn_blocking(move || {
                    std::fs::read_to_string(&path)
                        .map_err(|err| format!("failed to read `{}`: {err}", path.display()))
                })
                .await
                .map_err(|e| AxpError::JobSpawn {
                    reason: format!("worker task failed: {e}"),
                })?
                .map_err(|reason| AxpError::JobSpawn { reason })?;
                Ok((Some(text), dir))
            }
        }
    }
}

/// Resolves optional `source` or confined `path` parameter into source text + optional dir.
pub(crate) fn resolve_source_param(
    params: &Value,
    confinement: &PathConfinement,
    enforce_fs_grants: bool,
    ctx: &InvocationContext,
) -> Result<ResolvedSourceParam, AxpError> {
    if let Some(source) = params.get("source").and_then(Value::as_str) {
        let project_dir = match optional_str(params, "project_dir") {
            Some(raw_dir) => {
                let root = resolve_read_root(confinement, ctx)?;
                let resolved = resolve_workspace_input_path(&root, raw_dir)?;
                require_fs_grant(enforce_fs_grants, ctx, &resolved, false)?;
                Some(resolved)
            }
            None => None,
        };
        return Ok(ResolvedSourceParam::Ready(
            Some(source.to_owned()),
            project_dir,
        ));
    }
    if let Some(raw_path) = optional_str(params, "path") {
        let root = resolve_read_root(confinement, ctx)?;
        let resolved = resolve_workspace_input_path(&root, raw_path)?;
        require_fs_grant(enforce_fs_grants, ctx, &resolved, false)?;
        let dir = resolved.parent().map(PathBuf::from);
        return Ok(ResolvedSourceParam::ReadFile {
            path: resolved,
            dir,
        });
    }
    let project_dir = match optional_str(params, "project_dir") {
        Some(raw_dir) => {
            let root = resolve_read_root(confinement, ctx)?;
            let resolved = resolve_workspace_input_path(&root, raw_dir)?;
            require_fs_grant(enforce_fs_grants, ctx, &resolved, false)?;
            Some(resolved)
        }
        None => None,
    };
    Ok(ResolvedSourceParam::Ready(None, project_dir))
}

#[derive(Clone)]
pub(crate) struct ProviderState {
    pub(crate) engine: ZenithSessionEngine,
    pub(crate) confinement: PathConfinement,
    pub(crate) enforce_fs_grants: bool,
    pub(crate) live_controller: Arc<RwLock<Option<LiveStudioController>>>,
}

macro_rules! register_cap {
    (
        $builder:ident,
        $name:expr,
        $desc:expr,
        $sig:expr,
        $in_schema:expr,
        $out_schema:expr,
        $ann:expr,
        move |$params:pat_param, $ctx:pat_param| $body:block
    ) => {{
        let cap_name: &'static str = $name;
        let schema: serde_json::Value = $in_schema;
        let schema_for_check = schema.clone();
        $builder = $builder.capability_with_meta(
            cap_name,
            $desc,
            $sig,
            schema,
            $out_schema,
            $ann,
            move |__params, __ctx| {
                let fut: std::pin::Pin<
                    Box<
                        dyn Future<Output = Result<axp_core::InProcessOutput, axp_core::Error>>
                            + Send,
                    >,
                > = match crate::schema::validate_params_against_schema(
                    cap_name,
                    __params,
                    &schema_for_check,
                ) {
                    Err(err) => Box::pin(async move { Err(err) }),
                    Ok(()) => {
                        let $params = __params;
                        let $ctx = __ctx;
                        $body
                    }
                };
                fut
            },
        );
    }};
}

pub(crate) use register_cap;

/// Builds the in-process `"zenith"` [`Provider`] wired to `engine` with default confinement.
pub fn build_zenith_provider(
    engine: ZenithSessionEngine,
) -> Result<Arc<dyn Provider>, ZenithAxpError> {
    build_zenith_provider_with_roots(engine, PathConfinement::default())
}

/// Builds the in-process `"zenith"` [`Provider`] with explicit [`PathConfinement`].
pub fn build_zenith_provider_with_roots(
    engine: ZenithSessionEngine,
    confinement: PathConfinement,
) -> Result<Arc<dyn Provider>, ZenithAxpError> {
    build_zenith_provider_with_options(engine, confinement, false)
}

/// Builds the in-process `"zenith"` [`Provider`] with explicit [`PathConfinement`] and
/// optional `fs.read` / `fs.write` capability grant enforcement.
pub fn build_zenith_provider_with_options(
    engine: ZenithSessionEngine,
    confinement: PathConfinement,
    enforce_fs_grants: bool,
) -> Result<Arc<dyn Provider>, ZenithAxpError> {
    build_zenith_provider_with_controller(
        engine,
        confinement,
        enforce_fs_grants,
        Arc::new(RwLock::new(None)),
    )
}

/// Builds the in-process `"zenith"` [`Provider`] with explicit [`PathConfinement`],
/// optional `fs.read` / `fs.write` capability grant enforcement, and a shared
/// [`LiveStudioController`] slot for `zenith.ui.action`.
pub fn build_zenith_provider_with_controller(
    engine: ZenithSessionEngine,
    confinement: PathConfinement,
    enforce_fs_grants: bool,
    live_controller: Arc<RwLock<Option<LiveStudioController>>>,
) -> Result<Arc<dyn Provider>, ZenithAxpError> {
    let state = ProviderState {
        engine,
        confinement,
        enforce_fs_grants,
        live_controller,
    };
    let builder = InProcessProvider::builder("zenith");
    let builder = doc::register(builder, &state);
    let builder = render::register(builder, &state);
    let builder = merge::register(builder, &state);
    let builder = editor::register(builder, &state);
    let builder = workspace::register(builder, &state);
    let builder = ui::register(builder, &state);
    Ok(Arc::new(builder.build()?))
}
