//! Integration tests for `link-ref` and `LinkPolicy` in Preview and Delivery modes.

use zenith_core::format::format_document;
use zenith_core::{DataMode, KdlAdapter, KdlSource, LinkPolicy, LinkValidationError};
use zenith_pipeline::Host;
use zenith_pipeline::assets::parse_data_context_json;
use zenith_pipeline::io::{MemFs, NoConfig};
use zenith_pipeline::policy::PolicyFlags;
use zenith_pipeline::render::{RenderOptions, render_email, render_pdf};

const LINK_TEMPLATE: &str = r##"zenith version=1 {
  project id="p" name="Reset Link"
  document id="doc.link" title="Reset Link" {
    page id="page.1" w=(px)600 h=(px)400 {
      text id="cta" x=(px)24 y=(px)24 w=(px)400 h=(px)40 {
        span "Reset password" link="https://preview.example.com/demo" link-ref="reset_url"
      }
    }
  }
}
"##;

#[test]
fn link_ref_kdl_parse_format_roundtrip() {
    let doc = KdlAdapter.parse(LINK_TEMPLATE.as_bytes()).unwrap();
    let formatted = String::from_utf8(format_document(&doc).unwrap()).unwrap();
    assert!(formatted.contains("link-ref=\"reset_url\""), "{formatted}");
    assert!(
        formatted.contains("link=\"https://preview.example.com/demo\""),
        "{formatted}"
    );
    let reparsed = KdlAdapter.parse(formatted.as_bytes()).unwrap();
    assert_eq!(reparsed.body.pages.len(), 1);
}

#[test]
fn link_policy_rejects_unsafe_urls_and_enforces_hosts() {
    let default_policy = LinkPolicy::default();
    assert!(
        default_policy
            .validate_url("https://example.com/reset?t=1")
            .is_ok()
    );
    assert!(
        default_policy
            .validate_url("mailto:support@example.com")
            .is_ok()
    );
    assert_eq!(
        default_policy.validate_url("http://example.com"),
        Err(LinkValidationError::DisallowedScheme)
    );
    assert_eq!(
        default_policy.validate_url("javascript:alert(1)"),
        Err(LinkValidationError::DisallowedScheme)
    );
    assert_eq!(
        default_policy.validate_url("data:text/html,<script>"),
        Err(LinkValidationError::DisallowedScheme)
    );
    assert_eq!(
        default_policy.validate_url("https://good.com@evil.com/phish"),
        Err(LinkValidationError::Userinfo)
    );
    assert_eq!(
        default_policy.validate_url("https://example.com/\r\nInjected: 1"),
        Err(LinkValidationError::ControlChar)
    );
    assert_eq!(
        default_policy.validate_url("https://example.com\\@evil.com"),
        Err(LinkValidationError::Backslash)
    );
    assert_eq!(
        default_policy.validate_url("https:///no-host"),
        Err(LinkValidationError::EmptyHost)
    );

    let host_policy = LinkPolicy::default()
        .with_allowed_hosts(["example.com", ".example.org"])
        .with_scheme("myapp");
    assert!(host_policy.validate_url("https://EXAMPLE.COM/path").is_ok());
    assert!(
        host_policy
            .validate_url("https://sub.example.org/path")
            .is_ok()
    );
    assert!(host_policy.validate_url("myapp:reset/123").is_ok());
    assert_eq!(
        host_policy.validate_url("https://evil.com/path"),
        Err(LinkValidationError::DisallowedHost)
    );
    assert_eq!(
        host_policy.validate_url("https://notexample.org/path"),
        Err(LinkValidationError::DisallowedHost)
    );
}

#[test]
fn link_ref_substitutes_in_email_html_and_text_and_falls_back_in_preview() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();

    // Preview with missing link_ref keeps authored fallback URL.
    let empty_data = parse_data_context_json("{}").unwrap();
    let preview_opts = RenderOptions::new(&flags).with_data(Some(&empty_data));
    let preview = render_email(host, LINK_TEMPLATE, None, Some(1), preview_opts).unwrap();
    let preview_html = String::from_utf8(preview.html).unwrap();
    assert!(preview_html.contains("https://preview.example.com/demo"));

    // Delivery with valid URL substitutes whole URL in HTML and plain text.
    let full_data =
        parse_data_context_json(r#"{"reset_url":"https://app.example.com/reset/abc123"}"#).unwrap();
    let delivery_opts = RenderOptions::new(&flags)
        .with_data(Some(&full_data))
        .with_data_mode(DataMode::Delivery);
    let email = render_email(host, LINK_TEMPLATE, None, Some(1), delivery_opts).unwrap();
    let html = String::from_utf8(email.html).unwrap();
    let text = String::from_utf8(email.text).unwrap();
    assert!(html.contains("https://app.example.com/reset/abc123"));
    assert!(text.contains("https://app.example.com/reset/abc123"));
    assert!(!html.contains("preview.example.com"));
}

#[test]
fn delivery_rejects_bad_link_ref_and_fixed_links_without_leaking_url() {
    let fs = MemFs::new();
    let host = Host::new(&fs, &NoConfig);
    let flags = PolicyFlags::default();
    let secret = "https://good.com@evil.com/reset-secret-5555";
    let json = serde_json::json!({ "reset_url": secret }).to_string();
    let data = parse_data_context_json(&json).unwrap();
    let opts = RenderOptions::new(&flags)
        .with_data(Some(&data))
        .with_data_mode(DataMode::Delivery);

    let err_email = render_email(host, LINK_TEMPLATE, None, Some(1), opts).unwrap_err();
    assert!(
        err_email
            .diagnostics
            .iter()
            .any(|d| d.code == "link.invalid_url" && d.is_error()),
        "got: {:?}",
        err_email.diagnostics
    );
    for d in &err_email.diagnostics {
        assert!(!d.message.contains("reset-secret-5555"));
    }

    let err_pdf = render_pdf(host, LINK_TEMPLATE, None, 1, opts).unwrap_err();
    assert!(
        err_pdf
            .diagnostics
            .iter()
            .any(|d| d.code == "link.invalid_url" && d.is_error()),
        "got: {:?}",
        err_pdf.diagnostics
    );

    // Fixed bad link in template also rejected in Delivery even with no data bindings.
    let bad_fixed = r##"zenith version=1 {
  project id="p" name="Bad Fixed Link"
  document id="doc.bad" title="Bad" {
    page id="page.1" w=(px)600 h=(px)400 {
      text id="cta" x=(px)24 y=(px)24 w=(px)400 h=(px)40 {
        span "Click" link="javascript:alert(1)"
      }
    }
  }
}
"##;
    let err_fixed = render_email(
        host,
        bad_fixed,
        None,
        Some(1),
        RenderOptions::new(&flags).with_data_mode(DataMode::Delivery),
    )
    .unwrap_err();
    assert!(
        err_fixed
            .diagnostics
            .iter()
            .any(|d| d.code == "link.invalid_url" && d.is_error()),
        "got: {:?}",
        err_fixed.diagnostics
    );
}
