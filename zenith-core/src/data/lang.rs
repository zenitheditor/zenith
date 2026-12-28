//! BCP 47 language tag validation and text-direction resolution.

use serde::{Deserialize, Serialize};

/// Text direction for document/email output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextDirection {
    /// Left-to-right.
    Ltr,
    /// Right-to-left.
    Rtl,
    /// Infer from the active BCP 47 language tag (default).
    #[default]
    Auto,
}

/// Validate a BCP 47 language tag (deterministic ASCII syntax check).
///
/// Accepts primary language subtags of 2–3 ASCII letters (or `i`/`x` prefix)
/// followed by zero or more `-`-separated alphanumeric subtags of length 1–8.
/// Returns the trimmed tag on success.
pub fn validate_bcp47(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("language tag must not be empty");
    }
    let mut parts = trimmed.split('-');
    let Some(primary) = parts.next() else {
        return Err("language tag must not be empty");
    };
    let is_prefix =
        primary.len() == 1 && matches!(primary.as_bytes()[0], b'i' | b'I' | b'x' | b'X');
    let valid_primary = ((2..=3).contains(&primary.len())
        && primary.bytes().all(|b| b.is_ascii_alphabetic()))
        || is_prefix;
    if !valid_primary {
        return Err("language tag primary subtag must be 2-3 ASCII letters (or i/x prefix)");
    }
    let mut sub_count = 0usize;
    for sub in parts {
        if sub.is_empty() || sub.len() > 8 || !sub.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("language tag subtags must be 1-8 ASCII alphanumeric characters");
        }
        sub_count += 1;
    }
    if is_prefix && sub_count == 0 {
        return Err("grandfathered/private-use tag prefix ('i'/'x') requires at least one subtag");
    }
    Ok(trimmed.to_owned())
}

/// Resolve an explicit [`TextDirection`] and optional BCP 47 language tag
/// into an HTML `dir` attribute value (`"ltr"` or `"rtl"`).
///
/// When `direction` is [`TextDirection::Auto`], an explicit ISO 15924 script
/// subtag (4 ASCII letters, e.g. `az-Arab`, `ar-Latn`) takes precedence over
/// the primary language subtag.
#[must_use]
pub fn resolve_direction(direction: TextDirection, lang: Option<&str>) -> &'static str {
    match direction {
        TextDirection::Ltr => "ltr",
        TextDirection::Rtl => "rtl",
        TextDirection::Auto => {
            let Some(tag) = lang else {
                return "ltr";
            };
            let mut parts = tag.trim().split('-');
            let primary = parts.next().unwrap_or("").to_ascii_lowercase();
            // First 4-letter alphabetic subtag is the script subtag per BCP 47.
            for sub in parts {
                if sub.len() == 4 && sub.bytes().all(|b| b.is_ascii_alphabetic()) {
                    let script = sub.to_ascii_lowercase();
                    return if is_rtl_script(&script) { "rtl" } else { "ltr" };
                }
            }
            if is_rtl_language(&primary) {
                "rtl"
            } else {
                "ltr"
            }
        }
    }
}

fn is_rtl_script(script_lower: &str) -> bool {
    matches!(
        script_lower,
        "adlm" | "arab" | "hebr" | "mand" | "nkoo" | "samr" | "syrc" | "thaa" | "yezi"
    )
}

fn is_rtl_language(primary_lower: &str) -> bool {
    matches!(
        primary_lower,
        "ar" | "arc" | "dv" | "fa" | "he" | "iw" | "ji" | "nqo" | "ps" | "sd" | "ug" | "ur" | "yi"
    )
}
