//! The [`Pdf`] builder.

use std::sync::Arc;

use laravel::http::Download;
use laravel::queue::JobId;
use laravel::storage::Bytes;
use laravel::view::{IntoViewData, view};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::driver::{Document, DynDriver};
use crate::error::PdfError;
use crate::html::disposition;
use crate::job::GeneratePdf;
use crate::manager;
use crate::options::{Format, Margins, PageOptions, PaperSize, Unit};

/// The file name of a document that doesn't get one from [`Pdf::download`], [`Pdf::inline`], or
/// [`Pdf::save`].
pub const DEFAULT_NAME: &str = "document.pdf";

/// What a document's header or footer is made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// HTML as written.
    Html(String),
    /// A view, rendered with the document's data.
    View(String),
}

/// What a document is made of and how it's printed, without the rendered HTML. A [`Pdf`] holds
/// one, and [`GeneratePdf`] carries one through the queue.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Spec {
    /// The view to render, such as `invoices.show` or `billing::invoice`. `html` is used when
    /// it's `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// The data passed to the view and to header and footer views, as JSON.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub data: Value,
    /// The document's markup, for a document without a view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    /// HTML or a view repeated at the top of each page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<Part>,
    /// HTML or a view repeated at the bottom of each page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<Part>,
    /// The driver that prints the document, or `None` for `PDF_DRIVER`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver: Option<String>,
    /// The page settings.
    #[serde(default)]
    pub options: PageOptions,
}

/// Builds a PDF document from a view or HTML.
///
/// Start one with [`Pdf::view`] or [`Pdf::html`], chain page settings, then finish it with
/// [`download`](Self::download), [`inline`](Self::inline), [`save`](Self::save),
/// [`bytes`](Self::bytes), or [`queue`](Self::queue):
///
/// ```no_run
/// use crenspire_pdf::{Format, Pdf, PdfError, Unit};
/// use laravel::http::Download;
/// use laravel::prelude::*;
///
/// pub async fn download(Params(id): Params<u64>) -> Result<Download, PdfError> {
///     Pdf::view("invoices.show", data! { id })
///         .format(Format::A4)
///         .margins(20.0, 15.0, 20.0, 15.0, Unit::Millimeters)
///         .download(format!("invoice-{id}.pdf"))
///         .await
/// }
/// ```
///
/// An invalid setting, such as a negative margin, is returned as an error when the document is
/// finished.
#[must_use = "a PDF does nothing until it's finished with `download`, `inline`, `save`, `bytes`, or `queue`"]
#[derive(Debug)]
pub struct Pdf {
    spec: Spec,
    disk: Option<String>,
    error: Option<PdfError>,
}

impl Pdf {
    /// Starts a document rendered from the view named `name` with `data`, which is anything a
    /// view accepts: the data that [`data!`](laravel::view::data) builds, a struct that derives
    /// `Serialize`, or `()`. A package's views work too, as in `billing::invoice`.
    ///
    /// Views render without a request when the document is generated in a job or a command, so
    /// give documents a layout of their own that doesn't read the request.
    pub fn view(name: impl Into<String>, data: impl IntoViewData) -> Self {
        let mut pdf = Self::from_spec(Spec {
            view: Some(name.into()),
            ..Spec::default()
        });
        match serde_json::to_value(data.into_view_data()) {
            Ok(data) => pdf.spec.data = data,
            Err(error) => pdf.fail(PdfError::Data(error.to_string())),
        }

        pdf
    }

    /// Starts a document from a complete HTML document.
    pub fn html(html: impl Into<String>) -> Self {
        Self::from_spec(Spec {
            html: Some(html.into()),
            ..Spec::default()
        })
    }

    /// Starts a document from `spec`, such as one a job carried.
    pub fn from_spec(spec: Spec) -> Self {
        Self {
            spec,
            disk: None,
            error: None,
        }
    }

    /// What the builder describes.
    #[must_use]
    pub const fn spec(&self) -> &Spec {
        &self.spec
    }

    /// Sets the paper format, replacing a custom paper size.
    pub fn format(mut self, format: Format) -> Self {
        self.spec.options.format = Some(format);
        self.spec.options.size = None;
        self
    }

    /// Sets a custom paper size in `unit`, which replaces the format.
    pub fn paper_size(mut self, width: f64, height: f64, unit: Unit) -> Self {
        let size = PaperSize {
            width: unit.to_millimeters(width),
            height: unit.to_millimeters(height),
        };
        if !(size.width.is_finite() && size.height.is_finite() && size.width > 0.0 && size.height > 0.0) {
            self.fail(PdfError::InvalidSetting(
                "the paper size must be larger than zero".to_owned(),
            ));
        }
        self.spec.options.size = Some(size);
        self
    }

    /// Turns the paper sideways.
    pub fn landscape(mut self) -> Self {
        self.spec.options.landscape = true;
        self
    }

