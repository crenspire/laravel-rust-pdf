//! The real drivers, tested without a browser or a server: Chrome through the process fake, and
//! Gotenberg through the HTTP client fake.

mod common;

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crenspire_pdf::{Format, PaperSize, Pdf, PdfError, Unit, blank_pdf};
use laravel::http::Method;
use laravel::http::client;
use laravel::process::{self, Invocation};
use laravel::testing::prelude::*;

const A4: PaperSize = PaperSize {
    width: 210.0,
    height: 297.0,
};

fn chrome_app() -> Application {
    common::configure()
        .with_envs([
            ("PDF_DRIVER", "chrome"),
            ("PDF_CHROME_PATH", "/opt/chromium/chrome"),
            ("PDF_CHROME_NO_SANDBOX", "true"),
            ("PDF_CHROME_ARGS", "--disable-dev-shm-usage"),
        ])
        .create()
}

/// The value of a `--flag=value` argument.
fn flag(process: &Invocation, prefix: &str) -> Option<String> {
    process
        .arguments()
        .iter()
        .filter_map(|argument| argument.to_str())
        .find_map(|argument| argument.strip_prefix(prefix).map(ToOwned::to_owned))
}

/// Answers a faked Chrome by writing a PDF where `--print-to-pdf` says, and keeps the HTML file
/// Chrome was given.
fn printed(html: Arc<Mutex<String>>) -> impl Fn(&Invocation) -> process::FakeResult + Send + Sync + 'static {
    move |process: &Invocation| {
        let output = flag(process, "--print-to-pdf=");
        let input = process
            .arguments()
            .last()
            .and_then(|argument| argument.to_str())
            .and_then(|argument| url::Url::parse(argument).ok())
            .and_then(|url| url.to_file_path().ok());
        let (Some(output), Some(input)) = (output, input) else {
            return process::result().exit_code(1).error_output("no input or output");
        };
        let Ok(contents) = std::fs::read_to_string(&input) else {
            return process::result().exit_code(1).error_output("the input can't be read");
        };
        *html.lock().unwrap() = contents;
        if let Err(error) = std::fs::write(PathBuf::from(&output), blank_pdf(A4)) {
            return process::result().exit_code(1).error_output(error.to_string());
        }

        process::result().error_output(format!("written to file {output}"))
    }
}

#[laravel::test(app = chrome_app)]
async fn chrome_prints_the_document(_app: Application) -> laravel::Result<()> {
    let html = Arc::new(Mutex::new(String::new()));
    let processes = process::fake()
        .with("/opt/chromium/chrome *", printed(Arc::clone(&html)))
        .prevent_stray_processes();

    let bytes = Pdf::view("fixtures::invoice", common::invoice())
        .format(Format::A4)
        .landscape()
        .margins(10.0, 15.0, 10.0, 15.0, Unit::Millimeters)
        .bytes()
        .await?;

    assert!(bytes.starts_with(b"%PDF-"));
    processes.assert_ran_where(|process| {
        let arguments: Vec<_> = process
            .arguments()
            .iter()
            .filter_map(|argument| argument.to_str())
            .collect();

        process.program() == "/opt/chromium/chrome"
            && arguments.contains(&"--headless")
            && arguments.contains(&"--no-pdf-header-footer")
            && arguments.contains(&"--no-sandbox")
            && arguments.contains(&"--disable-dev-shm-usage")
            && arguments.last().is_some_and(|input| input.starts_with("file://"))
    });
    let html = html.lock().unwrap().clone();
    assert!(
        html.contains("@page { size: 297mm 210mm; margin: 10mm 15mm 10mm 15mm; }"),
        "the page style is missing from the HTML Chrome printed:\n{html}"
    );
    assert!(
        html.starts_with("<!DOCTYPE html><html><head><style>"),
        "the page style isn't at the start of <head>:\n{html}"
    );
    assert!(
        html.contains("Invoice INV-7"),
        "the view isn't in the HTML Chrome printed:\n{html}"
    );

    Ok(())
}

#[laravel::test(app = chrome_app)]
async fn chrome_failures_are_reported(_app: Application) {
    let _processes = process::fake().with(
        "/opt/chromium/chrome *",
        process::result().exit_code(1).error_output("crashed"),
    );

    let error = Pdf::html("<p>x</p>").bytes().await.unwrap_err();

    assert!(matches!(error, PdfError::ChromeFailed(_)), "{error}");
}

