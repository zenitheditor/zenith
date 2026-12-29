//! Strict URL validation policy for Delivery mode.
//!
//! Parses URLs with the `url` crate (already in the workspace dependency tree),
//! rejects control characters, backslashes, userinfo (`user@host`), empty hosts
//! on hierarchical schemes, disallowed schemes, and hosts outside an optional
//! allowlist. Host comparison is ASCII punycode and case-insensitive.

/// Host-supplied policy governing allowed URL schemes and hosts in Delivery mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPolicy {
    /// Allowed URL schemes, stored lowercase ASCII (default: `["https", "mailto"]`).
    pub schemes: Vec<String>,
    /// Optional host allowlist. Exact entries match `host == entry`. Leading-dot
    /// entries (`.example.com`) match subdomains (`app.example.com`,
    /// `a.b.example.com`), not `example.com` itself and not `notexample.com`.
    pub allowed_hosts: Option<Vec<String>>,
}

impl Default for LinkPolicy {
    fn default() -> Self {
        Self {
            schemes: vec!["https".to_owned(), "mailto".to_owned()],
            allowed_hosts: None,
        }
    }
}

/// Machine-readable reason why a URL failed [`LinkPolicy::validate_url`].
/// Never carries the raw URL value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkValidationError {
    Empty,
    ControlChar,
    Backslash,
    InvalidUrl,
    DisallowedScheme,
    Userinfo,
    EmptyHost,
    DisallowedHost,
}

impl LinkValidationError {
    /// Short safe reason suitable for diagnostic messages (no URL value).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "URL is empty",
            Self::ControlChar => "URL contains control characters",
            Self::Backslash => "URL contains backslash characters",
            Self::InvalidUrl => "URL could not be parsed",
            Self::DisallowedScheme => "URL scheme is not allowed by link policy",
            Self::Userinfo => "URL must not contain userinfo (user@host)",
            Self::EmptyHost => "URL is missing a host",
            Self::DisallowedHost => "URL host is not in the allowed host list",
        }
    }
}

impl LinkPolicy {
    /// Create a policy allowing the default schemes (`https`, `mailto`) and any host.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the allowed scheme list (normalized to lowercase ASCII).
    #[must_use]
    pub fn with_schemes<I, S>(mut self, schemes: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.schemes = schemes
            .into_iter()
            .map(|s| s.as_ref().trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        self
    }

    /// Add one allowed scheme (e.g. a custom app scheme like `"myapp"`).
    #[must_use]
    pub fn with_scheme(mut self, scheme: &str) -> Self {
        let lower = scheme.trim().to_ascii_lowercase();
        if !lower.is_empty() && !self.schemes.contains(&lower) {
            self.schemes.push(lower);
        }
        self
    }

    /// Restrict hierarchical URLs to the given host allowlist.
    /// Entries are normalized to lowercase ASCII; leading `.` allows subdomains.
    #[must_use]
    pub fn with_allowed_hosts<I, S>(mut self, hosts: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.allowed_hosts = Some(
            hosts
                .into_iter()
                .map(|h| normalize_host_pattern(h.as_ref()))
                .filter(|h| !h.is_empty())
                .collect(),
        );
        self
    }

    /// Validate `raw` against this policy.
    ///
    /// Never includes `raw` in the returned error. On success returns the
    /// trimmed URL string.
    pub fn validate_url(&self, raw: &str) -> Result<String, LinkValidationError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(LinkValidationError::Empty);
        }
        if trimmed.chars().any(char::is_control) {
            return Err(LinkValidationError::ControlChar);
        }
        if trimmed.contains('\\') {
            return Err(LinkValidationError::Backslash);
        }

        // Reject raw `@` in authority and empty raw authority (`https:///path`)
        // before WHATWG URL normalization collapses extra slashes.
        let parsed = url::Url::parse(trimmed).map_err(|_| LinkValidationError::InvalidUrl)?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        if !self.schemes.iter().any(|s| s == &scheme) {
            return Err(LinkValidationError::DisallowedScheme);
        }

        // `mailto:` and opaque custom schemes (`myapp:action/123`) have no authority.
        if scheme == "mailto" {
            if parsed.path().is_empty() {
                return Err(LinkValidationError::InvalidUrl);
            }
            return Ok(trimmed.to_owned());
        }

        let has_double_slash = trimmed
            .split_once(':')
            .is_some_and(|(_, rest)| rest.starts_with("//"));
        if !parsed.cannot_be_a_base() || has_double_slash {
            if !parsed.username().is_empty() || parsed.password().is_some() {
                return Err(LinkValidationError::Userinfo);
            }
            if let Some((_, after_scheme)) = trimmed.split_once("://") {
                let authority = after_scheme
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or(after_scheme);
                if authority.is_empty() {
                    return Err(LinkValidationError::EmptyHost);
                }
                if authority.contains('@') {
                    return Err(LinkValidationError::Userinfo);
                }
            }

            let Some(host_str) = parsed.host_str() else {
                return Err(LinkValidationError::EmptyHost);
            };
            if host_str.is_empty() {
                return Err(LinkValidationError::EmptyHost);
            }
            if let Some(allowlist) = &self.allowed_hosts {
                let host_ascii = host_str.to_ascii_lowercase();
                let allowed = allowlist.iter().any(|pattern| {
                    if pattern.starts_with('.') {
                        host_ascii.ends_with(pattern.as_str())
                    } else {
                        host_ascii == *pattern
                    }
                });
                if !allowed {
                    return Err(LinkValidationError::DisallowedHost);
                }
            }
        }

        Ok(trimmed.to_owned())
    }
}

fn normalize_host_pattern(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    if let Some(rest) = trimmed.strip_prefix('.') {
        // Normalize unicode domains to ASCII punycode via the url crate when possible.
        if let Ok(parsed) = url::Url::parse(&format!("https://{rest}"))
            && let Some(ascii) = parsed.host_str()
        {
            return format!(".{}", ascii.to_ascii_lowercase());
        }
        format!(".{rest}")
    } else {
        if let Ok(parsed) = url::Url::parse(&format!("https://{trimmed}"))
            && let Some(ascii) = parsed.host_str()
        {
            return ascii.to_ascii_lowercase();
        }
        trimmed
    }
}
