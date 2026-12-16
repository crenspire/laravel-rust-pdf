//! The errors of generating a document.

use std::path::PathBuf;

use laravel::errors::Status;
use laravel::http::client;
use laravel::http::{IntoResponse, Response};
use laravel::process::ProcessFailed;

/// An error that kept a document from being generated, saved, or queued.
///
/// Every variant responds with a `500` when a handler returns it, as a failure the application
/// should report. Errors of the framework that caused a failure, such as a view that didn't
/// render, are kept in the variant as a [`laravel::Error`].
#[derive(Debug, thiserror::Error, Status)]
#[status(500)]
#[non_exhaustive]
pub enum PdfError {
    /// A page setting is invalid, such as a negative margin.
    #[error("pdf: {0}")]
    InvalidSetting(String),

    /// The document has no HTML: it was started with an empty string, or with no view.
    #[error("pdf: the document is empty: start it with `Pdf::view` or `Pdf::html`")]
    EmptyDocument,

    /// The view's data can't be serialized to a map, so it can't be rendered or queued.
    #[error("pdf: the view's data can't be serialized: {0}")]
    Data(String),

    /// A view didn't render, such as a view that doesn't exist.
    #[error("pdf: the view `{name}` can't be rendered: {error}")]
    View {
        /// The view's name.
        name: String,
        /// Why it didn't render.
        error: laravel::Error,
    },

    /// No driver has this name.
    #[error("pdf: there's no driver named `{0}`")]
    UnknownDriver(String),

    /// The driver can't print something the document asks for, such as the `chrome` driver asked
    /// for a header.
    #[error("pdf: the {driver} driver doesn't support this: {reason}")]
    Unsupported {
        /// The driver's name.
        driver: &'static str,
        /// What it can't do, and what to do instead.
        reason: &'static str,
    },

    /// No Chrome or Chromium binary was found, or the configured one doesn't exist.
    #[error(
        "pdf: no Chrome or Chromium binary was found{}: install Chromium, set PDF_CHROME_PATH to its binary, or set PDF_DRIVER=gotenberg",
        .tried.as_ref().map(|path| format!(" (tried {})", path.display())).unwrap_or_default()
    )]
    ChromeNotFound {
        /// The binary that failed to start, if the driver had one.
        tried: Option<PathBuf>,
    },

    /// Chrome exited with an error.
    #[error("pdf: chrome couldn't print the document: {0}")]
    ChromeFailed(#[source] ProcessFailed),

    /// Chrome couldn't run, or its files couldn't be written or read: it timed out, or the
    /// temporary directory isn't writable.
    #[error("pdf: chrome couldn't print the document: {0}")]
    Chrome(laravel::Error),

    /// The Gotenberg server's URL is missing.
    #[error("pdf: the gotenberg driver needs the server's URL: set PDF_GOTENBERG_URL")]
    GotenbergUrlMissing,

    /// No response came from the Gotenberg server.
    #[error("pdf: gotenberg couldn't be reached: {0}")]
    GotenbergUnreachable(#[source] client::Error),

    /// The Gotenberg server answered with an error status.
    #[error("pdf: gotenberg couldn't print the document: {0}")]
    GotenbergFailed(#[source] client::Error),

    /// The PDF couldn't be written to a storage disk.
    #[error("pdf: the document can't be saved to `{path}` on the `{disk}` disk: {error}")]
    Storage {
        /// The disk's name.
        disk: String,
        /// The path on the disk.
        path: String,
        /// Why it couldn't be written.
        error: laravel::Error,
    },

    /// The generation job couldn't be dispatched.
    #[error("pdf: the document can't be queued: {0}")]
    Queue(laravel::Error),

    /// The application didn't register the [`PdfServiceProvider`](crate::PdfServiceProvider).
    #[error("pdf: the PDF service isn't available (register `crenspire_pdf::PdfServiceProvider`): {0}")]
    NotInstalled(laravel::Error),

    /// A driver of the application's own failed.
    #[error("pdf: {0}")]
    Other(laravel::Error),
}

/// Lets a driver of the application's own use `?` on the framework's results.
impl From<laravel::Error> for PdfError {
    fn from(error: laravel::Error) -> Self {
        Self::Other(error)
    }
}

/// Lets a handler return `Result<Download, PdfError>` directly: the error renders as the
/// application's error handler renders any failure.
impl IntoResponse for PdfError {
    fn into_response(self) -> Response {
        laravel::Error::from(self).into_response()
    }
}
