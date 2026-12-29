use std::env;
use std::fs;
use std::path::PathBuf;

/// Computes a deterministic 128-bit FNV-1a digest rendered as 32 lowercase hex chars.
fn fnv1a_128_hex(chunks: &[&[u8]]) -> String {
    const OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let mut hash = OFFSET_BASIS;
    for chunk in chunks {
        for &byte in *chunk {
            hash ^= u128::from(byte);
            hash = hash.wrapping_mul(PRIME);
        }
        // Length/boundary separator so shifting bytes across assets changes the hash.
        hash ^= 0xff;
        hash = hash.wrapping_mul(PRIME);
    }
    format!("{hash:032x}")
}

fn main() {
    let parts = [
        "assets/src/01-core.js",
        "assets/src/02-state.js",
        "assets/src/03-blocks.js",
        "assets/src/04-preview.js",
        "assets/src/05-element.js",
    ];
    for p in parts {
        println!("cargo:rerun-if-changed={p}");
    }
    println!("cargo:rerun-if-changed=assets/zenith-embed.css");

    let mut js_text = String::new();
    for p in parts {
        let chunk = fs::read_to_string(p).unwrap_or_else(|e| panic!("failed to read {p}: {e}"));
        for line in chunk.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            js_text.push_str(trimmed);
            js_text.push('\n');
        }
    }
    let js = js_text.into_bytes();
    let css = fs::read("assets/zenith-embed.css").expect("failed to read assets/zenith-embed.css");
    let digest = fnv1a_128_hex(&[&js, &css]);

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    fs::write(out_dir.join("zenith-embed.js"), &js)
        .expect("failed to write joined zenith-embed.js");
    let content = format!(
        "/// Compile-time hex digest of `EMBED_JS` and `EMBED_CSS` for cache busting.\npub const ASSET_HASH: &str = \"{digest}\";\n"
    );
    fs::write(out_dir.join("asset_hash.rs"), content).expect("failed to write asset_hash.rs");
}
