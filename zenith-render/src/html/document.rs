use crate::RenderError;

use super::runtime::{PRESENTER_CSS, PRESENTER_JS};

/// One pre-rendered slide passed into [`render_html_deck`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HtmlSlide<'a> {
    /// Page identifier from the `.zen` document.
    pub page_id: &'a str,
    /// Page width in pixels.
    pub width: f64,
    /// Page height in pixels.
    pub height: f64,
    /// Complete inline `<svg ...>...</svg>` markup with unique per-page `<defs>` IDs.
    pub svg: &'a str,
    /// Optional speaker notes for this slide.
    pub notes: Option<&'a str>,
    /// Optional pre-serialized motion IR JSON for this slide (`serde`-free).
    pub motion_json: Option<&'a str>,
    /// Optional time in milliseconds from the start of each build step on this
    /// slide to the next step or slide (`None` = manual stepping).
    pub auto_advance_ms: Option<u64>,
}

/// Deck-level options for [`render_html_deck`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HtmlDeckOptions {
    /// HTML `<title>` text.
    pub title: String,
    /// Whether advancing past the last slide wraps to slide 1.
    pub loop_deck: bool,
}

impl Default for HtmlDeckOptions {
    fn default() -> Self {
        Self {
            title: "Zenith Presentation".to_owned(),
            loop_deck: false,
        }
    }
}

/// Render a sequence of pre-rendered SVG slides into a zero-dependency,
/// offline single-file HTML presenter deck.
///
/// # Errors
/// Returns an error if `slides` is empty or any slide has non-positive dimensions.
pub fn render_html_deck(
    slides: &[HtmlSlide<'_>],
    options: &HtmlDeckOptions,
) -> Result<Vec<u8>, RenderError> {
    if slides.is_empty() {
        return Err(RenderError::new(
            "HTML deck export requires at least one slide",
        ));
    }
    for (idx, slide) in slides.iter().enumerate() {
        if !slide.width.is_finite()
            || !slide.height.is_finite()
            || slide.width <= 0.0
            || slide.height <= 0.0
        {
            return Err(RenderError::new(format!(
                "invalid HTML slide {} dimensions {} × {}",
                idx + 1,
                slide.width,
                slide.height
            )));
        }
    }

    let title = escape_html_text(&options.title);
    let mut out = String::with_capacity(
        slides.iter().map(|s| s.svg.len() + 256).sum::<usize>()
            + PRESENTER_CSS.len()
            + PRESENTER_JS.len()
            + 1024,
    );

    out.push_str("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n");
    out.push_str(&format!("<title>{title}</title>\n<style>\n"));
    out.push_str(PRESENTER_CSS);
    out.push_str("\n</style>\n</head>\n<body>\n<main id=\"zen-stage\">\n");

    for (idx, slide) in slides.iter().enumerate() {
        let page_id = escape_html_attr(slide.page_id);
        let active = if idx == 0 { " is-active" } else { "" };
        let aria_hidden = if idx == 0 { "false" } else { "true" };
        out.push_str(&format!(
            "<section class=\"zen-slide{active}\" data-page-index=\"{idx}\" data-page-id=\"{page_id}\" data-width=\"{}\" data-height=\"{}\" aria-hidden=\"{aria_hidden}\"",
            slide.width, slide.height
        ));
        if let Some(notes) = slide.notes {
            let escaped_notes = escape_html_attr(notes);
            out.push_str(&format!(" data-notes=\"{escaped_notes}\""));
        }
        if let Some(ms) = slide.auto_advance_ms.filter(|&ms| ms > 0) {
            out.push_str(&format!(" data-auto-advance=\"{ms}\""));
        }
        out.push_str(">\n");
        out.push_str(slide.svg);
        out.push_str("\n</section>\n");
    }

    out.push_str("</main>\n");
    out.push_str("<aside id=\"zen-notes-drawer\" aria-live=\"polite\"></aside>\n");
    out.push_str("<nav id=\"zen-hud\" aria-label=\"Presentation controls\">");
    out.push_str("<button id=\"zen-prev\" type=\"button\" title=\"Previous (Left)\">Prev</button>");
    out.push_str(&format!(
        "<span id=\"zen-counter\">1 / {}</span>",
        slides.len()
    ));
    out.push_str("<button id=\"zen-next\" type=\"button\" title=\"Next (Right)\">Next</button>");
    out.push_str("<button id=\"zen-grid\" type=\"button\" title=\"Overview (G)\">Grid</button>");
    out.push_str("<button id=\"zen-notes\" type=\"button\" title=\"Notes (N)\">Notes</button>");
    out.push_str("<button id=\"zen-fs\" type=\"button\" title=\"Fullscreen (F)\">Full</button>");
    out.push_str("</nav>\n");

    // Deck metadata + optional per-slide motion JSON, escaped safely for <script>.
    let mut meta = String::from("{");
    meta.push_str(&format!("\"loop\":{}", options.loop_deck));
    if slides.iter().any(|s| s.motion_json.is_some()) {
        meta.push_str(",\"motion\":[");
        for (idx, slide) in slides.iter().enumerate() {
            if idx > 0 {
                meta.push(',');
            }
            match slide.motion_json {
                Some(raw) => meta.push_str(&escape_script_json(raw)),
                None => meta.push_str("null"),
            }
        }
        meta.push(']');
    }
    meta.push('}');

    out.push_str("<script id=\"zen-deck-meta\" type=\"application/json\">");
    out.push_str(&meta);
    out.push_str("</script>\n<script>");
    out.push_str(PRESENTER_JS);
    out.push_str("</script>\n</body>\n</html>\n");

    Ok(out.into_bytes())
}

fn escape_html_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_html_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Escape `<`, `>`, and `&` inside embedded JSON so `</script>` can never break out.
fn escape_script_json(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_slide_list() {
        assert!(render_html_deck(&[], &HtmlDeckOptions::default()).is_err());
    }

    #[test]
    fn renders_offline_html_with_escaped_attributes_and_script_json() {
        let slides = [
            HtmlSlide {
                page_id: "page.<1>&\"intro\"",
                width: 1920.0,
                height: 1080.0,
                svg: "<svg viewBox=\"0 0 1920 1080\"><g data-zen-id=\"t1\"></g></svg>",
                notes: Some("Say \"hello\" <world> & smile"),
                motion_json: Some("{\"note\":\"</script><img onerror=1>\"}"),
                auto_advance_ms: Some(5000),
            },
            HtmlSlide {
                page_id: "page.2",
                width: 1920.0,
                height: 1080.0,
                svg: "<svg viewBox=\"0 0 1920 1080\"></svg>",
                notes: None,
                motion_json: None,
                auto_advance_ms: None,
            },
        ];
        let bytes = render_html_deck(
            &slides,
            &HtmlDeckOptions {
                title: "Deck <Test> & Co".to_owned(),
                loop_deck: true,
            },
        )
        .unwrap();
        let html = String::from_utf8(bytes).unwrap();
        assert!(html.contains("<title>Deck &lt;Test&gt; &amp; Co</title>"));
        assert!(html.contains("data-page-id=\"page.&lt;1&gt;&amp;&quot;intro&quot;\""));
        assert!(html.contains("data-notes=\"Say &quot;hello&quot; &lt;world&gt; &amp; smile\""));
        assert!(!html.contains("</script><img"));
        assert!(html.contains("\\u003c/script\\u003e"));
        assert_eq!(html.matches("data-auto-advance=\"5000\"").count(), 1);
        assert!(html.contains("{\"loop\":true"));
        assert!(html.contains("1 / 2"));
    }
}
