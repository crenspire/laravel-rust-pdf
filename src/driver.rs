//! The [`Driver`] trait, what drivers print, and the registry of the application's own drivers.

use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use laravel::storage::Bytes;
use serde_json::Value;

use crate::error::PdfError;
use crate::options::PageOptions;

/// Turns a rendered HTML [`Document`] into PDF bytes.
///
/// The package ships [`ChromeDriver`](crate::ChromeDriver),
/// [`GotenbergDriver`](crate::GotenbergDriver), and [`FakeDriver`](crate::FakeDriver). To add
/// another, such as one that runs `wkhtmltopdf`, implement `Driver` with an `async fn` and
/// register it with [`PdfServiceProvider::driver`](crate::PdfServiceProvider::driver):
///
/// ```no_run
/// use crenspire_pdf::{Document, Driver, PdfError};
/// use laravel::storage::Bytes;
///
/// struct Wkhtmltopdf;
///
/// impl Driver for Wkhtmltopdf {
///     async fn generate(&self, document: &Document) -> Result<Bytes, PdfError> {
///         let size = document.options.paper_size(); // In millimeters...
///
///         // Write document.html to a file, run wkhtmltopdf with `laravel::process`,
///         // and read the PDF it writes...
///         # let _ = size;
///         # Ok(Bytes::new())
///     }
/// }
/// ```
///
/// Run processes and HTTP requests through `laravel::process` and `laravel::http::client`, so
/// the application's tests can fake them. A framework error converts into [`PdfError::Other`]
/// with `?`.
pub trait Driver: Send + Sync + 'static {
    /// Prints the document and returns the PDF.
    ///
    /// # Errors
    ///
    /// Fails when the document can't be printed.
    fn generate(&self, document: &Document) -> impl Future<Output = Result<Bytes, PdfError>> + Send;

    /// Called after [`Pdf::save`](crate::Pdf::save) wrote a document this driver printed, with the
    /// disk's name (the default disk's when the document chose none) and the path. Drivers that
    /// record what they print, such as [`FakeDriver`](crate::FakeDriver), override it; the
    /// default does nothing.
    fn saved(&self, disk: &str, path: &str, document: &Document) {
        let _ = (disk, path, document);
    }
}

/// What a driver prints: the rendered HTML and the page settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// The complete HTML document to print.
    pub html: String,
    /// HTML repeated at the top of each page. Drivers that can't print headers return
    /// [`PdfError::Unsupported`].
    pub header: Option<String>,
    /// HTML repeated at the bottom of each page. See `header`.
    pub footer: Option<String>,
    /// The file name the document is downloaded, shown, or saved as.
    pub name: String,
    /// The page settings, with the application's default format filled in.
    pub options: PageOptions,
    /// The view that rendered `html`, or `None` for a document built from HTML. Drivers ignore
    /// it, and fakes record it for assertions.
    pub view: Option<String>,
    /// The data the views received, as JSON: `Null` for a document without data.
    pub data: Value,
}

/// A boxed future, for storing drivers as trait objects.
type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A [`Driver`] behind a pointer. `Driver` has an `async fn`, so it isn't object-safe itself.
pub(crate) trait DynDriver: Send + Sync + 'static {
    fn generate<'a>(&'a self, document: &'a Document) -> BoxFuture<'a, Result<Bytes, PdfError>>;

    fn saved(&self, disk: &str, path: &str, document: &Document);
}

impl<D: Driver> DynDriver for D {
    fn generate<'a>(&'a self, document: &'a Document) -> BoxFuture<'a, Result<Bytes, PdfError>> {
        Box::pin(Driver::generate(self, document))
    }

    fn saved(&self, disk: &str, path: &str, document: &Document) {
        Driver::saved(self, disk, path, document);
    }
}

/// The application's own drivers, by name. Register them with
/// [`PdfServiceProvider::driver`](crate::PdfServiceProvider::driver).
#[derive(Default, Clone)]
pub struct PdfDrivers {
    drivers: BTreeMap<String, Arc<dyn DynDriver>>,
}

impl PdfDrivers {
    /// Adds a driver under `name`, replacing a built-in or earlier driver of the same name.
    /// Select it with `PDF_DRIVER` or [`Pdf::driver`](crate::Pdf::driver).
    pub fn add(&mut self, name: impl Into<String>, driver: impl Driver) -> &mut Self {
        self.drivers.insert(name.into(), Arc::new(driver));
        self
    }

    /// The names of the registered drivers, in order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.drivers.keys().map(String::as_str)
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = (&String, &Arc<dyn DynDriver>)> {
        self.drivers.iter()
    }
}

impl fmt::Debug for PdfDrivers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.drivers.keys()).finish()
    }
}
