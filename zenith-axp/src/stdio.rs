//! Thin stdio JSON-RPC 2.0 adapter over the in-process Zenith AXP host.
//!
//! Uses a dedicated reader thread (`std::io::BufRead`) and spawns every incoming JSON-RPC
//! request onto its own Tokio task so control-plane calls (`notifications/cancelled`, `ping`)
//! never deadlock behind a long-running capability invocation.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use axp_proto::{EnforcementTier, JobId, JobPayload, JobStartRequest, JobStatusProto, SessionId};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::error::ZenithAxpError;
use crate::meta_tools::ZenithAxpHost;

const DESCRIBE_BATCH_SIZE: usize = 32;
const WAIT_CHUNK_MS: u64 = 5_000;
const MCP_PROTOCOL_VERSION: &str = "2025-06-18";
const MAX_STDIO_LINE_BYTES: usize = 16 * 1024 * 1024;

/// Serve AXP/MCP JSON-RPC 2.0 over process `stdin` / `stdout` until EOF.
pub async fn serve_stdio(host: Arc<ZenithAxpHost>, workspace: &Path) -> Result<(), ZenithAxpError> {
    serve_stdio_io(host, workspace, std::io::stdin(), std::io::stdout()).await
}

/// Serve AXP/MCP JSON-RPC 2.0 over arbitrary blocking `reader` / `writer` streams until EOF.
pub async fn serve_stdio_io<R, W>(
    host: Arc<ZenithAxpHost>,
    workspace: &Path,
    reader: R,
    mut writer: W,
) -> Result<(), ZenithAxpError>
where
    R: Read + Send + 'static,
    W: Write + Send + 'static,
{
    let (session_id, cap_token) = host
        .open_ai_session(workspace, EnforcementTier::DevNone, None)
        .await?;
    let cap_token_str = cap_token.expose().to_owned();

    let (line_tx, mut line_rx) = mpsc::channel::<Result<String, String>>(128);
    let reader_handle = std::thread::spawn(move || {
        let mut buf_reader = BufReader::new(reader);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let limit = (MAX_STDIO_LINE_BYTES as u64).saturating_add(1);
            match (&mut buf_reader).take(limit).read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    if buf.len() > MAX_STDIO_LINE_BYTES && !buf.ends_with(b"\n") {
                        // Drain the remainder of the oversized line up to '\n' or EOF.
                        loop {
                            let (found, consumed) = match buf_reader.fill_buf() {
                                Ok([]) | Err(_) => break,
                                Ok(chunk) => match chunk.iter().position(|&b| b == b'\n') {
                                    Some(idx) => (true, idx + 1),
                                    None => (false, chunk.len()),
                                },
                            };
                            buf_reader.consume(consumed);
                            if found {
                                break;
                            }
                        }
                        if line_tx
                            .blocking_send(Err(format!(
                                "request line exceeds maximum size ({MAX_STDIO_LINE_BYTES} bytes)"
                            )))
                            .is_err()
                        {
                            break;
                        }
                        continue;
                    }
                    let line = match std::str::from_utf8(&buf) {
                        Ok(s) => s,
                        Err(err) => {
                            let _ = line_tx.blocking_send(Err(format!("invalid UTF-8: {err}")));
                            continue;
                        }
                    };
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if line_tx.blocking_send(Ok(trimmed.to_owned())).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let (out_tx, mut out_rx) = mpsc::channel::<String>(256);
    let writer_handle = std::thread::spawn(move || {
        while let Some(msg) = out_rx.blocking_recv() {
            if writer.write_all(msg.as_bytes()).is_err() {
                break;
            }
            if writer.write_all(b"\n").is_err() {
                break;
            }
            if writer.flush().is_err() {
                break;
            }
        }
    });

    let active_jobs: Arc<Mutex<BTreeMap<String, JobId>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let mut in_flight = Vec::new();

    while let Some(line_res) = line_rx.recv().await {
        let raw_line = match line_res {
            Ok(line) => line,
            Err(reason) => {
                let resp = jsonrpc_error(Value::Null, -32600, reason);
                send_json(&out_tx, &resp).await;
                continue;
            }
        };
        let msg: Value = match serde_json::from_str(&raw_line) {
            Ok(v) => v,
            Err(err) => {
                let resp = jsonrpc_error(Value::Null, -32700, format!("parse error: {err}"));
                send_json(&out_tx, &resp).await;
                continue;
            }
        };

        let host = Arc::clone(&host);
        let session_id = session_id.clone();
        let cap_token_str = cap_token_str.clone();
        let out_tx = out_tx.clone();
        let active_jobs = Arc::clone(&active_jobs);

        let task = tokio::spawn(async move {
            handle_message(msg, host, session_id, cap_token_str, out_tx, active_jobs).await;
        });
        in_flight.push(task);
        in_flight.retain(|t| !t.is_finished());
    }

    // Clean EOF shutdown: await in-flight requests, cancel any remaining jobs, then close session.
    for task in in_flight {
        let _ = task.await;
    }
    let jobs: Vec<JobId> = {
        let mut guard = active_jobs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::mem::take(&mut *guard).into_values().collect()
    };
    for job_id in jobs {
        let _ = host.runtime().cancel_job(&session_id, &job_id);
    }
    let _ = host.close_session(&session_id);

    drop(out_tx);
    let _ = reader_handle.join();
    let _ = writer_handle.join();
    Ok(())
}

async fn handle_message(
    msg: Value,
    host: Arc<ZenithAxpHost>,
    session_id: SessionId,
    cap_token: String,
    out_tx: mpsc::Sender<String>,
    active_jobs: Arc<Mutex<BTreeMap<String, JobId>>>,
) {
    let method = match msg.get("method").and_then(Value::as_str) {
        Some(m) => m,
        None => {
            if let Some(id) = msg.get("id").cloned() {
                send_json(&out_tx, &jsonrpc_error(id, -32600, "missing method")).await;
            }
            return;
        }
    };
    let id = msg.get("id").cloned();
    let params = msg.get("params").cloned().unwrap_or(Value::Null);

    match method {
        "notifications/initialized" => {}
        "notifications/cancelled" => {
            if let Some(req_id) = params.get("requestId") {
                let key = request_id_key(req_id);
                let job_id = active_jobs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&key);
                if let Some(job_id) = job_id {
                    let _ = host.runtime().cancel_job(&session_id, &job_id);
                }
            }
        }
        "initialize" => {
            if let Some(id) = id {
                let result = json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "zenith",
                        "version": env!("CARGO_PKG_VERSION"),
                    }
                });
                send_json(&out_tx, &jsonrpc_result(id, result)).await;
            }
        }
        "ping" => {
            if let Some(id) = id {
                send_json(&out_tx, &jsonrpc_result(id, json!({}))).await;
            }
        }
        "tools/list" => {
            let Some(id) = id else {
                return;
            };
            match list_tools(&host, &session_id) {
                Ok(tools) => {
                    send_json(&out_tx, &jsonrpc_result(id, json!({ "tools": tools }))).await
                }
                Err(err) => send_json(&out_tx, &jsonrpc_error(id, -32603, err)).await,
            }
        }
        "tools/call" => {
            let Some(id) = id else {
                return;
            };
            let tool_name = match params.get("name").and_then(Value::as_str) {
                Some(n) => n.to_string(),
                None => {
                    send_json(&out_tx, &jsonrpc_error(id, -32602, "missing tool name")).await;
                    return;
                }
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            let req = JobStartRequest::new(
                session_id.clone(),
                cap_token,
                JobPayload::Capability {
                    name: tool_name,
                    params: arguments,
                },
            );

            let runtime = host.runtime();
            let job_id = match runtime.start_job(&req).await {
                Ok(jid) => jid,
                Err(err) => {
                    let payload = mcp_error_result(&err.to_string());
                    send_json(&out_tx, &jsonrpc_result(id, payload)).await;
                    return;
                }
            };

            let key = request_id_key(&id);
            active_jobs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(key.clone(), job_id.clone());

            let final_resp = loop {
                match runtime
                    .wait_job_response(&session_id, &job_id, WAIT_CHUNK_MS)
                    .await
                {
                    Ok(resp) => match &resp.status {
                        None
                        | Some(JobStatusProto::Pending)
                        | Some(JobStatusProto::Running)
                        | Some(JobStatusProto::AwaitingApproval { .. }) => continue,
                        Some(_) => break Ok(resp),
                    },
                    Err(err) => break Err(err.to_string()),
                }
            };

            active_jobs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&key);

            match final_resp {
                Ok(resp) => {
                    let payload = match resp.status {
                        Some(JobStatusProto::Exited { code: 0 }) => {
                            let val = resp.result.unwrap_or(Value::Null);
                            let text =
                                serde_json::to_string(&val).unwrap_or_else(|_| "null".to_string());
                            json!({
                                "content": [{ "type": "text", "text": text }],
                                "structuredContent": val,
                                "isError": false
                            })
                        }
                        Some(JobStatusProto::Failed { reason, .. }) => mcp_error_result(&reason),
                        Some(JobStatusProto::Killed) => mcp_error_result("job cancelled"),
                        Some(JobStatusProto::Interrupted) => mcp_error_result("job interrupted"),
                        Some(JobStatusProto::Exited { code }) => {
                            mcp_error_result(&format!("job exited with code {code}"))
                        }
                        _ => mcp_error_result("job terminated unexpectedly"),
                    };
                    send_json(&out_tx, &jsonrpc_result(id, payload)).await;
                }
                Err(err) => send_json(&out_tx, &jsonrpc_result(id, mcp_error_result(&err))).await,
            }
        }
        other => {
            if let Some(id) = id {
                send_json(
                    &out_tx,
                    &jsonrpc_error(id, -32601, format!("method not found: {other}")),
                )
                .await;
            }
        }
    }
}

