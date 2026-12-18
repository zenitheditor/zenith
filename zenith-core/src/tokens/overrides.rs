//! Pre-lowering flat token overrides (`RenderOptions::token_overrides`).

use std::collections::BTreeMap;

use crate::ast::{
    Dimension, Duration, DurationUnit, EasingLiteral, NAMED_EASINGS, TokenBlock, TokenLiteral,
    TokenType, TokenValue, Unit,
};
use crate::color::parse_cmyk;
use crate::diagnostics::Diagnostic;

/// Apply flat string `overrides` to `block.tokens` before token resolution
/// and defaults lowering.
///
/// Iterates `overrides` in deterministic `BTreeMap` order. Unknown token ids
/// emit `token.override_unknown` (warning). Invalid values or non-overridable
/// token types emit `token.invalid_override` (error) and preserve the original
/// token value.
pub fn apply_token_overrides(
    block: &mut TokenBlock,
    overrides: &BTreeMap<String, String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (id, raw) in overrides {
        let Some(token) = block.tokens.iter_mut().find(|t| &t.id == id) else {
            diagnostics.push(Diagnostic::warning(
                "token.override_unknown",
                format!("token override targets undeclared token `{id}`"),
                None,
                Some(id.clone()),
            ));
            continue;
        };

        let parsed = match &token.token_type {
            TokenType::Color => parse_color_override(raw),
            TokenType::Dimension => parse_dimension_override(raw),
            TokenType::Number => parse_number_override(raw),
            TokenType::FontFamily => parse_font_family_override(raw),
            TokenType::FontWeight => parse_font_weight_override(raw),
            TokenType::Duration => parse_duration_override(raw),
            TokenType::Easing => parse_easing_override(raw),
            TokenType::Gradient
            | TokenType::Shadow
            | TokenType::Filter
            | TokenType::Mask
            | TokenType::Unknown(_) => Err(format!(
                "token `{id}` of type `{}` cannot be overridden from a flat string",
                super::resolve::type_name_of(&token.token_type)
            )),
        };

        match parsed {
            Ok(literal) => {
                token.value = TokenValue::Literal(literal);
            }
            Err(reason) => {
                diagnostics.push(Diagnostic::error(
                    "token.invalid_override",
                    format!("invalid override for token `{id}`: {reason}"),
                    token.source_span,
                    Some(id.clone()),
                ));
            }
        }
    }
}

fn parse_color_override(raw: &str) -> Result<TokenLiteral, String> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed.strip_prefix('#')
        && (hex.len() == 6 || hex.len() == 8)
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Ok(TokenLiteral::String(trimmed.to_string()));
    }
    if parse_cmyk(trimmed).is_some() {
        return Ok(TokenLiteral::String(trimmed.to_string()));
    }
    Err(format!(
        "expected `#rrggbb`, `#rrggbbaa`, or `cmyk(...)`, got `{raw}`"
    ))
}

fn parse_dimension_override(raw: &str) -> Result<TokenLiteral, String> {
    let trimmed = raw.trim();
    let (unit_str, num_str) = if let Some(rest) = trimmed.strip_prefix('(') {
        let Some((u, n)) = rest.split_once(')') else {
            return Err(format!("malformed unit annotation in `{raw}`"));
        };
        (u.trim(), n.trim())
    } else {
        let split_idx = trimmed
            .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+')
            .unwrap_or(trimmed.len());
        let (n, u) = trimmed.split_at(split_idx);
        (u.trim(), n.trim())
    };

    if unit_str.is_empty() || num_str.is_empty() {
        return Err(format!(
            "expected `<number><unit>` or `(unit)<number>`, got `{raw}`"
        ));
    }

    let unit = Unit::from_annotation(unit_str);
    if matches!(unit, Unit::Unknown(_)) {
        return Err(format!("unknown dimension unit `{unit_str}`"));
    }

    let value: f64 = num_str
        .parse()
        .map_err(|_| format!("invalid number `{num_str}` in dimension `{raw}`"))?;
    if !value.is_finite() {
        return Err(format!("non-finite dimension value in `{raw}`"));
    }

    Ok(TokenLiteral::Dimension(Dimension { value, unit }))
}