#[laravel::test(app = chrome_app)]
async fn a_missing_chrome_is_reported_when_printing(_app: Application) {
    let _processes = process::fake().with(
        "/opt/chromium/chrome *",
        process::result().failed_to_start(io::ErrorKind::NotFound),
    );

    let error = Pdf::html("<p>x</p>").bytes().await.unwrap_err();

    assert!(
        matches!(error, PdfError::ChromeNotFound { tried: Some(ref path) } if path.as_os_str() == "/opt/chromium/chrome"),
        "{error}"
    );
    assert!(error.to_string().contains("PDF_CHROME_PATH"));
}

#[laravel::test(app = chrome_app)]
async fn chrome_cant_print_headers(_app: Application) {
    let processes = process::fake();

    let error = Pdf::html("<p>x</p>").header("<p>Header</p>").bytes().await.unwrap_err();

    assert!(
        matches!(error, PdfError::Unsupported { driver: "chrome", .. }),
        "{error}"
    );
    processes.assert_nothing_ran();
}

fn gotenberg_app() -> Application {
    common::configure()
        .with_envs([
            ("PDF_DRIVER", "gotenberg"),
            ("PDF_GOTENBERG_URL", "http://gotenberg:3000/"),
            ("PDF_GOTENBERG_USERNAME", "pdf"),
            ("PDF_GOTENBERG_PASSWORD", "secret"),
        ])
        .create()
}

fn about(value: &serde_json::Value, expected: f64) -> bool {
    value
        .as_str()
        .and_then(|text| text.parse::<f64>().ok())
        .is_some_and(|inches| (inches - expected).abs() < 0.001)
}

#[laravel::test(app = gotenberg_app)]
async fn gotenberg_prints_the_document(_app: Application) -> laravel::Result<()> {
    let blank = blank_pdf(A4);
    let http = client::fake()
        .with(
            "gotenberg:3000/forms/chromium/convert/html",
            client::response()
                .status(200)
                .header("content-type", "application/pdf")
                .body(blank.clone()),
        )
        .prevent_stray_requests();

    let bytes = Pdf::view("fixtures::invoice", common::invoice())
        .format(Format::A4)
        .landscape()
        .margins(1.0, 0.5, 1.0, 0.5, Unit::Inches)
        .header("<p>Header</p>")
        .footer_view("fixtures::footer")
        .bytes()
        .await?;

    assert_eq!(bytes, blank);
    http.assert_sent_count(1);
    http.assert_sent(|request| {
        let data = request.data();

        request.method() == Method::POST
            && request.url() == "http://gotenberg:3000/forms/chromium/convert/html"
            && request
                .header("authorization")
                .is_some_and(|value| value.starts_with("Basic "))
            && request.has_file("files", "index.html")
            && request.has_file("files", "header.html")
            && request.has_file("files", "footer.html")
            && about(&data["paperWidth"], 8.2677)
            && about(&data["paperHeight"], 11.6929)
            && data["landscape"] == "true"
            && data["printBackground"] == "true"
            && about(&data["marginTop"], 1.0)
            && about(&data["marginRight"], 0.5)
            && about(&data["marginBottom"], 1.0)
            && about(&data["marginLeft"], 0.5)
    });
    http.assert_sent(|request| {
        let files = request.files();

        files.len() == 3
            && files.iter().all(|file| {
                let contents = String::from_utf8_lossy(file.contents());
                match file.file_name() {
                    "index.html" => file.content_type() == "text/html" && contents.contains("Invoice INV-7"),
                    "footer.html" => {
                        contents.contains(r#"INV-7 page <span class="pageNumber"></span>"#)
                            && contents.contains("<html>")
                    }
                    _ => true,
                }
            })
    });

    Ok(())
}

#[laravel::test(app = gotenberg_app)]
async fn gotenberg_errors_are_reported(_app: Application) {
    let _http = client::fake().with(
        "gotenberg:3000/*",
        client::response().status(400).body("Bad Request: invalid paper size"),
    );

    let error = Pdf::html("<p>x</p>").bytes().await.unwrap_err();

    assert!(matches!(error, PdfError::GotenbergFailed(_)), "{error}");
    assert!(error.to_string().contains("gotenberg couldn't print"));
}

#[laravel::test(app = gotenberg_app)]
async fn gotenberg_connection_failures_are_reported(_app: Application) {
    let _http = client::fake().with("gotenberg:3000/*", client::failed_connection());

    let error = Pdf::html("<p>x</p>").bytes().await.unwrap_err();

    assert!(matches!(error, PdfError::GotenbergUnreachable(_)), "{error}");
    assert!(error.to_string().contains("couldn't be reached"));
}