fn list_tools(host: &ZenithAxpHost, session_id: &SessionId) -> Result<Vec<Value>, String> {
    let runtime = host.runtime();
    let index = runtime.index(session_id).map_err(|e| e.to_string())?;
    let mut details = BTreeMap::new();
    let names: Vec<String> = index.entries.iter().map(|e| e.name.clone()).collect();
    for chunk in names.chunks(DESCRIBE_BATCH_SIZE) {
        let batch = runtime
            .describe_batch(session_id, chunk)
            .map_err(|e| e.to_string())?;
        details.extend(batch.capabilities);
    }
    let tools = index
        .entries
        .into_iter()
        .map(|entry| {
            let input_schema = details
                .get(&entry.name)
                .map(|d| d.schema.clone())
                .unwrap_or_else(|| json!({ "type": "object" }));
            json!({
                "name": entry.name,
                "description": entry.desc,
                "inputSchema": input_schema,
            })
        })
        .collect();
    Ok(tools)
}

fn request_id_key(id: &Value) -> String {
    serde_json::to_string(id).unwrap_or_else(|_| "null".to_string())
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn jsonrpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
}

fn mcp_error_result(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

async fn send_json(tx: &mpsc::Sender<String>, value: &Value) {
    if let Ok(line) = serde_json::to_string(value) {
        let _ = tx.send(line).await;
    }
}