fn parse_number_override(raw: &str) -> Result<TokenLiteral, String> {
    let trimmed = raw.trim();
    let value: f64 = trimmed
        .parse()
        .map_err(|_| format!("expected finite number, got `{raw}`"))?;
    if !value.is_finite() {
        return Err(format!("non-finite number `{raw}`"));
    }
    Ok(TokenLiteral::Number(value))
}

fn is_safe_css_text(s: &str) -> bool {
    !s.is_empty()
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, ';' | '{' | '}' | '<' | '>' | '"' | '\'' | '\\'))
}

fn parse_font_family_override(raw: &str) -> Result<TokenLiteral, String> {
    let trimmed = raw.trim();
    if !is_safe_css_text(trimmed) {
        return Err(format!("invalid or unsafe font-family `{raw}`"));
    }
    Ok(TokenLiteral::String(trimmed.to_string()))
}

fn parse_font_weight_override(raw: &str) -> Result<TokenLiteral, String> {
    let trimmed = raw.trim();
    let value: f64 = trimmed
        .parse()
        .map_err(|_| format!("expected integral font-weight in 100..=900, got `{raw}`"))?;
    if !value.is_finite() || !(100.0..=900.0).contains(&value) || value.fract() != 0.0 {
        return Err(format!(
            "expected integral font-weight in 100..=900, got `{raw}`"
        ));
    }
    Ok(TokenLiteral::Number(value))
}

fn parse_duration_override(raw: &str) -> Result<TokenLiteral, String> {
    let trimmed = raw.trim();
    let (unit_str, num_str) = if let Some(rest) = trimmed.strip_prefix('(') {
        let Some((u, n)) = rest.split_once(')') else {
            return Err(format!("malformed duration unit annotation in `{raw}`"));
        };
        (u.trim(), n.trim())
    } else {
        let split_idx = trimmed
            .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-' && c != '+')
            .unwrap_or(trimmed.len());
        let (n, u) = trimmed.split_at(split_idx);
        (u.trim(), n.trim())
    };

    if unit_str.is_empty() || num_str.is_empty() {
        return Err(format!(
            "expected `<number>ms`/`<number>s` or `(ms)<number>`, got `{raw}`"
        ));
    }

    let unit = DurationUnit::from_annotation(unit_str);
    if matches!(unit, DurationUnit::Unknown(_)) {
        return Err(format!("unknown duration unit `{unit_str}`"));
    }

    let value: f64 = num_str
        .parse()
        .map_err(|_| format!("invalid number `{num_str}` in duration `{raw}`"))?;
    if !value.is_finite() || value < 0.0 {
        return Err(format!(
            "duration value must be finite and non-negative in `{raw}`"
        ));
    }

    Ok(TokenLiteral::Duration(Duration { value, unit }))
}

