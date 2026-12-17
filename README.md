# PDF

<!-- crenspire:header -->
![Laravel Rust 0.4](https://img.shields.io/badge/Laravel%20Rust-0.4-ff2d20) ![Rust 1.99+](https://img.shields.io/badge/rust-1.99%2B-dea584) [![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

Also available for Laravel Go: [crenspire/laravel-go-pdf](https://github.com/crenspire/laravel-go-pdf).

<!-- crenspire:docs -->
**Documentation:** [crenspire.github.io/laravel-rust-pdf](https://crenspire.github.io/laravel-rust-pdf/)

Generate PDFs from your views in [Laravel Rust](https://laravel.com/rust), in the spirit of `spatie/laravel-pdf` and `barryvdh/laravel-dompdf`. You write the document as an ordinary view, and a driver prints it with Chromium: either a headless Chrome on the same machine or a [Gotenberg](https://gotenberg.dev) server.

> [!NOTE]
> Laravel Rust is in beta. This crate targets `laravel-rust` 0.4 and may need changes when the framework releases breaking changes. It's the Rust counterpart of the [`crenspire/pdf`](https://github.com/crenspire/laravel-go-pdf) Go package, and reads the same environment variables.

- [Installation](#installation)
- [Configuration](#configuration)
- [Drivers](#drivers)
- [Creating PDFs](#creating-pdfs)
    - [Page settings](#page-settings)
    - [Headers and footers](#headers-and-footers)
- [Responding with a PDF](#responding-with-a-pdf)
- [Saving to storage](#saving-to-storage)
- [Queueing generation](#queueing-generation)
- [Deployment](#deployment)
- [Writing a driver](#writing-a-driver)
- [Testing](#testing)
- [Roadmap](#roadmap)

## Installation

```shell
cargo add crenspire-pdf
```

Until the crate is published on crates.io, add it from GitHub instead:

```shell
cargo add crenspire-pdf --git https://github.com/crenspire/laravel-rust-pdf
```

Register the service provider in `src/app.rs`:

```rust
use laravel::Application;

Application::configure()
    .with_providers(|providers| {
        providers.add(crenspire_pdf::PdfServiceProvider::new());
    })
```

The crate enables no `laravel-rust` features of its own: your application provides the view engine (`minijinja`, on by default), the queue connection, and the storage disks.

## Configuration

| Variable | Default | Meaning |
| --- | --- | --- |
| `PDF_DRIVER` | `chrome` | `chrome`, `gotenberg`, `fake`, or a driver of your own. |
| `PDF_FORMAT` | `A4` | Paper format of documents that don't choose one: `A0`–`A6`, `Letter`, `Legal`, `Tabloid`, `Ledger`. |
| `PDF_TIMEOUT` | `60s` | How long printing one document may take: seconds (`90`) or a duration (`90s`, `1m30s`). |
| `PDF_CHROME_PATH` | found automatically | The Chrome or Chromium binary. |
| `PDF_CHROME_ARGS` | none | Extra Chrome flags, separated by commas, such as `--disable-dev-shm-usage`. |
| `PDF_CHROME_NO_SANDBOX` | `false` | Run Chrome with `--no-sandbox`, which it needs as root (common in containers). |
| `PDF_GOTENBERG_URL` | none | The Gotenberg server, such as `http://gotenberg:3000`. Required by the `gotenberg` driver. |
| `PDF_GOTENBERG_USERNAME`, `PDF_GOTENBERG_PASSWORD` | none | Basic auth for a Gotenberg server started with `--api-enable-basic-auth`. |

You may also change settings in `src/app.rs`, after the package has read them:

```rust
use crenspire_pdf::{Format, PdfConfig};

Application::configure()
    .with_config(|config, _env| {
        let pdf = config.section_mut::<PdfConfig>();

        pdf.format = Format::Letter;
        pdf.chrome_args.push("--font-render-hinting=none".to_owned());
    })
```

The application refuses to start when `PDF_DRIVER` names no driver, when `PDF_FORMAT` or `PDF_TIMEOUT` is invalid, or when the `gotenberg` driver has no valid `PDF_GOTENBERG_URL`. A missing Chrome binary doesn't stop it, because a web server may never print: generating a PDF then returns `PdfError::ChromeNotFound`, which says what to install or set.

To check a server, run the `pdf:check` command, which prints a sample document with the configured driver and optionally writes it to a file (relative to your application's base path):

```shell
laravel pdf:check storage/app/check.pdf
```

## Drivers

| Driver | Prints with | Headers and footers | Best for |
| --- | --- | --- | --- |
| `chrome` | A headless Chrome or Chromium binary, run with `laravel::process` | No | Development, and servers where you install Chromium |
| `gotenberg` | A Gotenberg server, through `laravel::http::client` | Yes, with page numbers | Production, especially containers |
| `fake` | Nothing: it records the document and returns a blank page | n/a | Tests and machines without a browser |

When `PDF_CHROME_PATH` isn't set, the `chrome` driver looks for `chromium`, `chromium-browser`, `google-chrome`, `google-chrome-stable`, `chrome`, `headless_shell`, and `chrome-headless-shell` in the `PATH`, then in the usual install locations on Linux, macOS, and Windows.

A single document may use another driver than the application's with `driver`:

```rust
Pdf::view("reports.annual", data! { year => 2026 })
    .driver("gotenberg")
    .disk("s3")
    .save("reports/2026.pdf")
    .await?;
```

## Creating PDFs

Start a document from a view and its data, or from a string of HTML:

```rust
use crenspire_pdf::Pdf;
use laravel::prelude::*;

let pdf = Pdf::view("invoices.show", data! { invoice });
let pdf = Pdf::view("billing::invoice", data! { invoice }); // a package's view
let pdf = Pdf::html("<h1>Hello</h1>");
```

The data is anything `view` accepts: the data that `data!` builds, a struct that derives `Serialize`, or `()`.

A document is a whole HTML page. Link no stylesheets that the printer can't reach: inline your CSS in a `<style>` element, and embed images as `data:` URLs or link them by absolute URL.

When you generate a document from a queued job or a command, the view renders without a request, so it has no session, form errors, or request-shared data. Give your documents a small layout of their own.

<a name="page-settings"></a>
### Page settings

Chain the page settings, then finish the document (see below):

```rust
use crenspire_pdf::{Format, Pdf, Unit};

Pdf::view("invoices.show", data! { invoice })
    .format(Format::A4)                                  // A0–A6, Letter, Legal, Tabloid, Ledger
    .landscape()
    .margins(20.0, 15.0, 20.0, 15.0, Unit::Millimeters)  // top, right, bottom, left
```

`paper_size(4.0, 6.0, Unit::Inches)` sets a custom size instead of a format. Units are `Unit::Millimeters`, `Centimeters`, `Inches`, `Points`, and `Pixels`. Without `margins`, Chromium's default margins apply. Backgrounds always print.

The settings become a CSS `@page` rule for the `chrome` driver, placed before your own styles, so an `@page` rule in your view still wins. With `prefer_css_page_size()`, the `gotenberg` driver lets your `@page` size win too.

An invalid setting, such as a negative margin, is returned as `PdfError::InvalidSetting` when the document is finished.

<a name="headers-and-footers"></a>
### Headers and footers

With the `gotenberg` driver, HTML repeats at the top and bottom of every page. Chromium fills in elements with the classes `pageNumber`, `totalPages`, `date`, `title`, and `url`:

```rust
Pdf::view("invoices.show", data! { number => "INV-42" })
    .margins(25.0, 15.0, 25.0, 15.0, Unit::Millimeters)
    .header(r#"<div style="font-size: 9px">ACME Inc.</div>"#)
    .footer_view("invoices.footer") // rendered with the same data
```

```html
<!-- resources/views/invoices/footer.html -->
<div style="font-size: 9px; text-align: right; width: 100%">
    Invoice {{ number }} · Page <span class="pageNumber"></span> of <span class="totalPages"></span>
</div>
```

Leave margins large enough for the header and footer. Chromium prints them at a font size of zero unless you set one, so a fragment gets `font-size: 10px` by default, and a header that is a whole HTML document is sent as you wrote it. Headers can't load external stylesheets or images; use inline styles and `data:` URLs.

The `chrome` driver can't print headers and footers from the command line, so it returns `PdfError::Unsupported` for a document that has them.

## Responding with a PDF

`download` responds with the PDF as a file to save, and `inline` lets the browser show it. Both take the file name and return `Result<Download, PdfError>`, which a handler may return as it is:

```rust
use crenspire_pdf::{Pdf, PdfError};
use laravel::http::Download;
use laravel::prelude::*;

pub async fn download(Params(id): Params<u64>) -> Result<Download, PdfError> {
    Pdf::view("invoices.show", data! { id })
        .download(format!("invoice-{id}.pdf"))
        .await
}
```

If generation fails, the response is the error's, as your application's error handler renders any failure. Inside a handler that returns `laravel::Result<..>`, `?` converts a `PdfError` too. For the bytes themselves, call `bytes()`, for example to attach the PDF to an email.

## Saving to storage

`save` writes the PDF to the default storage disk, or to the disk `disk` names:

```rust
Pdf::view("invoices.show", data! { invoice })
    .disk("s3")
    .save("invoices/42.pdf")
    .await?;
```

## Queueing generation

Printing takes from a few hundred milliseconds to several seconds, so for anything the user doesn't wait for, generate the document on a queue worker. `queue` dispatches a `GeneratePdf` job that saves it:

```rust
Pdf::view("reports.monthly", data! { report })
    .disk("s3")
    .queue("reports/2026-11.pdf")
    .await?;
```

For a queue, connection, or delay of your own, dispatch the job that `job` returns:

```rust
Pdf::view("reports.monthly", data! { report })
    .job("reports/2026-11.pdf")?
    .dispatch()
    .on_queue("pdfs")
    .await?;
```

The job stores the view's data as JSON. When you need models loaded fresh in the worker, write a job of your own that loads them and calls `save`. `GeneratePdf` is named `pdf.generate`, tries three times (10 seconds, then a minute apart), and allows each attempt three minutes; if `PDF_TIMEOUT` is longer, write your own job.

## Deployment

In containers, run Gotenberg beside your application rather than installing Chromium into your application's image. Your image stays small, and Chromium's memory use is limited to its own container:

```yaml
# compose.yaml
services:
  app:
    build: .
    environment:
      PDF_DRIVER: gotenberg
      PDF_GOTENBERG_URL: http://gotenberg:3000
    depends_on: [gotenberg]

  gotenberg:
    image: gotenberg/gotenberg:8
    command: ["gotenberg", "--api-timeout=60s"]
```

Don't expose Gotenberg to the internet: it prints any HTML it's sent, and may fetch the URLs in it. Keep it on a private network, or turn on its basic auth and set `PDF_GOTENBERG_USERNAME` and `PDF_GOTENBERG_PASSWORD`.

If you'd rather install Chromium into your image, set `PDF_CHROME_NO_SANDBOX=true` when the container runs as root, and add `--disable-dev-shm-usage` to `PDF_CHROME_ARGS` when `/dev/shm` is small:

```dockerfile
RUN apt-get update && apt-get install -y --no-install-recommends chromium fonts-liberation fonts-noto-color-emoji \
    && rm -rf /var/lib/apt/lists/*
ENV PDF_CHROME_PATH=/usr/bin/chromium PDF_CHROME_NO_SANDBOX=true PDF_CHROME_ARGS=--disable-dev-shm-usage
```

Either way, install the fonts your documents use, because the printer can only use fonts it has.

On [Laravel Cloud](https://laravel.com/cloud), don't count on a Chromium binary in your application's environment. Run Gotenberg as a service your application reaches privately, set `PDF_DRIVER=gotenberg`, save documents to Cloud Object Storage rather than the local disk, and generate them on Cloud's managed queues with `queue`.

## Writing a driver

A driver turns a `Document` (the rendered HTML, header, footer, and page settings) into PDF bytes. Implement `Driver` with an `async fn`:

```rust
use crenspire_pdf::{Document, Driver, PdfError};
use laravel::storage::Bytes;

pub struct Wkhtmltopdf;

impl Driver for Wkhtmltopdf {
    async fn generate(&self, document: &Document) -> Result<Bytes, PdfError> {
        let size = document.options.paper_size(); // in millimeters

        // Write document.html to a temporary file, run wkhtmltopdf with
        // laravel::process, and return the PDF it writes...
    }
}
```

Register it on the service provider in `src/app.rs`, then select it with `PDF_DRIVER` or `driver`:

```rust
use crenspire_pdf::PdfServiceProvider;

Application::configure()
    .with_providers(|providers| {
        providers.add(PdfServiceProvider::new().driver("wkhtmltopdf", Wkhtmltopdf));
    })
```

Run processes and HTTP requests through `laravel::process` and `laravel::http::client`, so your tests can fake them. A `laravel::Error` converts into `PdfError::Other` with `?`.

## Testing

`crenspire_pdf::fake()` replaces every driver with a fake that records each document and returns a blank PDF, until the returned handle is dropped. Views still render, so a broken view still fails your test:

```rust
use laravel::testing::prelude::*;

#[laravel::test]
async fn invoices_download_as_pdfs(app: Application) {
    let pdfs = crenspire_pdf::fake().await;

    app.get("/invoices/42/pdf")
        .await
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_download("invoice-42.pdf");

    pdfs.assert_view_is("invoices.show")
        .assert_see("Invoice 42")
        .assert_generated_where(|document| document.options.landscape);
}
```

The fake also offers `assert_generated`, `assert_generated_count`, `assert_nothing_generated`, `assert_saved(disk, path)`, `assert_saved_where`, and `assert_not_saved`, and `fail_with(error)` makes every print fail. Combine it with `storage::fake` to check the saved file, and with `queue::fake` to check that a `GeneratePdf` job was pushed.

The crate's own tests show how to test the real drivers without a browser or a server: the `chrome` driver with a `process::fake` callback that writes the PDF where `--print-to-pdf` says, and the `gotenberg` driver with a `client::fake` that inspects the multipart request.

## Roadmap

- A `wkhtmltopdf` driver, and a pure-Rust driver for simple documents.
- Headers and footers for the `chrome` driver through the DevTools protocol.
- Gotenberg's other options: wait delays, emulated media type, PDF/A, metadata, and merging.
- Streaming large PDFs to storage instead of holding them in memory.

## More packages

This package is one of crenspire's community packages for Laravel Rust. See them all at [github.com/crenspire](https://github.com/crenspire).

## License

MIT. See [LICENSE](LICENSE).
