//! KDL line scanner for `code language="kdl"` (also `zen`): Zenith's own
//! source format.
//!
//! Scans one line at a time, as the code compiler calls it. Node names are
//! keywords, `name=` properties are properties, `(unit)` annotations are
//! types, and `#true` / `#false` / `#null` / `#inf` / `#nan` are builtins.

use oxidoc_highlight::token::{Token, TokenKind};

/// Tokenize one line of KDL source.
#[must_use]
pub fn scan_kdl(line: &str) -> Vec<Token> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    // The first bare identifier after line start, `{`, or `;` is a node name.
    let mut expect_node = true;
    let push = |out: &mut Vec<Token>, kind: TokenKind, start: usize, end: usize| {
        if end > start {
            out.push(Token { kind, start, end });
        }
    };

    while let Some(&b) = bytes.get(i) {
        let rest = line.get(i..).unwrap_or("");
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if rest.starts_with("//") {
            push(&mut out, TokenKind::Comment, i, line.len());
            break;
        }
        if rest.starts_with("/*") {
            let end = rest.find("*/").map_or(line.len(), |p| i + p + 2);
            push(&mut out, TokenKind::Comment, i, end);
            i = end;
            continue;
        }
        if rest.starts_with("/-") {
            push(&mut out, TokenKind::Comment, i, i + 2);
            i += 2;
            continue;
        }
        if b == b'"' {
            let end = string_end(bytes, i + 1);
            push(&mut out, TokenKind::String, i, end);
            i = end;
            expect_node = false;
            continue;
        }
        if b == b'#' {
            if let Some(end) = raw_string_end(line, i) {
                push(&mut out, TokenKind::String, i, end);
                i = end;
                expect_node = false;
                continue;
            }
            let end = ident_end(bytes, i + 1);
            push(&mut out, TokenKind::Builtin, i, end.max(i + 1));
            i = end.max(i + 1);
            continue;
        }
        if b == b'(' {
            let end = rest.find(')').map_or(line.len(), |p| i + p + 1);
            push(&mut out, TokenKind::Type, i, end);
            i = end;
            continue;
        }
        if matches!(b, b'{' | b'}' | b';') {
            push(&mut out, TokenKind::Punctuation, i, i + 1);
            i += 1;
            expect_node = true;
            continue;
        }
        if b == b'=' {
            push(&mut out, TokenKind::Operator, i, i + 1);
            i += 1;
            continue;
        }
        if b.is_ascii_digit() || (matches!(b, b'-' | b'+') && next_is_digit(bytes, i)) {
            let end = number_end(bytes, i + 1);
            push(&mut out, TokenKind::Number, i, end);
            i = end;
            expect_node = false;
            continue;
        }
        let end = ident_end(bytes, i).max(i + 1);
        let kind = if bytes.get(end) == Some(&b'=') {
            TokenKind::Property
        } else if expect_node {
            TokenKind::Keyword
        } else {
            TokenKind::Plain
        };
        push(&mut out, kind, i, end);
        i = end;
        expect_node = false;
    }
    out
}

fn next_is_digit(bytes: &[u8], i: usize) -> bool {
    bytes.get(i + 1).is_some_and(u8::is_ascii_digit)
}

/// End of a quoted string whose body starts at `i`, past the closing quote.
fn string_end(bytes: &[u8], mut i: usize) -> usize {
    while let Some(&b) = bytes.get(i) {
        match b {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

/// End of a `#"…"#` raw string starting at `start`, or `None` when `start`
/// is not a raw string.
fn raw_string_end(line: &str, start: usize) -> Option<usize> {
    let rest = line.get(start..)?;
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    if rest.as_bytes().get(hashes) != Some(&b'"') {
        return None;
    }
    let close = format!("\"{}", "#".repeat(hashes));
    let body = start + hashes + 1;
    let end = line
        .get(body..)
        .and_then(|s| s.find(&close))
        .map_or(line.len(), |p| body + p + close.len());
    Some(end)
}

fn number_end(bytes: &[u8], mut i: usize) -> usize {
    while let Some(&b) = bytes.get(i) {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_') {
            i += 1;
        } else {
            break;
        }
    }
    i
}

/// End of a bare KDL identifier starting at `i`.
fn ident_end(bytes: &[u8], mut i: usize) -> usize {
    while let Some(&b) = bytes.get(i) {
        if b.is_ascii_whitespace()
            || matches!(
                b,
                b'=' | b'{' | b'}' | b';' | b'(' | b')' | b'"' | b'/' | b'\\' | b'[' | b']'
            )
        {
            break;
        }
        i += 1;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(line: &str) -> Vec<(TokenKind, &str)> {
        scan_kdl(line)
            .into_iter()
            .map(|t| (t.kind, line.get(t.start..t.end).unwrap_or("")))
            .collect()
    }

    #[test]
    fn cue_line_tokens() {
        assert_eq!(
            kinds(r#"cue step=1 preset="fade-up" duration=(ms)400 easing="snappy""#),
            vec![
                (TokenKind::Keyword, "cue"),
                (TokenKind::Property, "step"),
                (TokenKind::Operator, "="),
                (TokenKind::Number, "1"),
                (TokenKind::Property, "preset"),
                (TokenKind::Operator, "="),
                (TokenKind::String, "\"fade-up\""),
                (TokenKind::Property, "duration"),
                (TokenKind::Operator, "="),
                (TokenKind::Type, "(ms)"),
                (TokenKind::Number, "400"),
                (TokenKind::Property, "easing"),
                (TokenKind::Operator, "="),
                (TokenKind::String, "\"snappy\""),
            ]
        );
    }

    #[test]
    fn block_comment_builtin_and_raw_string() {
        assert_eq!(
            kinds(r##"motion { cue lines=#"2-4"# visible=#true } // note"##),
            vec![
                (TokenKind::Keyword, "motion"),
                (TokenKind::Punctuation, "{"),
                (TokenKind::Keyword, "cue"),
                (TokenKind::Property, "lines"),
                (TokenKind::Operator, "="),
                (TokenKind::String, "#\"2-4\"#"),
                (TokenKind::Property, "visible"),
                (TokenKind::Operator, "="),
                (TokenKind::Builtin, "#true"),
                (TokenKind::Punctuation, "}"),
                (TokenKind::Comment, "// note"),
            ]
        );
    }

    #[test]
    fn escaped_quote_and_negative_number_and_unterminated_string() {
        assert_eq!(
            kinds(r#"span "a \"b\"" -12.5 "open"#),
            vec![
                (TokenKind::Keyword, "span"),
                (TokenKind::String, r#""a \"b\"""#),
                (TokenKind::Number, "-12.5"),
                (TokenKind::String, "\"open"),
            ]
        );
    }
}