fn parse_easing_override(raw: &str) -> Result<TokenLiteral, String> {
    let trimmed = raw.trim();
    if trimmed == "linear" {
        return Ok(TokenLiteral::Easing(EasingLiteral::Linear));
    }
    if NAMED_EASINGS.contains(&trimmed) {
        return Ok(TokenLiteral::Easing(EasingLiteral::Named(
            trimmed.to_string(),
        )));
    }
    Err(format!(
        "unknown easing `{raw}`; expected one of: {}",
        NAMED_EASINGS.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Token;

    fn make_token(id: &str, token_type: TokenType, literal: TokenLiteral) -> Token {
        Token {
            id: id.to_string(),
            token_type,
            value: TokenValue::Literal(literal),
            set: None,
            source_span: None,
        }
    }

    #[test]
    fn overrides_valid_primitives() {
        let mut block = TokenBlock {
            tokens: vec![
                make_token(
                    "brand.primary",
                    TokenType::Color,
                    TokenLiteral::String("#000000".to_string()),
                ),
                make_token(
                    "space.md",
                    TokenType::Dimension,
                    TokenLiteral::Dimension(Dimension {
                        value: 16.0,
                        unit: Unit::Px,
                    }),
                ),
                make_token("scale.ratio", TokenType::Number, TokenLiteral::Number(1.25)),
                make_token(
                    "font.body",
                    TokenType::FontFamily,
                    TokenLiteral::String("Inter".to_string()),
                ),
                make_token(
                    "font.bold",
                    TokenType::FontWeight,
                    TokenLiteral::Number(700.0),
                ),
                make_token(
                    "motion.fast",
                    TokenType::Duration,
                    TokenLiteral::Duration(Duration {
                        value: 150.0,
                        unit: DurationUnit::Ms,
                    }),
                ),
                make_token(
                    "motion.ease",
                    TokenType::Easing,
                    TokenLiteral::Easing(EasingLiteral::Linear),
                ),
            ],
            format: "zenith-token-v1".to_owned(),
        };

        let mut overrides = BTreeMap::new();
        overrides.insert("brand.primary".to_string(), "#ff5500".to_string());
        overrides.insert("space.md".to_string(), "24pt".to_string());
        overrides.insert("scale.ratio".to_string(), "1.5".to_string());
        overrides.insert("font.body".to_string(), "IBM Plex Sans".to_string());
        overrides.insert("font.bold".to_string(), "600".to_string());
        overrides.insert("motion.fast".to_string(), "(s)0.25".to_string());
        overrides.insert("motion.ease".to_string(), "ease-out".to_string());

        let mut diags = Vec::new();
        apply_token_overrides(&mut block, &overrides, &mut diags);
        assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");

        assert_eq!(
            block.tokens[0].value,
            TokenValue::Literal(TokenLiteral::String("#ff5500".to_string()))
        );
        assert_eq!(
            block.tokens[1].value,
            TokenValue::Literal(TokenLiteral::Dimension(Dimension {
                value: 24.0,
                unit: Unit::Pt,
            }))
        );
        assert_eq!(
            block.tokens[2].value,
            TokenValue::Literal(TokenLiteral::Number(1.5))
        );
        assert_eq!(
            block.tokens[3].value,
            TokenValue::Literal(TokenLiteral::String("IBM Plex Sans".to_string()))
        );
        assert_eq!(
            block.tokens[4].value,
            TokenValue::Literal(TokenLiteral::Number(600.0))
        );
        assert_eq!(
            block.tokens[5].value,
            TokenValue::Literal(TokenLiteral::Duration(Duration {
                value: 0.25,
                unit: DurationUnit::S,
            }))
        );
        assert_eq!(
            block.tokens[6].value,
            TokenValue::Literal(TokenLiteral::Easing(EasingLiteral::Named(
                "ease-out".to_string()
            )))
        );
    }

    #[test]
    fn unknown_and_invalid_overrides_emit_diagnostics_and_preserve_original() {
        let mut block = TokenBlock {
            tokens: vec![
                make_token(
                    "brand.primary",
                    TokenType::Color,
                    TokenLiteral::String("#112233".to_string()),
                ),
                make_token(
                    "font.body",
                    TokenType::FontFamily,
                    TokenLiteral::String("Inter".to_string()),
                ),
                make_token(
                    "font.weight",
                    TokenType::FontWeight,
                    TokenLiteral::Number(400.0),
                ),
                make_token(
                    "bg.grad",
                    TokenType::Gradient,
                    TokenLiteral::String("unused".to_string()),
                ),
            ],
            format: "zenith-token-v1".to_owned(),
        };

        let mut overrides = BTreeMap::new();
        overrides.insert("missing.token".to_string(), "#ffffff".to_string());
        overrides.insert("brand.primary".to_string(), "not-a-color".to_string());
        overrides.insert("font.body".to_string(), "Inter; color: red".to_string());
        overrides.insert("font.weight".to_string(), "450.5".to_string());
        overrides.insert("bg.grad".to_string(), "#ffffff".to_string());

        let mut diags = Vec::new();
        apply_token_overrides(&mut block, &overrides, &mut diags);

        assert_eq!(diags.len(), 5);
        assert!(diags.iter().any(|d| d.code == "token.override_unknown"));
        assert_eq!(
            diags
                .iter()
                .filter(|d| d.code == "token.invalid_override")
                .count(),
            4
        );
        // Originals preserved
        assert_eq!(
            block.tokens[0].value,
            TokenValue::Literal(TokenLiteral::String("#112233".to_string()))
        );
        assert_eq!(
            block.tokens[1].value,
            TokenValue::Literal(TokenLiteral::String("Inter".to_string()))
        );
        assert_eq!(
            block.tokens[2].value,
            TokenValue::Literal(TokenLiteral::Number(400.0))
        );
    }

    #[test]
    fn cmyk_accepted_and_negative_duration_or_non_finite_rejected() {
        let mut block = TokenBlock {
            tokens: vec![
                make_token(
                    "brand.cmyk",
                    TokenType::Color,
                    TokenLiteral::String("#000000".to_string()),
                ),
                make_token(
                    "motion.fast",
                    TokenType::Duration,
                    TokenLiteral::Duration(Duration {
                        value: 150.0,
                        unit: DurationUnit::Ms,
                    }),
                ),
                make_token("scale.ratio", TokenType::Number, TokenLiteral::Number(1.25)),
                make_token("scale.inf", TokenType::Number, TokenLiteral::Number(2.0)),
            ],
            format: "zenith-token-v1".to_owned(),
        };

        let mut overrides = BTreeMap::new();
        overrides.insert("brand.cmyk".to_string(), "cmyk(0,100,100,0)".to_string());
        overrides.insert("motion.fast".to_string(), "-50ms".to_string());
        overrides.insert("scale.ratio".to_string(), "NaN".to_string());
        overrides.insert("scale.inf".to_string(), "inf".to_string());

        let mut diags = Vec::new();
        apply_token_overrides(&mut block, &overrides, &mut diags);

        assert_eq!(
            diags
                .iter()
                .filter(|d| d.code == "token.invalid_override")
                .count(),
            3
        );
        assert_eq!(
            block.tokens[0].value,
            TokenValue::Literal(TokenLiteral::String("cmyk(0,100,100,0)".to_string()))
        );
        assert_eq!(
            block.tokens[1].value,
            TokenValue::Literal(TokenLiteral::Duration(Duration {
                value: 150.0,
                unit: DurationUnit::Ms,
            }))
        );
        assert_eq!(
            block.tokens[2].value,
            TokenValue::Literal(TokenLiteral::Number(1.25))
        );
        assert_eq!(
            block.tokens[3].value,
            TokenValue::Literal(TokenLiteral::Number(2.0))
        );
    }

    #[test]
    fn easing_override_accepts_named_easings_and_rejects_unknown() {
        let mut block = TokenBlock {
            tokens: vec![
                make_token(
                    "motion.lin",
                    TokenType::Easing,
                    TokenLiteral::Easing(EasingLiteral::Named("ease".to_string())),
                ),
                make_token(
                    "motion.snap",
                    TokenType::Easing,
                    TokenLiteral::Easing(EasingLiteral::Linear),
                ),
                make_token(
                    "motion.bad",
                    TokenType::Easing,
                    TokenLiteral::Easing(EasingLiteral::Linear),
                ),
            ],
            format: "zenith-token-v1".to_owned(),
        };

        let mut overrides = BTreeMap::new();
        overrides.insert("motion.lin".to_string(), "linear".to_string());
        overrides.insert("motion.snap".to_string(), "snappy".to_string());
        overrides.insert("motion.bad".to_string(), "wobbly".to_string());

        let mut diags = Vec::new();
        apply_token_overrides(&mut block, &overrides, &mut diags);

        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "token.invalid_override");
        assert!(
            diags[0].message.contains("unknown easing `wobbly`"),
            "unexpected message: {}",
            diags[0].message
        );
        assert_eq!(
            block.tokens[0].value,
            TokenValue::Literal(TokenLiteral::Easing(EasingLiteral::Linear))
        );
        assert_eq!(
            block.tokens[1].value,
            TokenValue::Literal(TokenLiteral::Easing(EasingLiteral::Named(
                "snappy".to_string()
            )))
        );
        assert_eq!(
            block.tokens[2].value,
            TokenValue::Literal(TokenLiteral::Easing(EasingLiteral::Linear))
        );
    }

    #[test]
    fn non_overridable_diagnostic_uses_canonical_kdl_type_name() {
        let mut block = TokenBlock {
            tokens: vec![make_token(
                "bg.grad",
                TokenType::Gradient,
                TokenLiteral::String("unused".to_string()),
            )],
            format: "zenith-token-v1".to_owned(),
        };

        let mut overrides = BTreeMap::new();
        overrides.insert("bg.grad".to_string(), "#ffffff".to_string());

        let mut diags = Vec::new();
        apply_token_overrides(&mut block, &overrides, &mut diags);

        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "token.invalid_override");
        assert!(
            diags[0].message.contains("`gradient`"),
            "expected canonical `gradient`, got: {}",
            diags[0].message
        );
        assert!(
            !diags[0].message.contains("Gradient"),
            "must not leak Rust variant name `Gradient`: {}",
            diags[0].message
        );
    }
}
