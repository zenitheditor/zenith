//! Document, schema, font, transaction, and theme capabilities.

use std::collections::BTreeSet;

use axp_core::{InProcessOutput, InProcessProviderBuilder};
use serde_json::{Value, json};
use zenith_core::color::{parse_rgb, rgb_to_hex};
use zenith_core::theme::{PaletteSpec, Scheme, synth_palette};
use zenith_core::{default_provider, scan_font_dirs};

use crate::engine::{
    STATE_URI_DOCUMENT_DIAGNOSTICS, STATE_URI_DOCUMENT_HISTORY, STATE_URI_DOCUMENT_OUTLINE,
    STATE_URI_DOCUMENT_SOURCE, STATE_URI_DOCUMENT_TOKENS, STATE_URI_EDITOR_SESSIONS,
    STATE_URI_PROJECT_SUMMARY, STATE_URI_SELECTION_ACTIVE, STATE_URI_WORKSPACE_FILES,
};
use crate::error::ZenithAxpError;
use crate::host_io::{font_index_path, os_font_dirs};
use crate::provider::registry::{
    ProviderState, ZENITH_CAPABILITY_NAMES, mutating_annotations, optional_bool, optional_str,
    read_only_annotations, register_cap, required_string, resolve_source_param,
};
use crate::schema::{
    doc_fix_schema, doc_fmt_schema, doc_inspect_schema, doc_theme_new_schema, doc_tokens_schema,
    doc_tx_schema, doc_validate_schema, fonts_list_schema, schema_get_schema,
};
use crate::server::{ZENITH_DESIGN_PROFILE, ZENITH_DESIGN_PROFILE_VERSION};

