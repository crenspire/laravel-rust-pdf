mod common;

use std::sync::{Arc, Mutex};

use crenspire_pdf::{Document, Driver, Format, GeneratePdf, Pdf, PdfError, PdfServiceProvider, Unit};
use laravel::queue;
use laravel::storage::{self, Bytes};
use laravel::testing::prelude::*;
use laravel::view::data;

#[laravel::test(app = common::create)]
async fn a_document_downloads_as_a_pdf(app: Application) {
    let pdfs = crenspire_pdf::fake().await;

    let response = app.get("/invoice/download").await;
    response
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_download("invoice-7.pdf");

    assert!(response.text().starts_with("%PDF-"));
    pdfs.assert_generated_count(1)
        .assert_view_is("fixtures::invoice")
        .assert_see("Invoice INV-7")
        .assert_generated_where(|document| {
            document.name == "invoice-7.pdf"
                && document.options.format == Some(Format::A4)
                && !document.options.landscape
        });
}

#[laravel::test(app = common::create)]
async fn a_document_shows_inline(app: Application) {
    let _pdfs = crenspire_pdf::fake().await;

    app.get("/invoice/inline")
        .await
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_header_contains("content-disposition", "inline")
        .assert_header_contains("content-disposition", "invoice-7.pdf");
}

