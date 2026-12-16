//! A fake for tests, with assertions about the documents the application generated.

use std::fmt::Write as _;
use std::sync::Arc;

use crate::driver::Document;
use crate::drivers::{FakeDriver, Saved};
use crate::html::escape;
use crate::manager::{self, PdfManager};

/// Replaces every PDF driver of the test's application with a [`FakeDriver`], until the returned
/// [`PdfFake`] is dropped:
///
/// ```no_run
/// use crenspire_pdf::Pdf;
/// use laravel::testing::prelude::*;
///
/// # async fn example(app: Application) {
/// let pdfs = crenspire_pdf::fake().await;
///
/// app.get("/invoices/42/pdf")
///     .await
///     .assert_ok()
///     .assert_header("content-type", "application/pdf")
///     .assert_download("invoice-42.pdf");
///
/// pdfs.assert_view_is("invoices.show");
/// pdfs.assert_see("Invoice 42");
/// # }
/// ```
///
/// Views still render, so a broken view still fails the test, and each document prints as a
/// blank page of its paper size.
///
/// # Panics
///
/// Panics outside the application, or when the application didn't register the
/// [`PdfServiceProvider`](crate::PdfServiceProvider).
pub async fn fake() -> PdfFake {
    let manager = match manager::resolve().await {
        Ok(manager) => manager,
        Err(error) => panic!("{error}"),
    };
    let driver = Arc::new(FakeDriver::new());
    let previous = manager.install_fake(Some(Arc::clone(&driver)));

    PdfFake {
        driver,
        manager,
        previous,
    }
}

/// An installed fake, with assertions that panic when they fail. Dropping it restores the
/// application's drivers.
#[must_use = "bind the fake to a name, as in `let pdfs = crenspire_pdf::fake().await;`, because dropping it stops faking"]
#[derive(Debug)]
pub struct PdfFake {
    driver: Arc<FakeDriver>,
    manager: Arc<PdfManager>,
    previous: Option<Arc<FakeDriver>>,
}

impl PdfFake {
    /// Makes every print fail with `error`, to test how the application handles a failure.
    pub fn fail_with(self, error: laravel::Error) -> Self {
        self.driver.fail_with(error);
        self
    }

    /// Every document generated, in order.
    #[must_use]
    pub fn documents(&self) -> Vec<Document> {
        self.driver.documents()
    }

    /// Every document saved, in order.
    #[must_use]
    pub fn saves(&self) -> Vec<Saved> {
        self.driver.saves()
    }

    /// Asserts that at least one document was generated.
    ///
    /// # Panics
    ///
    /// Panics when none was.
    #[track_caller]
    pub fn assert_generated(&self) -> &Self {
        assert!(
            !self.documents().is_empty(),
            "expected a generated PDF, but none was generated"
        );
        self
    }

    /// Asserts that a generated document matches `predicate`.
    ///
    /// # Panics
    ///
    /// Panics when no document matches.
    #[track_caller]
    pub fn assert_generated_where(&self, predicate: impl Fn(&Document) -> bool) -> &Self {
        let documents = self.documents();
        assert!(
            documents.iter().any(predicate),
            "none of the {} generated PDFs matches:\n{}",
            documents.len(),
            describe(&documents)
        );
        self
    }

    /// Asserts that exactly `count` documents were generated.
    ///
    /// # Panics
    ///
    /// Panics when another number was.
    #[track_caller]
    pub fn assert_generated_count(&self, count: usize) -> &Self {
        let documents = self.documents();
        assert!(
            documents.len() == count,
            "{} PDFs were generated, but {count} were expected:\n{}",
            documents.len(),
            describe(&documents)
        );
        self
    }

    /// Asserts that no document was generated.
    ///
    /// # Panics
    ///
    /// Panics when one was.
    #[track_caller]
    pub fn assert_nothing_generated(&self) -> &Self {
        let documents = self.documents();
        assert!(
            documents.is_empty(),
            "expected no generated PDFs, but {} were generated:\n{}",
            documents.len(),
            describe(&documents)
        );
        self
    }

    /// Asserts that a document was rendered from the view named `name`.
    ///
    /// # Panics
    ///
    /// Panics when none was.
    #[track_caller]
    pub fn assert_view_is(&self, name: &str) -> &Self {
        let documents = self.documents();
        assert!(
            documents.iter().any(|document| document.view.as_deref() == Some(name)),
            "no PDF was rendered from the view `{name}`:\n{}",
            describe(&documents)
        );
        self
    }

    /// Asserts that a generated document's HTML contains `text`, whether or not the view escaped
    /// it.
    ///
    /// # Panics
    ///
    /// Panics when none does.
    #[track_caller]
    pub fn assert_see(&self, text: &str) -> &Self {
        let escaped = escape(text);
        assert!(
            self.documents()
                .iter()
                .any(|document| document.html.contains(text) || document.html.contains(&escaped)),
            "no generated PDF contains `{text}`"
        );
        self
    }

    /// Asserts that a document was saved to `path` on the disk named `disk`, which is the default
    /// disk's name when the application didn't choose one.
    ///
    /// # Panics
    ///
    /// Panics when none was.
    #[track_caller]
    pub fn assert_saved(&self, disk: &str, path: &str) -> &Self {
        self.assert_saved_where(disk, path, |_| true)
    }

    /// Asserts that a document matching `predicate` was saved to `path` on `disk`.
    ///
    /// # Panics
    ///
    /// Panics when none was.
    #[track_caller]
    pub fn assert_saved_where(&self, disk: &str, path: &str, predicate: impl Fn(&Document) -> bool) -> &Self {
        let saves = self.saves();
        assert!(
            saves
                .iter()
                .any(|saved| saved.disk == disk && saved.path == path && predicate(&saved.document)),
            "no matching PDF was saved to `{path}` on the `{disk}` disk; saved: {}",
            describe_saves(&saves)
        );
        self
    }

    /// Asserts that no document was saved to `path` on `disk`.
    ///
    /// # Panics
    ///
    /// Panics when one was.
    #[track_caller]
    pub fn assert_not_saved(&self, disk: &str, path: &str) -> &Self {
        assert!(
            !self
                .saves()
                .iter()
                .any(|saved| saved.disk == disk && saved.path == path),
            "a PDF was saved to `{path}` on the `{disk}` disk"
        );
        self
    }
}

impl Drop for PdfFake {
    fn drop(&mut self) {
        self.manager.install_fake(self.previous.take());
    }
}

fn describe(documents: &[Document]) -> String {
    if documents.is_empty() {
        return "  (none)".to_owned();
    }

    let mut lines = String::new();
    for document in documents {
        let source = document
            .view
            .as_ref()
            .map_or_else(|| "HTML".to_owned(), |view| format!("view {view}"));
        let size = document.options.paper_size();
        let _ = writeln!(
            lines,
            "  {} from {source}, {}x{}mm{}",
            document.name,
            size.width,
            size.height,
            if document.options.landscape { " landscape" } else { "" }
        );
    }

    lines
}

fn describe_saves(saves: &[Saved]) -> String {
    if saves.is_empty() {
        return "none".to_owned();
    }

    saves
        .iter()
        .map(|saved| format!("{}:{}", saved.disk, saved.path))
        .collect::<Vec<_>>()
        .join(", ")
}
