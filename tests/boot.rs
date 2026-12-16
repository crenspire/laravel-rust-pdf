//! The settings the application checks when it starts.

mod common;

use crenspire_pdf::{Format, PdfConfig, PdfManager};
use laravel::testing::prelude::*;

/// Boots the test application with `vars`, and returns the error that stopped it, if any.
async fn startup_error(vars: &[(&str, &str)]) -> Option<String> {
    let app = match common::configure().with_envs(vars.iter().copied()).try_create() {
        Ok(app) => app,
        Err(error) => return Some(error.to_string()),
    };

    app.boot().await.err().map(|error| error.to_string())
}

#[laravel::test]
async fn an_unknown_driver_stops_the_application() {
    let error = startup_error(&[("PDF_DRIVER", "printer")]).await;

    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("no driver named `printer`")),
        "{error:?}"
    );
}

#[laravel::test]
async fn gotenberg_without_a_url_stops_the_application() {
    let error = startup_error(&[("PDF_DRIVER", "gotenberg")]).await;

    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("PDF_GOTENBERG_URL")),
        "{error:?}"
    );
}

#[laravel::test]
async fn a_gotenberg_url_that_isnt_one_stops_the_application() {
    let error = startup_error(&[("PDF_DRIVER", "gotenberg"), ("PDF_GOTENBERG_URL", "gotenberg:3000")]).await;

    assert!(
        error
            .as_deref()
            .is_some_and(|error| error.contains("PDF_GOTENBERG_URL")),
        "{error:?}"
    );
}

#[laravel::test]
async fn an_unknown_format_stops_the_application() {
    let error = startup_error(&[("PDF_FORMAT", "B7")]).await;

    assert!(
        error.as_deref().is_some_and(|error| error.contains("PDF_FORMAT")),
        "{error:?}"
    );
}

#[laravel::test]
async fn an_invalid_timeout_stops_the_application() {
    let error = startup_error(&[("PDF_TIMEOUT", "soon")]).await;

    assert!(
        error.as_deref().is_some_and(|error| error.contains("PDF_TIMEOUT")),
        "{error:?}"
    );
}

#[laravel::test]
async fn chrome_without_a_binary_still_starts() {
    let error = startup_error(&[("PDF_DRIVER", "chrome"), ("PDF_CHROME_PATH", "")]).await;

    assert_eq!(error, None);
}

#[laravel::test]
async fn gotenberg_with_a_url_starts() {
    let error = startup_error(&[
        ("PDF_DRIVER", "gotenberg"),
        ("PDF_GOTENBERG_URL", "https://pdf.internal"),
    ])
    .await;

    assert_eq!(error, None);
}

fn configured() -> Application {
    common::configure()
        .with_envs([
            ("PDF_FORMAT", "letter"),
            ("PDF_TIMEOUT", "1m30s"),
            ("PDF_CHROME_ARGS", "--disable-dev-shm-usage, --font-render-hinting=none"),
        ])
        .with_config(|config, _| {
            config.section_mut::<PdfConfig>().chrome_no_sandbox = true;
        })
        .create()
}

#[laravel::test(app = configured)]
async fn settings_come_from_the_environment_and_the_application(app: Application) {
    let manager = app.resolve::<PdfManager>().await;
    let config = manager.config();

    assert_eq!(config.driver, "chrome");
    assert_eq!(config.format, Format::Letter);
    assert_eq!(config.timeout, std::time::Duration::from_secs(90));
    assert_eq!(
        config.chrome_args,
        ["--disable-dev-shm-usage", "--font-render-hinting=none"]
    );
    assert!(config.chrome_no_sandbox);
    assert_eq!(
        manager.driver_names().collect::<Vec<_>>(),
        ["chrome", "fake", "gotenberg"]
    );
}
