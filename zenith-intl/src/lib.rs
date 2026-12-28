//! Deterministic, zero-float, CLDR-table-driven internationalization helpers.
//!
//! All locale and currency rules come from `src/data_generated.rs` (generated
//! by `scripts/generate_cldr.py`). Adding a locale is adding data, not code.

pub mod data_generated;
pub mod date;
pub mod decimal;
pub mod money;
pub mod plural;

pub use data_generated::{CLDR_SOURCE, CLDR_VERSION, GENERATED_DATE};
pub use plural::{Operand, PluralCase, PluralCategory, PluralRelation};

/// CLDR-generated locale formatting record.
/// Author-selectable numbering system (`numbers="latn"|"native"`).
/// `Auto` follows CLDR `defaultNumberingSystem` for the locale (e.g. `arab`
/// for `ar-EG`/`ar-SA`, `latn` for `ar-AE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberingSystem {
    #[default]
    Auto,
    Latn,
    Native,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocaleData {
    pub tag: &'static str,
    pub rtl: bool,
    pub default_native_digits: bool,
    pub decimal_sep: &'static str,
    pub group_sep: &'static str,
    pub minus_sign: &'static str,
    pub primary_group: u8,
    pub secondary_group: u8,
    pub percent_prefix: &'static str,
    pub percent_suffix: &'static str,
    pub native_currency: &'static str,
    pub native_symbol: &'static str,
    /// CLDR `currencyFormats-numberSystem-latn` templates (`{s}` symbol,
    /// `{n}` unsigned number, `{m}` locale minus sign).
    pub currency_std_pos: &'static str,
    pub currency_std_neg: &'static str,
    pub currency_acct_pos: &'static str,
    pub currency_acct_neg: &'static str,
    /// Per-locale unambiguous currency labels derived from each locale's own
    /// `currencies.json` (plain symbol only for legal tender in region, else
    /// unique symbol in that locale, else ISO 4217 code).
    pub currency_symbols: &'static [(&'static str, &'static str)],
    pub months_short: [&'static str; 12],
    pub months_long: [&'static str; 12],
    pub date_short: &'static str,
    pub date_medium: &'static str,
    pub date_long: &'static str,
    pub time_24h: &'static str,
    pub time_12h: &'static str,
    pub am: &'static str,
    pub pm: &'static str,
    pub plural_rules: &'static [PluralCase],
}

/// Resolve a BCP 47 tag through exact match, CLDR likely subtags, and
/// `lang-Script-REGION` → `lang-Script` → `lang-REGION` → `lang` fallback.
/// Returns `None` when the locale is not in the generated table.
pub fn resolve_locale(raw_tag: &str) -> Option<&'static LocaleData> {
    let normalized = raw_tag.trim().replace('_', "-");
    if normalized.is_empty() {
        return None;
    }
    let lower = normalized.to_ascii_lowercase();
    if let Some(loc) = data_generated::LOCALES
        .iter()
        .find(|l| l.tag.to_ascii_lowercase() == lower)
    {
        return Some(loc);
    }
    if let Some(&(_, target)) = data_generated::LIKELY_SUBTAGS
        .iter()
        .find(|(k, _)| k.to_ascii_lowercase() == lower)
        && let Some(loc) = data_generated::LOCALES
            .iter()
            .find(|l| l.tag.eq_ignore_ascii_case(target))
    {
        return Some(loc);
    }
    // Strip trailing subtag one step at a time.
    let mut parts: Vec<&str> = lower.split('-').collect();
    while parts.len() > 1 {
        parts.pop();
        let candidate = parts.join("-");
        if let Some(loc) = data_generated::LOCALES
            .iter()
            .find(|l| l.tag.to_ascii_lowercase() == candidate)
        {
            return Some(loc);
        }
        if let Some(&(_, target)) = data_generated::LIKELY_SUBTAGS
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase() == candidate)
            && let Some(loc) = data_generated::LOCALES
                .iter()
                .find(|l| l.tag.eq_ignore_ascii_case(target))
        {
            return Some(loc);
        }
    }
    None
}
