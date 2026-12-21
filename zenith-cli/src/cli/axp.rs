//! Clap arguments for `zenith axp`.

use std::path::PathBuf;

use clap::Args;

/// Arguments for `zenith axp`.
#[derive(Debug, Args)]
#[command(after_help = "EXAMPLE:\n  \
zenith axp --bind 127.0.0.1:7777 --token secret-token\n\n\
Serves the in-process AXP host over loopback HTTP JSON-RPC + SSE (or Unix \
domain socket with `--socket`).")]
pub struct AxpArgs {
    /// Optional `.zen` document to open on startup.
    #[arg(long)]
    pub file: Option<PathBuf>,

    /// Loopback TCP address to bind (`127.0.0.1:port` or `[::1]:port`).
    #[arg(long, default_value = "127.0.0.1:7777")]
    pub bind: String,

    /// Serve AXP/MCP JSON-RPC 2.0 over stdin/stdout until EOF.
    #[arg(long)]
    pub stdio: bool,

    /// Bootstrap bearer token required for AXP clients (must not be empty).
    #[arg(long, required_unless_present = "stdio")]
    pub token: Option<String>,

    /// Optional minimum AXP protocol version required from clients.
    #[arg(long)]
    pub min_protocol_version: Option<String>,

    /// Optional directory for durable AXP session state and on-disk artifacts.
    #[arg(long)]
    pub state_dir: Option<PathBuf>,

    /// Optional Unix domain socket path instead of TCP loopback bind.
    #[arg(long)]
    pub socket: Option<PathBuf>,

    /// Reattach window in seconds for durable sessions (`0` disables keeper).
    #[arg(long, default_value_t = 0)]
    pub reattach_window_secs: u64,
}
