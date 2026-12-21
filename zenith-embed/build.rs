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
    println!("cargo:rerun-if-changed=assets/zenith-embed.js");
    println!("cargo:rerun-if-changed=assets/zenith-embed.css");

    let js = fs::read("assets/zenith-embed.js").expect("failed to read assets/zenith-embed.js");
    let css = fs::read("assets/zenith-embed.css").expect("failed to read assets/zenith-embed.css");
    let digest = fnv1a_128_hex(&[&js, &css]);

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR not set"));
    let dest = out_dir.join("asset_hash.rs");
    let content = format!(
        "/// Compile-time hex digest of `EMBED_JS` and `EMBED_CSS` for cache busting.\npub const ASSET_HASH: &str = \"{digest}\";\n"
    );
    fs::write(dest, content).expect("failed to write asset_hash.rs");
}
