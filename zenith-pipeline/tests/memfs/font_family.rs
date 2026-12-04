//! A font asset whose family no `fontFamily` token names prints a warning
//! that names the family the file registers.

use std::path::{Path, PathBuf};

use zenith_pipeline::render::render_png;
use zenith_pipeline::{CollectWarnings, FsConfig, Host, MemFs, PolicyFlags, RenderOptions};

const SERIF: &[u8] = include_bytes!("../../../zenith-core/assets/fonts/NotoSerif-Regular.ttf");

fn doc(family: &str) -> String {
    format!(
        r##"zenith version=1 {{
  assets {{
    asset id="asset.body" kind="font" src="fonts/body.ttf"
  }}
  tokens format="zenith-token-v1" {{
    token id="font.body" type="fontFamily" value="{family}"
  }}
  styles {{}}
  document id="d" {{
    page id="p" w=(px)100 h=(px)40 {{
      text id="t" x=(px)0 y=(px)0 w=(px)100 h=(px)40 font-family=(token)"font.body" {{ span "Hi" }}
    }}
  }}
}}
"##
    )
}

fn warnings_for(family: &str) -> Vec<String> {
    let root = PathBuf::from("proj");
    let src = doc(family);
    let mut fs = MemFs::new();
    fs.insert(root.join("fonts/body.ttf"), SERIF.to_vec());
    let config = FsConfig::new(&fs, None);
    let flags = PolicyFlags::default();
    let sink = CollectWarnings::new();
    render_png(
        Host::new(&fs, &config).with_warnings(&sink),
        &src,
        Some(Path::new("proj")),
        1,
        RenderOptions::new(&flags),
    )
    .expect("render");
    sink.take()
}

#[test]
fn font_asset_with_an_unnamed_family_names_its_family() {
    let warnings = warnings_for("Space Grotesk");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    let message = warnings.first().expect("one warning");
    assert!(message.contains("font asset 'asset.body'"), "{message}");
    assert!(message.contains("family 'Noto Serif'"), "{message}");
    assert!(message.contains("'Space Grotesk'"), "{message}");
}

#[test]
fn font_asset_whose_family_a_token_names_is_quiet() {
    assert!(warnings_for("noto serif").is_empty());
}
