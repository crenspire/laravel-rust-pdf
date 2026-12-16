//! The `pdf:check` command.

use std::path::PathBuf;

use laravel::config::filesystems::LocalDisk;
use laravel::console::{Console, command};
use laravel::container::Inject;
use laravel::storage;

use crate::builder::Pdf;
use crate::drivers::{ChromeDriver, find_chrome};
use crate::manager::PdfManager;

/// Print a sample PDF with the configured driver.
#[command("pdf:check")]
pub async fn check(
    /// A file to write the sample PDF to, relative to the application's base path.
    output: Option<PathBuf>,
    console: &mut Console,
    pdf: Inject<PdfManager>,
) -> laravel::Result<()> {
    let config = pdf.config();
    console.info(format!("Printing a sample PDF with the {} driver...", config.driver));
    if config.driver == ChromeDriver::NAME {
        match &config.chrome_path {
            Some(path) => console.line(format!("Chrome: {}", path.display())),
            None => {
                if let Some(found) = laravel::task::spawn_blocking(find_chrome).await? {
                    console.line(format!("Chrome: {} (found)", found.display()));
                }
            }
        }
    }

    let bytes = Pdf::html(format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>pdf:check</title></head><body><h1>It works.</h1><p>This PDF was printed by the {} driver.</p></body></html>",
        crate::html::escape(&config.driver)
    ))
    .bytes()
    .await?;

    let Some(output) = output else {
        console.success(format!("Printed a {} byte PDF.", bytes.len()));
        return Ok(());
    };

    let output = laravel::config().app.base_path.join(output);
    let (Some(dir), Some(file)) = (output.parent(), output.file_name().and_then(|name| name.to_str())) else {
        return Err(laravel::Error::msg(format!(
            "pdf: `{}` isn't a file path",
            output.display()
        )));
    };
    let size = bytes.len();
    storage::build(LocalDisk::new(dir))?
        .put(file, bytes)
        .await
        .map_err(|error| error.context(format!("pdf: the sample can't be written to {}", output.display())))?;
    console.success(format!("Wrote a {size} byte PDF to {}.", output.display()));

    Ok(())
}
