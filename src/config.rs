//! The package's settings, read from `PDF_*` environment variables.

use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

use laravel::config::{Env, Section};

use crate::options::Format;

/// The package's settings.
///
/// The [`PdfServiceProvider`](crate::PdfServiceProvider) reads them from the environment. An
/// application may change them in `src/app.rs`:
///
/// ```no_run
/// use crenspire_pdf::{Format, PdfConfig};
/// use laravel::Application;
///
/// Application::configure().with_config(|config, _env| {
///     let pdf = config.section_mut::<PdfConfig>();
///     pdf.format = Format::Letter;
///     pdf.chrome_args.push("--font-render-hinting=none".to_owned());
/// });
/// ```
#[derive(Clone, Section)]
pub struct PdfConfig {
    /// The driver that prints documents: `chrome`, `gotenberg`, `fake`, or the name of a driver
    /// the application registered with
    /// [`PdfServiceProvider::driver`](crate::PdfServiceProvider::driver).
    #[env("PDF_DRIVER", default = "chrome")]
    pub driver: String,

    /// The paper format of documents that don't choose one.
    #[env("PDF_FORMAT", default = Format::A4)]
    pub format: Format,

    /// How long printing one document may take. `PDF_TIMEOUT` is a number of seconds (`90`) or a
    /// Go-style duration (`90s`, `2m`, `1m30s`).
    #[env(with = read_timeout, default = Duration::from_secs(60))]
    pub timeout: Duration,

    /// The Chrome or Chromium binary the `chrome` driver runs. When unset, the driver looks for
    /// one in the `PATH` and the usual install locations the first time it prints.
    #[env("PDF_CHROME_PATH")]
    pub chrome_path: Option<PathBuf>,

    /// Extra Chrome flags, such as `--disable-dev-shm-usage`, separated by commas.
    #[env("PDF_CHROME_ARGS", separator = ",")]
    pub chrome_args: Vec<String>,

    /// Whether Chrome runs with `--no-sandbox`, which it needs as root, as in many containers.
    #[env("PDF_CHROME_NO_SANDBOX", default = false)]
    pub chrome_no_sandbox: bool,

    /// The Gotenberg server's base URL, such as `http://gotenberg:3000`. The `gotenberg` driver
    /// needs it.
    #[env("PDF_GOTENBERG_URL")]
    pub gotenberg_url: Option<String>,

    /// The basic auth username of a Gotenberg server started with `--api-enable-basic-auth`.
    #[env("PDF_GOTENBERG_USERNAME")]
    pub gotenberg_username: Option<String>,

    /// The basic auth password. See `gotenberg_username`.
    #[env("PDF_GOTENBERG_PASSWORD")]
    pub gotenberg_password: Option<String>,
}

/// Leaves the Gotenberg password out, so logged settings don't leak it.
impl fmt::Debug for PdfConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfConfig")
            .field("driver", &self.driver)
            .field("format", &self.format)
            .field("timeout", &self.timeout)
            .field("chrome_path", &self.chrome_path)
            .field("chrome_args", &self.chrome_args)
            .field("chrome_no_sandbox", &self.chrome_no_sandbox)
            .field("gotenberg_url", &self.gotenberg_url)
            .field("gotenberg_username", &self.gotenberg_username)
            .field(
                "gotenberg_password",
                &self.gotenberg_password.as_ref().map(|_| "[redacted]"),
            )
            .finish()
    }
}

/// Reads `PDF_TIMEOUT`. An invalid value is recorded in `env`, so the application doesn't start.
fn read_timeout(env: &Env) -> Option<Duration> {
    env.get::<Timeout>("PDF_TIMEOUT").map(|timeout| timeout.0)
}

/// A positive length of time, written as whole seconds or as a Go duration such as `1m30s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timeout(pub(crate) Duration);

/// Why a `PDF_TIMEOUT` value isn't a [`Timeout`].
#[derive(Debug)]
pub(crate) struct InvalidTimeout;

impl fmt::Display for InvalidTimeout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("it isn't a positive duration such as `60`, `60s`, or `1m30s`")
    }
}

impl FromStr for Timeout {
    type Err = InvalidTimeout;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        let duration = if let Ok(seconds) = text.parse::<u64>() {
            Duration::from_secs(seconds)
        } else {
            go_duration(text).ok_or(InvalidTimeout)?
        };
        if duration.is_zero() {
            return Err(InvalidTimeout);
        }

        Ok(Self(duration))
    }
}

/// Parses a Go duration such as `90s`, `1.5m`, or `1h2m3s`.
fn go_duration(text: &str) -> Option<Duration> {
    let mut rest = text;
    let mut total = 0.0_f64;
    if rest.is_empty() {
        return None;
    }
    while !rest.is_empty() {
        let number_end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let number: f64 = rest[..number_end].parse().ok()?;
        rest = &rest[number_end..];
        let unit_end = rest
            .find(|c: char| c.is_ascii_digit() || c == '.')
            .unwrap_or(rest.len());
        let seconds_per_unit = match &rest[..unit_end] {
            "ns" => 1e-9,
            "us" | "µs" => 1e-6,
            "ms" => 1e-3,
            "s" => 1.0,
            "m" => 60.0,
            "h" => 3600.0,
            _ => return None,
        };
        rest = &rest[unit_end..];
        total += number * seconds_per_unit;
    }

    Duration::try_from_secs_f64(total).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeouts_read_seconds_and_go_durations() {
        assert_eq!("90".parse::<Timeout>().ok(), Some(Timeout(Duration::from_secs(90))));
        assert_eq!("90s".parse::<Timeout>().ok(), Some(Timeout(Duration::from_secs(90))));
        assert_eq!("1m30s".parse::<Timeout>().ok(), Some(Timeout(Duration::from_secs(90))));
        assert_eq!(
            "500ms".parse::<Timeout>().ok(),
            Some(Timeout(Duration::from_millis(500)))
        );
        assert!("0s".parse::<Timeout>().is_err());
        assert!("soon".parse::<Timeout>().is_err());
        assert!("10 parsecs".parse::<Timeout>().is_err());
    }
}
