//! A small application that installs the package, with views and routes that use it.

#![allow(dead_code)]

use crenspire_pdf::{Format, Pdf, PdfError, PdfServiceProvider};
use laravel::foundation::ApplicationBuilder;
use laravel::http::Download;
use laravel::testing::prelude::*;
use laravel::view::{ViewData, data};

pub fn configure() -> ApplicationBuilder {
    configure_with(PdfServiceProvider::new())
}

/// The test application, installing the package with `provider`.
pub fn configure_with(provider: PdfServiceProvider) -> ApplicationBuilder {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        // Settings from the developer's shell mustn't change what the tests see...
        .with_envs([
            ("FILESYSTEM_DISK", "local"),
            ("PDF_DRIVER", "chrome"),
            ("PDF_FORMAT", "A4"),
            ("PDF_TIMEOUT", "60s"),
            ("PDF_CHROME_PATH", ""),
            ("PDF_CHROME_ARGS", ""),
            ("PDF_CHROME_NO_SANDBOX", "false"),
            ("PDF_GOTENBERG_URL", ""),
            ("PDF_GOTENBERG_USERNAME", ""),
            ("PDF_GOTENBERG_PASSWORD", ""),
        ])
        .with_providers(|providers| {
            providers.add(provider);
        })
        .with_views(|views, _| {
            // `fixtures::invoice` stands in for an application view, and `billing::invoice` for a
            // package's view...
            views.namespace("fixtures", "tests/views");
            views.namespace("billing", "tests/views/billing");
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/invoice/download", download);
                route.get("/invoice/inline", inline);
                route.get("/invoice/save", save);
                route.get("/invoice/queue", queue);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}

/// The data the test views render.
pub fn invoice() -> ViewData {
    data! { number => "INV-7", total => "$42.00" }
}

pub async fn download() -> Result<Download, PdfError> {
    Pdf::view("fixtures::invoice", invoice())
        .download("invoice-7.pdf")
        .await
}

pub async fn inline() -> Result<Download, PdfError> {
    Pdf::view("fixtures::invoice", invoice()).inline("invoice-7.pdf").await
}

pub async fn save() -> Result<&'static str, PdfError> {
    Pdf::view("fixtures::invoice", invoice()).save("invoices/7.pdf").await?;

    Ok("saved")
}

pub async fn queue() -> Result<&'static str, PdfError> {
    Pdf::view("fixtures::invoice", invoice())
        .format(Format::Letter)
        .disk("local")
        .queue("invoices/7.pdf")
        .await?;

    Ok("queued")
}
