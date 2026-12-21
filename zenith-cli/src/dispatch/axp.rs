//! Dispatch for `zenith axp`: headless loopback HTTP / Unix-socket AXP host.

use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use axp_transport::AppState;
use zenith_axp::{PathConfinement, ZenithAxpHost, build_loopback_policy_with_min_version};

use crate::cli::AxpArgs;
use crate::report::CliError;

const DEFAULT_AXP_DOCUMENT: &str = "\
document {\n\
    page id=\"p1\" width=800 height=600 {\n\
    }\n\
}\n";

pub(super) fn dispatch_axp(args: AxpArgs) -> ExitCode {
    match run_axp(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => err.emit(false),
    }
}

fn run_axp(args: AxpArgs) -> Result<(), CliError> {
    let token = if args.stdio {
        None
    } else {
        let tok = args
            .token
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| CliError::usage("AXP bootstrap token must not be empty"))?;
        Some(tok.to_string())
    };

    let source = match args.file.as_deref() {
        Some(path) => std::fs::read_to_string(path).map_err(|err| {
            CliError::new(
                "axp.read_failed",
                format!("failed to read `{}`: {err}", path.display()),
                1,
            )
        })?,
        None => DEFAULT_AXP_DOCUMENT.to_string(),
    };

    let raw_workspace_root = match args.file.as_deref().and_then(Path::parent) {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => std::env::current_dir().map_err(|err| {
            CliError::new(
                "axp.io_failed",
                format!("cannot read current directory: {err}"),
                1,
            )
        })?,
    };
    let workspace_root = zenith_axp::host_io::canonicalize_root(raw_workspace_root);

    let confinement = PathConfinement {
        read_root: Some(workspace_root.clone()),
        write_root: Some(workspace_root.clone()),
    };

    let host = ZenithAxpHost::with_durable_options(
        source,
        confinement,
        true,
        args.state_dir.as_deref(),
        Duration::from_secs(args.reattach_window_secs),
    )
    .map_err(|err| CliError::new("axp.host_failed", err.to_string(), 1))?;

    let rt = tokio::runtime::Runtime::new().map_err(|err| {
        CliError::new(
            "axp.runtime_failed",
            format!("failed to start tokio runtime: {err}"),
            1,
        )
    })?;

    if args.stdio {
        let host = std::sync::Arc::new(host);
        return rt.block_on(async move {
            zenith_axp::serve_stdio(host, &workspace_root)
                .await
                .map_err(|err| CliError::new("axp.stdio_failed", err.to_string(), 1))
        });
    }

    let token = token.ok_or_else(|| CliError::usage("AXP bootstrap token must not be empty"))?;
    let policy = build_loopback_policy_with_min_version(
        &token,
        &workspace_root,
        args.min_protocol_version.as_deref(),
    )
    .map_err(|err| CliError::new("axp.policy_failed", err.to_string(), 1))?;

    let state = AppState::with_runtime(host.runtime().clone())
        .try_with_policy(policy)
        .map_err(|err| CliError::usage(err.to_string()))?;

    if let Some(sock_path) = args.socket {
        #[cfg(unix)]
        {
            rt.block_on(async move {
                axp_transport::serve_unix_with_shutdown(&sock_path, state, async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await
                .map_err(|err| {
                    CliError::new(
                        "axp.serve_failed",
                        format!(
                            "failed to serve unix socket `{}`: {err}",
                            sock_path.display()
                        ),
                        1,
                    )
                })
            })?;
            return Ok(());
        }
        #[cfg(not(unix))]
        {
            let _ = sock_path;
            return Err(CliError::usage(
                "--socket is only supported on Unix platforms",
            ));
        }
    }

    let addr: SocketAddr = args.bind.parse().map_err(|err| {
        CliError::usage(format!("invalid AXP bind address `{}`: {err}", args.bind))
    })?;
    if !addr.ip().is_loopback() {
        return Err(CliError::usage(format!(
            "AXP server must bind to a loopback address (127.0.0.1 or ::1), got `{}`",
            args.bind
        )));
    }

    rt.block_on(async move {
        let listener = tokio::net::TcpListener::bind(addr).await.map_err(|err| {
            CliError::new(
                "axp.bind_failed",
                format!("failed to bind `{addr}`: {err}"),
                1,
            )
        })?;
        axp_transport::serve_with_shutdown(listener, state, async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|err| {
            CliError::new(
                "axp.serve_failed",
                format!("AXP server error on `{addr}`: {err}"),
                1,
            )
        })
    })
}
