//! The `chrome` driver, which prints with a headless Chrome or Chromium on the same machine.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use laravel::config::filesystems::LocalDisk;
use laravel::process::Process;
use laravel::storage::{self, Bytes, Disk};

use crate::driver::{Document, Driver};
use crate::error::PdfError;
use crate::html::{inject_head, page_style};

/// The largest PDF the driver reads back from Chrome.
const MAX_PDF_BYTES: u64 = 512 * 1024 * 1024;

/// Prints documents with a headless Chrome or Chromium binary on the same machine.
///
/// It runs the browser through [`laravel::process`], so tests may fake it with
/// `laravel::process::fake()`. It sets the paper size and margins with a CSS `@page` rule, and
/// can't print headers and footers: use [`GotenbergDriver`](crate::GotenbergDriver) for those.
///
/// A missing browser doesn't stop the application from starting, because a web server may never
/// print. Printing then fails with [`PdfError::ChromeNotFound`].
#[derive(Debug, Default)]
pub struct ChromeDriver {
    path: Option<PathBuf>,
    args: Vec<String>,
    no_sandbox: bool,
    timeout: Option<Duration>,
    temp_dir: Option<PathBuf>,
    found: OnceLock<Option<PathBuf>>,
}

impl ChromeDriver {
    /// The name `PDF_DRIVER` selects it by.
    pub const NAME: &'static str = "chrome";

    /// A driver that finds the browser itself, with a 60 second timeout.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs this browser binary instead of looking for one.
    #[must_use]
    pub fn path(mut self, path: impl Into<PathBuf>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Passes extra command-line flags to the browser.
    #[must_use]
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// Runs the browser with `--no-sandbox`, which it needs when it runs as root.
    #[must_use]
    pub fn no_sandbox(mut self, no_sandbox: bool) -> Self {
        self.no_sandbox = no_sandbox;
        self
    }

    /// Stops a print that takes longer than `timeout`.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Writes each document's temporary files under this directory instead of the system's
    /// temporary directory.
    #[must_use]
    pub fn temp_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.temp_dir = Some(dir.into());
        self
    }

    /// The browser binary to run: the configured one, or the one [`find_chrome`] finds, which it
    /// looks for once, on a blocking thread.
    async fn binary(&self) -> Result<PathBuf, PdfError> {
        if let Some(path) = &self.path {
            return Ok(path.clone());
        }
        if let Some(found) = self.found.get() {
            return found.clone().ok_or(PdfError::ChromeNotFound { tried: None });
        }

        let found = laravel::task::spawn_blocking(find_chrome)
            .await
            .map_err(|error| PdfError::Chrome(error.into()))?;
        let found = self.found.get_or_init(|| found);

        found.clone().ok_or(PdfError::ChromeNotFound { tried: None })
    }

    /// The command line that prints `input` to `output`.
    fn command(&self, binary: &Path, profile: &Path, input: &str, output: &Path) -> Vec<OsString> {
        let mut command: Vec<OsString> = vec![binary.into()];
        command.extend(
            [
                "--headless",
                "--disable-gpu",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--hide-scrollbars",
                "--mute-audio",
                "--run-all-compositor-stages-before-draw",
                "--no-pdf-header-footer",
                "--print-to-pdf-no-header",
            ]
            .map(OsString::from),
        );
        command.push(flag("--user-data-dir=", profile));
        if self.no_sandbox {
            command.push("--no-sandbox".into());
        }
        command.extend(self.args.iter().map(OsString::from));
        command.push(flag("--print-to-pdf=", output));
        command.push(input.into());

        command
    }

