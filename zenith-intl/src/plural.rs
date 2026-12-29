//! Pure-data CLDR cardinal plural rule evaluator (zero per-language code).
//! Exact matches (`=0`, `=1`, ...) always take precedence over categories.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluralCategory {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

impl PluralCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::One => "one",
            Self::Two => "two",
            Self::Few => "few",
            Self::Many => "many",
            Self::Other => "other",
        }
    }
}

/// CLDR plural operand (UTS #35 section 5.1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operand {
    /// Absolute value of the source number (integer portion when `v == 0`).
    N,
    /// Integer digits of the source number.
    I,
    /// Number of visible fraction digits, with trailing zeros.
    V,
    /// Number of visible fraction digits, without trailing zeros.
    W,
    /// Visible fractional digits, with trailing zeros.
    F,
    /// Visible fractional digits, without trailing zeros.
    T,
}

/// One CLDR relation (`operand [% modulo] (=|!=) ranges`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluralRelation {
    pub operand: Operand,
    pub modulo: u64,
    pub negated: bool,
    pub ranges: &'static [(u64, u64)],
}

/// One category entry in a generated locale's plural table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PluralCase {
    pub category: PluralCategory,
    /// Disjunction (`or`) of conjunctions (`and`). Empty means unconditional (`other`).
    pub or_groups: &'static [&'static [PluralRelation]],
}

fn eval_operand(op: Operand, n: u64, v: usize) -> u64 {
    match op {
        Operand::N | Operand::I => n,
        Operand::V | Operand::W => v as u64,
        Operand::F | Operand::T => 0,
    }
}

fn eval_relation(rel: &PluralRelation, n: u64, v: usize) -> bool {
    let raw = eval_operand(rel.operand, n, v);
    let val = if rel.modulo > 0 {
        raw % rel.modulo
    } else {
        raw
    };
    let matched = rel.ranges.iter().any(|&(lo, hi)| val >= lo && val <= hi);
    if rel.negated { !matched } else { matched }
}

/// Evaluate a locale's pure-data CLDR cardinal plural table for `(n, v)`.
pub fn plural_category(rules: &[PluralCase], n: u64, v: usize) -> PluralCategory {
    for entry in rules {
        if entry.or_groups.is_empty() {
            return entry.category;
        }
        let any_group = entry
            .or_groups
            .iter()
            .any(|group| group.iter().all(|rel| eval_relation(rel, n, v)));
        if any_group {
            return entry.category;
        }
    }
    PluralCategory::Other
}

/// Select a plural case key from `cases` (exact `=N` first, then category,
/// then mandatory `other`).
pub fn select_plural_case<'a>(
    rules: &[PluralCase],
    n: u64,
    v: usize,
    cases: &'a [&'a str],
) -> Result<&'a str, &'static str> {
    if !cases.contains(&"other") {
        return Err("data.plural_missing_other");
    }
    if v == 0 {
        let exact = format!("={n}");
        if let Some(&hit) = cases.iter().find(|&&c| c == exact) {
            return Ok(hit);
        }
    }
    let cat = plural_category(rules, n, v).as_str();
    if let Some(&hit) = cases.iter().find(|&&c| c == cat) {
        return Ok(hit);
    }
    Ok("other")
}