    /// Keeps the paper upright, which is the default.
    pub fn portrait(mut self) -> Self {
        self.spec.options.landscape = false;
        self
    }

    /// Sets the page margins in `unit`, in CSS order: top, right, bottom, left.
    pub fn margins(mut self, top: f64, right: f64, bottom: f64, left: f64, unit: Unit) -> Self {
        let margins = Margins {
            top: unit.to_millimeters(top),
            right: unit.to_millimeters(right),
            bottom: unit.to_millimeters(bottom),
            left: unit.to_millimeters(left),
        };
        if [margins.top, margins.right, margins.bottom, margins.left]
            .iter()
            .any(|margin| !margin.is_finite() || *margin < 0.0)
        {
            self.fail(PdfError::InvalidSetting("margins can't be negative".to_owned()));
        }
        self.spec.options.margins = Some(margins);
        self
    }

    /// Lets an `@page { size: .. }` rule in the document's CSS decide the paper size.
    pub fn prefer_css_page_size(mut self) -> Self {
        self.spec.options.prefer_css_page_size = true;
        self
    }

    /// Sets HTML printed at the top of each page. Chromium fills in elements with the classes
    /// `pageNumber`, `totalPages`, `date`, `title`, and `url`. The `gotenberg` driver prints
    /// headers; the `chrome` driver can't.
    pub fn header(mut self, html: impl Into<String>) -> Self {
        self.spec.header = Some(Part::Html(html.into()));
        self
    }

    /// Renders the view named `name` with the document's data for the header. See
    /// [`header`](Self::header).
    pub fn header_view(mut self, name: impl Into<String>) -> Self {
        self.spec.header = Some(Part::View(name.into()));
        self
    }

    /// Sets HTML printed at the bottom of each page. See [`header`](Self::header).
    pub fn footer(mut self, html: impl Into<String>) -> Self {
        self.spec.footer = Some(Part::Html(html.into()));
        self
    }

    /// Renders the view named `name` with the document's data for the footer. See
    /// [`header`](Self::header).
    pub fn footer_view(mut self, name: impl Into<String>) -> Self {
        self.spec.footer = Some(Part::View(name.into()));
        self
    }

    /// Prints this document with the driver named `name` instead of `PDF_DRIVER`.
    pub fn driver(mut self, name: impl Into<String>) -> Self {
        self.spec.driver = Some(name.into());
        self
    }

    /// Saves the document to the storage disk named `name`, rather than the default disk, when
    /// it's [saved](Self::save) or [queued](Self::queue).
    pub fn disk(mut self, name: impl Into<String>) -> Self {
        self.disk = Some(name.into());
        self
    }

    /// Keeps the first invalid setting, for the document to return.
    fn fail(&mut self, error: PdfError) {
        self.error.get_or_insert(error);
    }

    /// Renders the views and returns what the driver would print, without printing it.
    ///
    /// # Errors
    ///
    /// Fails when a setting is invalid, a view can't be rendered, or the document is empty.
    ///
    /// # Panics
    ///
    /// Panics outside the application, as resolving any service does.
    pub async fn document(self) -> Result<Document, PdfError> {
        let manager = manager::resolve().await?;

        self.render(manager.config().format, DEFAULT_NAME.to_owned())
    }

    /// Generates the document and returns the PDF, such as to attach it to an email.
    ///
    /// # Errors
    ///
    /// Fails when the document can't be rendered, or the driver can't print it.
    ///
    /// # Panics
    ///
    /// Panics outside the application.
    pub async fn bytes(self) -> Result<Bytes, PdfError> {
        let (_, _, bytes) = self.generate(DEFAULT_NAME.to_owned()).await?;

        Ok(bytes)
    }

    /// Generates the document and returns a response that the browser saves as a file named
    /// `name`:
    ///
    /// ```no_run
    /// # use crenspire_pdf::{Pdf, PdfError};
    /// # use laravel::http::Download;
    /// # use laravel::prelude::*;
    /// pub async fn download() -> Result<Download, PdfError> {
    ///     Pdf::view("reports.annual", ()).download("report.pdf").await
    /// }
    /// ```
    ///
    /// A handler may return the result as it is: an error renders as the application renders
    /// any failure.
    ///
    /// # Errors
    ///
    /// Fails when the document can't be rendered, or the driver can't print it.
    ///
    /// # Panics
    ///
    /// Panics outside the application.
    pub async fn download(self, name: impl Into<String>) -> Result<Download, PdfError> {
        let (_, document, bytes) = self.generate(name.into()).await?;

        Ok(Download::new(document.name, bytes).content_type("application/pdf"))
    }

