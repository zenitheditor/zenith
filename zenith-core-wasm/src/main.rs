//! Minimal JSON-on-stdin, JSON-on-stdout WASI command module for `.zen`
//! parse, validate, transaction edit, and lossless `patch_source` write-back.

use std::io::{self, Read, Write};

fn main() {
    let mut buf = Vec::new();
    let reply = match io::stdin().read_to_end(&mut buf) {
        Ok(_) => zenith_core_wasm::handle_request(&buf),
        Err(err) => zenith_core_wasm::error_response("io.stdin_read_failed", &err.to_string()),
    };
    let mut out = io::stdout().lock();
    let _ = out.write_all(reply.as_bytes());
    let _ = out.write_all(b"\n");
}
