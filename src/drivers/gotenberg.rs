//! The `gotenberg` driver, which sends documents to a Gotenberg server.

use std::time::Duration;

use laravel::http::client::{self, Attachment};
use laravel::storage::Bytes;

use crate::driver::{Document, Driver};
use crate::error::PdfError;
use crate::html::wrap_fragment;
use crate::options::PageOptions;

/// Prints documents with a [Gotenberg](https://gotenberg.dev) server, which runs Chromium in a
/// container of its own.
///
/// It posts each document to the server's `/forms/chromium/convert/html` route through
/// [`laravel::http::client`], so tests may fake it with `laravel::http::client::fake()`. It
/// prints headers and footers, with Chromium's `pageNumber` and `totalPages` elements. It's the
/// driver for production containers, where the application's image doesn't need a browser.
#[derive(Debug, Clone, Default)]
pub struct GotenbergDriver {
    url: String,
    username: Option<String>,
    password: Option<String>,
    timeout: Option<Duration>,
}

impl GotenbergDriver {
    /// The name `PDF_DRIVER` selects it by.
    pub const NAME: &'static str = "gotenberg";

    /// A driver for the server at `url`, such as `http://gotenberg:3000`.
    #[must_use]
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into().trim_end_matches('/').to_owned(),
            ..Self::default()
        }
    }

    /// Sends basic auth credentials, for a server started with `--api-enable-basic-auth`.
    #[must_use]
    pub fn basic_auth(mut self, username: impl Into<String>, password: impl Into<String>) -> Self {
        self.username = Some(username.into());
        self.password = Some(password.into());
        self
    }

    /// Stops waiting for a print after `timeout`.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
}

impl Driver for GotenbergDriver {
    async fn generate(&self, document: &Document) -> Result<Bytes, PdfError> {
        if self.url.is_empty() {
            return Err(PdfError::GotenbergUrlMissing);
        }

        let mut request = client::post(format!("{}/forms/chromium/convert/html", self.url))
            .timeout(self.timeout.unwrap_or(Duration::from_secs(60)))
            .accept("application/pdf")
            .form(fields(&document.options))
            .attach("files", html_file(document.html.clone(), "index.html"))
            .ensure_successful();
        if let Some(header) = &document.header {
            request = request.attach("files", html_file(wrap_fragment(header), "header.html"));
        }
        if let Some(footer) = &document.footer {
            request = request.attach("files", html_file(wrap_fragment(footer), "footer.html"));
        }
        if let Some(username) = &self.username {
            request = request.basic_auth(username, self.password.as_deref().unwrap_or_default());
        }

        match request.await {
            Ok(response) => Ok(response.bytes().clone()),
            Err(error @ client::Error::Status(_)) => Err(PdfError::GotenbergFailed(error)),
            Err(error) => Err(PdfError::GotenbergUnreachable(error)),
        }
    }
}

/// An HTML file for Gotenberg's `files` field.
fn html_file(html: String, name: &str) -> Attachment {
    Attachment::from_data(html, name).mime("text/html")
}

/// The form fields that give Gotenberg the page settings. Lengths are in inches, which every
/// Gotenberg version reads.
fn fields(options: &PageOptions) -> Vec<(&'static str, String)> {
    let mut size = options.paper_size();
    if options.landscape && size.width > size.height {
        // Gotenberg turns the paper itself, so it gets the paper upright...
        std::mem::swap(&mut size.width, &mut size.height);
    }

    let mut fields = vec![
        ("paperWidth", inches(size.width)),
        ("paperHeight", inches(size.height)),
        ("landscape", options.landscape.to_string()),
        ("printBackground", "true".to_owned()),
        ("preferCssPageSize", options.prefer_css_page_size.to_string()),
    ];
    if let Some(margins) = options.margins {
        fields.extend([
            ("marginTop", inches(margins.top)),
            ("marginRight", inches(margins.right)),
            ("marginBottom", inches(margins.bottom)),
            ("marginLeft", inches(margins.left)),
        ]);
    }

    fields
}

/// A length in millimeters, as inches.
fn inches(mm: f64) -> String {
    (mm / 25.4).to_string()
}
