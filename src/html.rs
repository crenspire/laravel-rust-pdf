//! Helpers that prepare HTML for the printers and build response headers.

use std::fmt::Write as _;

use crate::Document;

/// A `<style>` element that sets the document's page size and margins with an `@page` rule, and
/// prints backgrounds. It goes before the document's own styles, so the document's `@page` rules
/// win.
pub(crate) fn page_style(document: &Document) -> String {
    let options = &document.options;
    let mut page = Vec::new();
    if !options.prefer_css_page_size {
        let size = options.paper_size();
        page.push(format!("size: {}mm {}mm;", size.width, size.height));
    }
    if let Some(margins) = options.margins {
        page.push(format!(
            "margin: {}mm {}mm {}mm {}mm;",
            margins.top, margins.right, margins.bottom, margins.left
        ));
    }

    let mut style = String::from("<style>html { -webkit-print-color-adjust: exact; print-color-adjust: exact; }");
    if !page.is_empty() {
        let _ = write!(style, " @page {{ {} }}", page.join(" "));
    }
    style.push_str("</style>");

    style
}

/// Inserts `markup` at the start of the document's `<head>`, or after its `<html>` or doctype when
/// it has no `<head>`, so the markup comes before the document's own styles.
pub(crate) fn inject_head(html: &str, markup: &str) -> String {
    let lower = html.to_ascii_lowercase();
    for tag in ["<head", "<html", "<!doctype"] {
        let mut from = 0;
        while let Some(found) = lower[from..].find(tag) {
            let start = from + found;
            let next = start + tag.len();
            from = next;
            // The tag's name must end here, so `<header>` isn't taken for `<head>`...
            if lower[next..]
                .chars()
                .next()
                .is_some_and(|c| !matches!(c, ' ' | '\t' | '\r' | '\n' | '>' | '/'))
            {
                continue;
            }
            let Some(end) = lower[start..].find('>') else {
                return format!("{markup}{html}");
            };
            let at = start + end + 1;

            return format!("{}{markup}{}", &html[..at], &html[at..]);
        }
    }

    format!("{markup}{html}")
}

/// Wraps a header or footer fragment in a complete document, as Chrome prints them. Chrome prints
/// them at a font size of zero unless the template sets one, so a fragment gets a small default.
pub(crate) fn wrap_fragment(html: &str) -> String {
    if html.to_ascii_lowercase().contains("<html") {
        return html.to_owned();
    }

    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>body {{ font-size: 10px; margin: 0 10mm; }}</style></head><body>{html}</body></html>"
    )
}

/// Escapes text for HTML, as the framework's views escape values.
pub(crate) fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#039;"),
            c => escaped.push(c),
        }
    }

    escaped
}

/// A `Content-Disposition` value for `name`, with an ASCII fallback and a UTF-8 `filename*` when
/// the name isn't plain ASCII.
pub(crate) fn disposition(kind: &str, name: &str) -> String {
    let fallback: String = name
        .chars()
        .filter(|&c| c != '%')
        .map(|c| {
            if !c.is_ascii() || c.is_ascii_control() || matches!(c, '"' | '\\' | '/') {
                '_'
            } else {
                c
            }
        })
        .collect();

    let mut value = format!("{kind}; filename=\"{fallback}\"");
    if fallback != name {
        value.push_str("; filename*=UTF-8''");
        for byte in name.bytes() {
            if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
                value.push(char::from(byte));
            } else {
                let _ = write!(value, "%{byte:02X}");
            }
        }
    }

    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_goes_at_the_start_of_the_head() {
        assert_eq!(
            inject_head(
                "<!DOCTYPE html><html><head><title>x</title></head></html>",
                "<style></style>"
            ),
            "<!DOCTYPE html><html><head><style></style><title>x</title></head></html>"
        );
        assert_eq!(
            inject_head("<html><body><header>x</header></body></html>", "<style></style>"),
            "<html><style></style><body><header>x</header></body></html>"
        );
        assert_eq!(inject_head("<p>x</p>", "<style></style>"), "<style></style><p>x</p>");
    }

    #[test]
    fn non_ascii_names_get_a_utf8_filename() {
        assert_eq!(disposition("inline", "invoice.pdf"), "inline; filename=\"invoice.pdf\"");
        assert_eq!(
            disposition("attachment", "Rechnung Ä.pdf"),
            "attachment; filename=\"Rechnung _.pdf\"; filename*=UTF-8''Rechnung%20%C3%84.pdf"
        );
    }
}
