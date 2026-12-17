//! Generate PDFs from views in a [Laravel Rust](https://laravel.com/rust) application.
//!
//! Render a view (or a string of HTML) and print it with a driver: a headless Chrome on the same
//! machine, a [Gotenberg](https://gotenberg.dev) server, or a fake for tests.
//!
//! ```no_run
//! use crenspire_pdf::{Format, Pdf, PdfError};
//! use laravel::http::Download;
//! use laravel::prelude::*;
//!
//! pub async fn show(Params(id): Params<u64>) -> Result<Download, PdfError> {
//!     Pdf::view("invoices.show", data! { id, total => "$42.00" })
//!         .format(Format::A4)
//!         .landscape()
//!         .download(format!("invoice-{id}.pdf"))
//!         .await
//! }
//! ```
//!
//! Install it by registering the [`PdfServiceProvider`] in `src/app.rs`:
//!
//! ```no_run
//! use laravel::Application;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(crenspire_pdf::PdfServiceProvider::new());
//! });
//! ```
//!
//! # Configuration
//!
//! [`PdfConfig`] reads these variables:
//!
//! | Variable | Default | Meaning |
//! | --- | --- | --- |
//! | `PDF_DRIVER` | `chrome` | `chrome`, `gotenberg`, `fake`, or a driver of the application's own |
//! | `PDF_FORMAT` | `A4` | The paper format of documents that don't choose one |
//! | `PDF_TIMEOUT` | `60s` | How long printing one document may take |
//! | `PDF_CHROME_PATH` | found automatically | The Chrome or Chromium binary |
//! | `PDF_CHROME_ARGS` | none | Extra Chrome flags, separated by commas |
//! | `PDF_CHROME_NO_SANDBOX` | `false` | Run Chrome with `--no-sandbox` |
//! | `PDF_GOTENBERG_URL` | none | The Gotenberg server, such as `http://gotenberg:3000` |
//! | `PDF_GOTENBERG_USERNAME`, `PDF_GOTENBERG_PASSWORD` | none | Gotenberg's basic auth |
//!
//! The application doesn't start when `PDF_DRIVER` names no driver, `PDF_FORMAT` or
//! `PDF_TIMEOUT` is invalid, or the `gotenberg` driver has no valid `PDF_GOTENBERG_URL`. A
//! missing Chrome binary doesn't stop it: printing then fails with
//! [`PdfError::ChromeNotFound`].
//!
//! This crate targets Laravel Rust 0.4, which is in beta, and may need changes when the framework
//! releases breaking changes.

#![deny(missing_docs)]

mod builder;
mod commands;
mod config;
mod driver;
mod drivers;
mod error;
mod html;
mod job;
mod manager;
mod options;
mod testing;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;

pub use crate::builder::{DEFAULT_NAME, Part, Pdf, Spec};
pub use crate::config::PdfConfig;
pub use crate::driver::{Document, Driver, PdfDrivers};
pub use crate::drivers::{ChromeDriver, FakeDriver, GotenbergDriver, Saved, blank_pdf, find_chrome};
pub use crate::error::PdfError;
pub use crate::job::GeneratePdf;
pub use crate::manager::PdfManager;
pub use crate::options::{Format, Margins, PageOptions, PaperSize, Unit, UnknownFormat};
pub use crate::testing::{PdfFake, fake};

/// Registers the package: its settings, the [`PdfManager`] service, the `pdf:check` command, and
/// the [`GeneratePdf`] job. Add the application's own [`Driver`]s with
/// [`driver`](Self::driver):
///
/// ```no_run
/// use crenspire_pdf::{Document, Driver, PdfError, PdfServiceProvider};
/// use laravel::Application;
/// use laravel::storage::Bytes;
///
/// struct Wkhtmltopdf;
///
/// impl Driver for Wkhtmltopdf {
///     async fn generate(&self, document: &Document) -> Result<Bytes, PdfError> {
///         // Run wkhtmltopdf...
///         # let _ = document;
///         # Ok(Bytes::new())
///     }
/// }
///
/// Application::configure().with_providers(|providers| {
///     providers.add(PdfServiceProvider::new().driver("wkhtmltopdf", Wkhtmltopdf));
/// });
/// ```
#[derive(Debug, Clone, Default)]
pub struct PdfServiceProvider {
    drivers: PdfDrivers,
}

impl PdfServiceProvider {
    /// A provider with only the built-in drivers.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a driver under `name`, replacing a built-in or earlier driver of the same name.
    /// Select it with `PDF_DRIVER` or [`Pdf::driver`].
    #[must_use]
    pub fn driver(mut self, name: impl Into<String>, driver: impl Driver) -> Self {
        self.drivers.add(name, driver);
        self
    }
}

impl ServiceProvider for PdfServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.instance(self.drivers.clone());

        app.singleton(async |app| {
            let config = app.config().section::<PdfConfig>().clone();
            let drivers = app.resolve::<PdfDrivers>().await?;

            Ok::<_, laravel::Error>(PdfManager::new(config, &drivers))
        });

        // The `pdf:check` command...
        app.discover(env!("CARGO_CRATE_NAME"));
    }

    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let manager = app.resolve::<PdfManager>().await?;

        manager.check().map_err(|message| laravel::abort_with(500, message))
    }
}