pub(crate) fn register(
    mut b: InProcessProviderBuilder,
    state: &ProviderState,
) -> InProcessProviderBuilder {
    // 1. zenith.schema.get
    register_cap!(
        b,
        "zenith.schema.get",
        "Return Zenith AXP profile metadata, capability catalog, and state URI list",
        "zenith.schema.get(topic?: overview|capabilities|state_uris|profile): object",
        schema_get_schema(),
        None,
        read_only_annotations(),
        move |params, _ctx| {
            let topic = optional_str(params, "topic")
                .unwrap_or("overview")
                .to_owned();
            Box::pin(async move {
                let state_uris = [
                    STATE_URI_PROJECT_SUMMARY,
                    STATE_URI_DOCUMENT_SOURCE,
                    STATE_URI_DOCUMENT_DIAGNOSTICS,
                    STATE_URI_DOCUMENT_OUTLINE,
                    STATE_URI_DOCUMENT_TOKENS,
                    STATE_URI_DOCUMENT_HISTORY,
                    STATE_URI_SELECTION_ACTIVE,
                    STATE_URI_EDITOR_SESSIONS,
                    STATE_URI_WORKSPACE_FILES,
                ];
                let payload = match topic.as_str() {
                    "capabilities" => json!({ "capabilities": ZENITH_CAPABILITY_NAMES }),
                    "state_uris" => json!({ "state_uris": state_uris }),
                    "profile" => json!({
                        "profile": ZENITH_DESIGN_PROFILE,
                        "version": ZENITH_DESIGN_PROFILE_VERSION,
                    }),
                    _ => json!({
                        "profile": ZENITH_DESIGN_PROFILE,
                        "version": ZENITH_DESIGN_PROFILE_VERSION,
                        "capability_count": ZENITH_CAPABILITY_NAMES.len(),
                        "capabilities": ZENITH_CAPABILITY_NAMES,
                        "state_uris": state_uris,
                    }),
                };
                InProcessOutput::json(&payload)
            })
        }
    );

    // 2. zenith.fonts.list
    register_cap!(
        b,
        "zenith.fonts.list",
        "List bundled and optionally local/system font families available to Zenith",
        "zenith.fonts.list(include_local?: boolean): { bundled, local }",
        fonts_list_schema(),
        None,
        read_only_annotations(),
        move |params, _ctx| {
            let include_local_res = optional_bool(params, "include_local");
            Box::pin(async move {
                let include_local = include_local_res?.unwrap_or(false);
                let result = tokio::task::spawn_blocking(move || {
                    let provider = default_provider();
                    let bundled_set: BTreeSet<String> =
                        provider.available_families().into_iter().collect();
                    let bundled: Vec<String> = bundled_set.iter().cloned().collect();
                    let local: Vec<String> = if include_local {
                        let entries = scan_font_dirs(&os_font_dirs(), font_index_path().as_deref());
                        let mut fams = BTreeSet::new();
                        for entry in entries {
                            if !bundled_set
                                .iter()
                                .any(|bf| bf.eq_ignore_ascii_case(&entry.family))
                            {
                                fams.insert(entry.family);
                            }
                        }
                        fams.into_iter().collect()
                    } else {
                        Vec::new()
                    };
                    json!({
                        "bundled": bundled,
                        "local": local,
                    })
                })
                .await
                .map_err(|e| ZenithAxpError::TaskJoin(e.to_string()).into_axp_error())?;
                InProcessOutput::json(&result)
            })
        }
    );

    // 3. zenith.doc.validate
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.doc.validate",
            "Parse and validate the active or supplied .zen document through zenith-pipeline",
            "zenith.doc.validate(source?: string, path?: string, project_dir?: string): object",
            doc_validate_schema(),
            None,
            read_only_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let resolved =
                    resolve_source_param(params, &st.confinement, st.enforce_fs_grants, &ctx);
                Box::pin(async move {
                    let (src, dir) = resolved?.load().await?;
                    let out = st
                        .engine
                        .validate_doc(src, dir)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    // 4. zenith.doc.inspect
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.doc.inspect",
            "Inspect page/node structure or a specific node by ID in a .zen document",
            "zenith.doc.inspect(source?: string, path?: string, node_id?: string): object",
            doc_inspect_schema(),
            None,
            read_only_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let node_id = optional_str(params, "node_id").map(str::to_owned);
                let resolved =
                    resolve_source_param(params, &st.confinement, st.enforce_fs_grants, &ctx);
                Box::pin(async move {
                    let (src, _dir) = resolved?.load().await?;
                    let out = st
                        .engine
                        .inspect_doc(src, node_id)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    // 5. zenith.doc.tokens
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.doc.tokens",
            "Resolve and list design tokens in the active or supplied .zen document",
            "zenith.doc.tokens(source?: string, path?: string, type_filter?: string): object",
            doc_tokens_schema(),
            None,
            read_only_annotations(),
            move |params, ctx| {
                let st = st.clone();
                let type_filter = optional_str(params, "type_filter").map(str::to_owned);
                let resolved =
                    resolve_source_param(params, &st.confinement, st.enforce_fs_grants, &ctx);
                Box::pin(async move {
                    let (src, _dir) = resolved?.load().await?;
                    let out = st
                        .engine
                        .tokens_doc(src, type_filter)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    // 6. zenith.doc.fmt
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.doc.fmt",
            "Format a .zen document canonically; optionally commit back to session state",
            "zenith.doc.fmt(source?: string, path?: string, apply?: boolean): object",
            doc_fmt_schema(),
            None,
            mutating_annotations(true),
            move |params, ctx| {
                let st = st.clone();
                let apply = optional_bool(params, "apply");
                let resolved =
                    resolve_source_param(params, &st.confinement, st.enforce_fs_grants, &ctx);
                Box::pin(async move {
                    let apply = apply?.unwrap_or(false);
                    let (src, _dir) = resolved?.load().await?;
                    let out = st
                        .engine
                        .format_doc(src, apply)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    // 7. zenith.doc.fix
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.doc.fix",
            "Run deterministic auto-fix passes on a .zen document; optionally commit",
            "zenith.doc.fix(source?: string, path?: string, project_dir?: string, apply?: boolean): object",
            doc_fix_schema(),
            None,
            mutating_annotations(true),
            move |params, ctx| {
                let st = st.clone();
                let apply = optional_bool(params, "apply");
                let resolved =
                    resolve_source_param(params, &st.confinement, st.enforce_fs_grants, &ctx);
                Box::pin(async move {
                    let apply = apply?.unwrap_or(false);
                    let (src, dir) = resolved?.load().await?;
                    let out = st
                        .engine
                        .fix_doc(src, dir, apply)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    // 8. zenith.doc.tx
    {
        let st = state.clone();
        register_cap!(
            b,
            "zenith.doc.tx",
            "Apply or dry-run a zenith-tx Transaction against the active document",
            "zenith.doc.tx(transaction: object, dry_run?: boolean, expected_revision?: integer): object",
            doc_tx_schema(),
            None,
            mutating_annotations(false),
            move |params, ctx| {
                let st = st.clone();
                let tx_value = params.get("transaction").cloned().unwrap_or(Value::Null);
                let dry_run_param = optional_bool(params, "dry_run");
                let expected_rev = params.get("expected_revision").and_then(Value::as_u64);
                let ctx_dry_run = ctx.dry_run;
                Box::pin(async move {
                    let dry_run = dry_run_param?.unwrap_or(ctx_dry_run);
                    let out = st
                        .engine
                        .run_tx(tx_value, dry_run, expected_rev)
                        .await
                        .map_err(ZenithAxpError::into_axp_error)?;
                    InProcessOutput::json(&out)
                })
            }
        );
    }

    // 9. zenith.doc.theme_new
    register_cap!(
        b,
        "zenith.doc.theme_new",
        "Synthesize an accessible Zenith color palette token set from brand seed colors",
        "zenith.doc.theme_new(name: string, primary: string, scheme?: light|dark, ...): object",
        doc_theme_new_schema(),
        None,
        read_only_annotations(),
        move |params, _ctx| {
            let params_owned = params.clone();
            Box::pin(async move {
                let name = required_string(&params_owned, "name")?;
                let scheme = match optional_str(&params_owned, "scheme") {
                    None | Some("light") => Scheme::Light,
                    Some("dark") => Scheme::Dark,
                    Some(other) => {
                        return Err(axp_core::Error::InvalidParams {
                            reason: format!(
                                "invalid `scheme`: `{other}`; expected `light` or `dark`"
                            ),
                        });
                    }
                };
                let parse_opt = |field: &str| -> Result<Option<(u8, u8, u8)>, axp_core::Error> {
                    let Some(raw) = optional_str(&params_owned, field) else {
                        return Ok(None);
                    };
                    parse_rgb(raw)
                        .map(Some)
                        .ok_or_else(|| axp_core::Error::InvalidParams {
                            reason: format!("invalid hex color for `{field}`: `{raw}`"),
                        })
                };
                let primary_raw = required_string(&params_owned, "primary")?;
                let primary =
                    parse_rgb(primary_raw).ok_or_else(|| axp_core::Error::InvalidParams {
                        reason: format!("invalid hex color for `primary`: `{primary_raw}`"),
                    })?;
                let spec = PaletteSpec {
                    scheme,
                    primary,
                    secondary: parse_opt("secondary")?,
                    accent: parse_opt("accent")?,
                    neutral: parse_opt("neutral")?,
                    info: parse_opt("info")?,
                    success: parse_opt("success")?,
                    warning: parse_opt("warning")?,
                    error: parse_opt("error")?,
                };
                let palette = synth_palette(&spec);
                let tokens: Vec<Value> = palette
                    .into_iter()
                    .map(|(suffix, rgb)| {
                        json!({
                            "id": format!("color.{suffix}"),
                            "value": rgb_to_hex(rgb),
                        })
                    })
                    .collect();
                InProcessOutput::json(&json!({
                    "name": name,
                    "scheme": if matches!(scheme, Scheme::Dark) { "dark" } else { "light" },
                    "tokens": tokens,
                }))
            })
        }
    );

    b
}