    /// Generates the document and returns a response that the browser shows in its PDF viewer,
    /// under the file name `name`. See [`download`](Self::download).
    ///
    /// # Errors
    ///
    /// Fails when the document can't be rendered, or the driver can't print it.
    ///
    /// # Panics
    ///
    /// Panics outside the application.
    pub async fn inline(self, name: impl Into<String>) -> Result<Download, PdfError> {
        let (_, document, bytes) = self.generate(name.into()).await?;
        let inline = disposition("inline", &document.name);

        Ok(Download::new(document.name, bytes)
            .content_type("application/pdf")
            .with_header("content-disposition", inline))
    }

    /// Generates the document and writes it to `path` on the default disk, or on the disk that
    /// [`disk`](Self::disk) chose:
    ///
    /// ```no_run
    /// # use crenspire_pdf::{Pdf, PdfError};
    /// # async fn example() -> Result<(), PdfError> {
    /// Pdf::view("invoices.show", ()).disk("s3").save("invoices/42.pdf").await?;
    /// # Ok(()) }
    /// ```
    ///
    /// # Errors
    ///
    /// Fails when the document can't be generated, or the disk can't be written.
    ///
    /// # Panics
    ///
    /// Panics outside the application.
    pub async fn save(self, path: &str) -> Result<(), PdfError> {
        let disk = match &self.disk {
            Some(disk) => disk.clone(),
            None => laravel::config().filesystems.default.clone(),
        };
        let name = path
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(DEFAULT_NAME);
        let (driver, document, bytes) = self.generate(name.to_owned()).await?;

        let storage_error = |error| PdfError::Storage {
            disk: disk.clone(),
            path: path.to_owned(),
            error,
        };
        laravel::storage::disk(&disk)
            .map_err(storage_error)?
            .put(path, bytes)
            .await
            .map_err(storage_error)?;
        driver.saved(&disk, path, &document);

        Ok(())
    }

    /// Returns a queued job that generates the document and saves it to `path`, for dispatching
    /// with options of your own:
    ///
    /// ```no_run
    /// # use crenspire_pdf::{Pdf, PdfError};
    /// # async fn example() -> laravel::Result<()> {
    /// Pdf::view("reports.monthly", ())
    ///     .disk("s3")
    ///     .job("reports/2026-11.pdf")?
    ///     .dispatch()
    ///     .on_queue("pdfs")
    ///     .await?;
    /// # Ok(()) }
    /// ```
    ///
    /// The job stores the view's data as JSON, so pass data the view reads by name.
    ///
    /// # Errors
    ///
    /// Fails when a setting is invalid.
    pub fn job(self, path: impl Into<String>) -> Result<GeneratePdf, PdfError> {
        if let Some(error) = self.error {
            return Err(error);
        }

        Ok(GeneratePdf {
            spec: self.spec,
            disk: self.disk,
            path: path.into(),
        })
    }

    /// Dispatches a [`GeneratePdf`] job that generates the document and saves it to `path`, so a
    /// request doesn't wait for printing. See [`job`](Self::job).
    ///
    /// # Errors
    ///
    /// Fails when a setting is invalid, or the job can't be dispatched.
    ///
    /// # Panics
    ///
    /// Panics outside the application.
    pub async fn queue(self, path: impl Into<String>) -> Result<JobId, PdfError> {
        self.job(path)?.dispatch().await.map_err(PdfError::Queue)
    }

    /// Renders the document and prints it with its driver.
    async fn generate(self, name: String) -> Result<(Arc<dyn DynDriver>, Document, Bytes), PdfError> {
        let manager = manager::resolve().await?;
        let driver = manager.driver(self.spec.driver.as_deref())?;
        let document = self.render(manager.config().format, name)?;
        let bytes = driver.generate(&document).await?;

        Ok((driver, document, bytes))
    }

    /// Renders the views into the document the driver prints.
    fn render(self, default_format: Format, name: String) -> Result<Document, PdfError> {
        if let Some(error) = self.error {
            return Err(error);
        }
        let Spec {
            view,
            data,
            html,
            header,
            footer,
            driver: _,
            mut options,
        } = self.spec;

        let html = match &view {
            Some(name) => render_view(name, &data)?,
            None => html.unwrap_or_default(),
        };
        if html.trim().is_empty() {
            return Err(PdfError::EmptyDocument);
        }
        let header = header.map(|part| render_part(part, &data)).transpose()?;
        let footer = footer.map(|part| render_part(part, &data)).transpose()?;
        if options.format.is_none() && options.size.is_none() {
            options.format = Some(default_format);
        }

        Ok(Document {
            html,
            header,
            footer,
            name,
            options,
            view,
            data,
        })
    }
}

/// Renders a header or footer.
fn render_part(part: Part, data: &Value) -> Result<String, PdfError> {
    match part {
        Part::Html(html) => Ok(html),
        Part::View(name) => render_view(&name, data),
    }
}

/// Renders the view named `name` with `data`.
fn render_view(name: &str, data: &Value) -> Result<String, PdfError> {
    view(name, data)
        .render()
        .map(laravel::view::Html::into_string)
        .map_err(|error| PdfError::View {
            name: name.to_owned(),
            error,
        })
}
