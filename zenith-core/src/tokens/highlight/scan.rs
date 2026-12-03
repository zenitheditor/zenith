//! Language dispatch: `kdl` / `zen` scan here, every other language in
//! `oxidoc-highlight`.

use oxidoc_highlight::token::Token;

use super::kdl::scan_kdl;

/// Language names this module scans itself.
const KDL_NAMES: &[&str] = &["kdl", "zen"];

fn is_kdl(lang: &str) -> bool {
    KDL_NAMES.contains(&lang)
}

/// Whether `code language="…"` gets syntax highlighting.
#[must_use]
pub fn is_supported(lang: &str) -> bool {
    is_kdl(lang) || oxidoc_highlight::is_supported(lang)
}

/// Tokenize one line of `code` in `lang`. Unsupported languages give no tokens.
#[must_use]
pub fn scan(code: &str, lang: &str) -> Vec<Token> {
    if is_kdl(lang) {
        scan_kdl(code)
    } else {
        oxidoc_highlight::scan(code, lang)
    }
}

/// Every language name `code` highlights, sorted.
#[must_use]
pub fn supported_languages() -> Vec<&'static str> {
    let mut out = oxidoc_highlight::supported_languages();
    out.extend_from_slice(KDL_NAMES);
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kdl_and_external_languages_are_supported() {
        assert!(is_supported("kdl"));
        assert!(is_supported("zen"));
        assert!(is_supported("rust"));
        assert!(!is_supported("klingon"));
        let all = supported_languages();
        assert!(all.contains(&"kdl") && all.contains(&"rust"));
        assert!(!scan("node a=1", "kdl").is_empty());
    }
}
