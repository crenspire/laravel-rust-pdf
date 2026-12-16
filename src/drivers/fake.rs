//! The `fake` driver, which records documents instead of printing them.

use std::fmt::Write as _;
use std::sync::{Mutex, PoisonError};

use laravel::storage::Bytes;

use crate::driver::{Document, Driver};
use crate::error::PdfError;
use crate::options::PaperSize;

/// Records each document it's asked to print and returns a blank one-page PDF of the document's
/// paper size.
///
/// `PDF_DRIVER=fake` selects it, for machines without a browser, and
/// [`crenspire_pdf::fake()`](crate::fake()) installs one with assertions for tests. It's safe to
/// share between threads.
#[derive(Debug, Default)]
pub struct FakeDriver {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    documents: Vec<Document>,
    saves: Vec<Saved>,
    error: Option<laravel::Error>,
}

/// A document that [`Pdf::save`](crate::Pdf::save) wrote to a disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    /// The disk's name, with the default disk's name filled in.
    pub disk: String,
    /// The file's path on the disk.
    pub path: String,
    /// What was printed.
    pub document: Document,
}

impl FakeDriver {
    /// The name `PDF_DRIVER` selects it by.
    pub const NAME: &'static str = "fake";

    /// A fake that hasn't printed anything.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes every print fail with `error` (wrapped in [`PdfError::Other`]), to test how the
    /// application handles a failure.
    pub fn fail_with(&self, error: laravel::Error) {
        self.state().error = Some(error);
    }

    /// Every document printed, in order.
    #[must_use]
    pub fn documents(&self) -> Vec<Document> {
        self.state().documents.clone()
    }

    /// Every document saved, in order.
    #[must_use]
    pub fn saves(&self) -> Vec<Saved> {
        self.state().saves.clone()
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Driver for FakeDriver {
    async fn generate(&self, document: &Document) -> Result<Bytes, PdfError> {
        let error = {
            let mut state = self.state();
            state.documents.push(document.clone());
            state.error.clone()
        };
        if let Some(error) = error {
            return Err(PdfError::Other(error));
        }

        Ok(blank_pdf(document.options.paper_size()))
    }

    fn saved(&self, disk: &str, path: &str, document: &Document) {
        self.state().saves.push(Saved {
            disk: disk.to_owned(),
            path: path.to_owned(),
            document: document.clone(),
        });
    }
}

/// A valid PDF with one empty page of the given size.
#[must_use]
pub fn blank_pdf(size: PaperSize) -> Bytes {
    let points = |mm: f64| format!("{:.2}", mm * 72.0 / 25.4);
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << >> >>",
            points(size.width),
            points(size.height)
        ),
    ];

    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = write!(out, "{} 0 obj\n{object}\nendobj\n", index + 1);
    }
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(out, "{offset:010} 00000 n ");
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    );

    Bytes::from(out)
}