    /// Prints the document with the files in `dir` on `disk`, a local disk rooted at `root`.
    async fn print(
        &self,
        disk: &Disk,
        root: &Path,
        dir: &str,
        binary: PathBuf,
        document: &Document,
    ) -> Result<Bytes, PdfError> {
        let input = format!("{dir}/document.html");
        let output = format!("{dir}/document.pdf");
        let html = inject_head(&document.html, &page_style(document));
        disk.put(&input, html).await.map_err(PdfError::Chrome)?;

        // Laravel Rust 0.3 disks don't expose local paths, so they're built from the disk's root.
        let local = |path: &str| -> Result<PathBuf, PdfError> { Ok(root.join(path)) };
        let input_path = local(&input)?;
        let output_path = local(&output)?;
        let profile = local(&format!("{dir}/profile"))?;
        let input_url = url::Url::from_file_path(&input_path)
            .map_err(|()| PdfError::Chrome(laravel::Error::msg("the temporary file has no file:// URL")))?;

        let command = self.command(&binary, &profile, input_url.as_str(), &output_path);
        let result = match Process::new(command)
            .timeout(self.timeout.unwrap_or(Duration::from_secs(60)))
            .run()
            .await
        {
            Ok(result) => result,
            Err(error) => {
                let missing = error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound);

                return Err(if missing {
                    PdfError::ChromeNotFound { tried: Some(binary) }
                } else {
                    PdfError::Chrome(error)
                });
            }
        };
        result.ensure_successful().map_err(PdfError::ChromeFailed)?;

        disk.get_with_limit(&output, MAX_PDF_BYTES)
            .await
            .map_err(|error| PdfError::Chrome(error.context("chrome finished without writing the PDF")))
    }
}

impl Driver for ChromeDriver {
    async fn generate(&self, document: &Document) -> Result<Bytes, PdfError> {
        if document.header.is_some() || document.footer.is_some() {
            return Err(PdfError::Unsupported {
                driver: Self::NAME,
                reason: "it can't print headers and footers: use the gotenberg driver, or put the header in the document",
            });
        }
        let binary = self.binary().await?;

        let root = self
            .temp_dir
            .clone()
            .unwrap_or_else(std::env::temp_dir)
            .join("crenspire-pdf");
        let disk = storage::build(LocalDisk::new(root.clone())).map_err(PdfError::Chrome)?;
        let dir = laravel::str::random(20);

        let printed = self.print(&disk, &root, &dir, binary, document).await;
        // Chrome's profile and the files go, whether or not it printed...
        if let Err(error) = disk.delete_directory(&dir).await {
            report_cleanup(&error);
        }

        printed
    }
}

/// Reports a temporary directory that couldn't be removed, without failing the print.
fn report_cleanup(error: &laravel::Error) {
    laravel::report(
        error
            .clone()
            .context("pdf: chrome's temporary files couldn't be removed"),
    );
}

/// `prefix` followed by `path`, as one argument.
fn flag(prefix: &str, path: &Path) -> OsString {
    let mut flag = OsString::from(prefix);
    flag.push(path);
    flag
}

/// Returns an installed Chrome or Chromium binary, or `None` when it finds none.
///
/// It looks in the `PATH` for `chromium`, `chromium-browser`, `google-chrome`,
/// `google-chrome-stable`, `chrome`, `headless_shell`, and `chrome-headless-shell`, then where
/// browsers are usually installed on Linux, macOS, and Windows. It reads the filesystem, so call
/// it on a blocking thread from async code.
#[must_use]
pub fn find_chrome() -> Option<PathBuf> {
    const NAMES: [&str; 7] = [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "chrome",
        "headless_shell",
        "chrome-headless-shell",
    ];

    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            for name in NAMES {
                let candidate = dir.join(name);
                if is_executable(&candidate) {
                    return Some(candidate);
                }
                let exe = candidate.with_extension("exe");
                if cfg!(windows) && is_executable(&exe) {
                    return Some(exe);
                }
            }
        }
    }

    let mut candidates: Vec<PathBuf> = [
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/snap/bin/chromium",
        "/opt/google/chrome/chrome",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"] {
        if let Some(dir) = std::env::var_os(var) {
            candidates.push(
                PathBuf::from(dir)
                    .join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe"),
            );
        }
    }

    candidates.into_iter().find(|path| is_executable(path))
}

/// Whether `path` is a file the current user may run.
fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
