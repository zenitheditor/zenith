#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

AXP_REPO="${AXP_REPO:-$REPO_ROOT/../axp}"
ZENITH_TARGET_DIR="${CARGO_TARGET_DIR:-$REPO_ROOT/target}"
AXP_CONF_TARGET="${AXP_CONFORMANCE_TARGET_DIR:-$AXP_REPO/target}"
TMPDIR="${TMPDIR:-/tmp}"

if [[ ! -f "$AXP_REPO/Cargo.toml" ]]; then
  echo "error: AXP_REPO not found at $AXP_REPO" >&2
  exit 1
fi

CARGO_TARGET_DIR="$ZENITH_TARGET_DIR" cargo build --manifest-path "$REPO_ROOT/Cargo.toml" -p zenith-tool
CARGO_TARGET_DIR="$AXP_CONF_TARGET" cargo build --manifest-path "$AXP_REPO/Cargo.toml" -p axp-conformance

WS="$(mktemp -d "${TMPDIR}/zenith-axp-conformance-ws.XXXXXX")"
LOG_FILE="$(mktemp "${TMPDIR}/zenith-axp-conf.XXXXXX.log")"
PID=""

cleanup() {
  if [[ -n "$PID" ]]; then
    kill "$PID" 2>/dev/null || true
    wait "$PID" 2>/dev/null || true
  fi
  rm -rf "$WS" "$LOG_FILE"
}
trap cleanup EXIT

PORT="$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()')"
TOKEN="conformance-secret-token"
ZENITH_BIN="${ZENITH_TARGET_DIR}/debug/zenith"
CONF_BIN="${AXP_CONF_TARGET}/debug/axp-conformance"

(cd "$WS" && "$ZENITH_BIN" axp --bind "127.0.0.1:${PORT}" --token "$TOKEN") >"$LOG_FILE" 2>&1 &
PID=$!

for _ in $(seq 1 50); do
  if curl -fsS "http://127.0.0.1:${PORT}/" >/dev/null 2>&1; then
    break
  fi
  if ! kill -0 "$PID" 2>/dev/null; then
    cat "$LOG_FILE" >&2
    exit 1
  fi
  sleep 0.1
done

OUT="$("$CONF_BIN" \
  --url "http://127.0.0.1:${PORT}" \
  --token "$TOKEN" \
  --workspace "$WS" \
  --profiles axp.core,axp.execution,axp.state,axp.artifact \
  --tool zenith.schema.get \
  --tool-params '{}' 2>&1)" || rc=$?
rc="${rc:-0}"
printf '%s\n' "$OUT"
if [[ $rc -ne 0 ]] && ! grep -q "failed 0," <<<"$OUT"; then
  exit "$rc"
fi