#[laravel::test(app = common::create)]
async fn page_settings_reach_the_driver(_app: Application) -> laravel::Result<()> {
    let pdfs = crenspire_pdf::fake().await;

    Pdf::view("fixtures::invoice", common::invoice())
        .format(Format::Letter)
        .landscape()
        .margins(1.0, 2.0, 1.0, 2.0, Unit::Centimeters)
        .header("<p>Header</p>")
        .footer_view("fixtures::footer")
        .bytes()
        .await?;

    pdfs.assert_generated_where(|document| {
        let size = document.options.paper_size();
        let margins = document.options.margins.unwrap_or_default();

        document.options.landscape
            && size.width == 279.4
            && size.height == 215.9
            && margins.top == 10.0
            && margins.right == 20.0
            && margins.bottom == 10.0
            && margins.left == 20.0
            && document.header.as_deref() == Some("<p>Header</p>")
            && document
                .footer
                .as_deref()
                .is_some_and(|footer| footer.contains(r#"INV-7 page <span class="pageNumber"></span>"#))
    });

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_custom_paper_size(_app: Application) -> laravel::Result<()> {
    let pdfs = crenspire_pdf::fake().await;

    let bytes = Pdf::html("<p>Label</p>")
        .paper_size(4.0, 6.0, Unit::Inches)
        .bytes()
        .await?;

    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("/MediaBox [0 0 288.00 432.00]"),
        "the fake PDF isn't 4x6in: {text}"
    );
    pdfs.assert_generated_where(|document| {
        document
            .options
            .size
            .is_some_and(|size| (size.width - 101.6).abs() < 1e-9 && (size.height - 152.4).abs() < 1e-9)
    });

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_package_view_renders(_app: Application) -> laravel::Result<()> {
    let pdfs = crenspire_pdf::fake().await;

    Pdf::view("billing::invoice", common::invoice()).bytes().await?;

    pdfs.assert_view_is("billing::invoice").assert_see("Billing INV-7");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_missing_view_fails(_app: Application) {
    let pdfs = crenspire_pdf::fake().await;

    let error = Pdf::view("fixtures::missing", ()).bytes().await.unwrap_err();

    assert!(
        matches!(error, PdfError::View { ref name, .. } if name == "fixtures::missing"),
        "{error}"
    );
    pdfs.assert_nothing_generated();
}

#[laravel::test(app = common::create)]
async fn invalid_settings_fail(_app: Application) {
    let pdfs = crenspire_pdf::fake().await;

    let negative = Pdf::html("<p>x</p>")
        .margins(-1.0, 0.0, 0.0, 0.0, Unit::Millimeters)
        .bytes()
        .await;
    assert!(matches!(negative, Err(PdfError::InvalidSetting(_))));

    let empty = Pdf::html("").bytes().await;
    assert!(matches!(empty, Err(PdfError::EmptyDocument)));

    let flat = Pdf::html("<p>x</p>").paper_size(0.0, 6.0, Unit::Inches).bytes().await;
    assert!(matches!(flat, Err(PdfError::InvalidSetting(_))));

    let unknown = Pdf::html("<p>x</p>").driver("printer").job("x.pdf").map(|_| ());
    assert!(
        unknown.is_ok(),
        "the driver is checked when the job runs, not when it's built"
    );

    pdfs.assert_nothing_generated();
}

#[laravel::test(app = common::create)]
async fn an_unknown_driver_fails_when_printing(_app: Application) {
    let error = Pdf::html("<p>x</p>").driver("printer").bytes().await.unwrap_err();

    assert!(
        matches!(error, PdfError::UnknownDriver(ref name) if name == "printer"),
        "{error}"
    );
}

#[laravel::test(app = common::create)]
async fn a_document_saves_to_a_disk(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let pdfs = crenspire_pdf::fake().await;

    app.get("/invoice/save").await.assert_ok();

    disk.assert_exists("invoices/7.pdf").await;
    pdfs.assert_saved_where("local", "invoices/7.pdf", |document| {
        document.view.as_deref() == Some("fixtures::invoice") && document.name == "7.pdf"
    })
    .assert_not_saved("public", "invoices/7.pdf");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn a_failed_print_responds_with_an_error(app: Application) {
    let _pdfs = crenspire_pdf::fake()
        .await
        .fail_with(laravel::Error::msg("the printer is on fire"));

    app.get("/invoice/download").await.assert_internal_server_error();
}

#[laravel::test(app = common::create)]
async fn a_document_can_be_queued(app: Application) {
    let queue = queue::fake();

    app.get("/invoice/queue").await.assert_ok();

    queue.assert_pushed_where::<GeneratePdf>(|job| {
        job.disk.as_deref() == Some("local")
            && job.path == "invoices/7.pdf"
            && job.spec.view.as_deref() == Some("fixtures::invoice")
            && job.spec.options.format == Some(Format::Letter)
            && job.spec.data["number"] == "INV-7"
    });
}

#[laravel::test(app = common::create)]
async fn the_job_saves_the_document(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let pdfs = crenspire_pdf::fake().await;

    let job = Pdf::view("fixtures::invoice", data! { number => "INV-8", total => "$1" })
        .disk("local")
        .job("invoices/8.pdf")?;
    app.job(job).await.assert_succeeded();

    disk.assert_exists("invoices/8.pdf").await;
    pdfs.assert_see("Invoice INV-8").assert_saved("local", "invoices/8.pdf");

    Ok(())
}

#[laravel::test(app = common::create)]
async fn dropping_the_fake_restores_the_drivers(_app: Application) {
    {
        let pdfs = crenspire_pdf::fake().await;
        Pdf::html("<p>x</p>")
            .header("<p>Header</p>")
            .bytes()
            .await
            .expect("the fake prints headers");
        pdfs.assert_generated_count(1);
    }

    // Without the fake, the configured chrome driver refuses the header before it runs anything...
    let error = Pdf::html("<p>x</p>").header("<p>Header</p>").bytes().await.unwrap_err();

    assert!(
        matches!(error, PdfError::Unsupported { driver: "chrome", .. }),
        "{error}"
    );
}

fn with_fake_driver() -> Application {
    common::configure()
        .with_envs([("PDF_DRIVER", "fake"), ("PDF_FORMAT", "A5")])
        .create()
}

#[laravel::test(app = with_fake_driver)]
async fn the_fake_driver_can_be_chosen(_app: Application) -> laravel::Result<()> {
    let bytes = Pdf::html("<p>x</p>").bytes().await?;

    assert!(bytes.starts_with(b"%PDF-1.4"));
    // A5 is 148 x 210 mm, so 419.53 x 595.28 points...
    assert!(String::from_utf8_lossy(&bytes).contains("/MediaBox [0 0 419.53 595.28]"));

    Ok(())
}

#[laravel::test(app = with_fake_driver)]
async fn the_check_command_prints_a_sample(app: Application) {
    app.command("pdf:check")
        .await
        .assert_successful()
        .assert_error_output_contains("Printed a");
}

/// A driver of the application's own, which records the HTML it was given.
#[derive(Clone, Default)]
struct Recorder {
    printed: Arc<Mutex<Vec<String>>>,
}

impl Driver for Recorder {
    async fn generate(&self, document: &Document) -> Result<Bytes, PdfError> {
        self.printed.lock().unwrap().push(document.html.clone());

        Ok(crenspire_pdf::blank_pdf(document.options.paper_size()))
    }
}

#[laravel::test]
async fn an_application_driver_can_be_added() {
    let recorder = Recorder::default();
    let registered = recorder.clone();
    let app = common::configure_with(PdfServiceProvider::new().driver("recorder", registered))
        .with_env("PDF_DRIVER", "recorder")
        .create();
    app.boot().await.expect("the application boots with its own driver");

    app.scope(async || {
        Pdf::html("<p>Hello</p>").bytes().await.expect("the recorder prints");
    })
    .await;

    assert_eq!(*recorder.printed.lock().unwrap(), ["<p>Hello</p>"]);
}
