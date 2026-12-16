//! The PDF service: the configured drivers, and the fake that tests install.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use crate::config::PdfConfig;
use crate::driver::{DynDriver, PdfDrivers};
use crate::drivers::{ChromeDriver, FakeDriver, GotenbergDriver};
use crate::error::PdfError;

/// The PDF service, which the [`PdfServiceProvider`](crate::PdfServiceProvider) registers as a
/// singleton. It holds the settings and the drivers by name.
///
/// [`Pdf`](crate::Pdf) resolves it for you. Inject it with `Inject<PdfManager>` to read the
/// settings or list the drivers.
pub struct PdfManager {
    config: PdfConfig,
    drivers: BTreeMap<String, Arc<dyn DynDriver>>,
    fake: Mutex<Option<Arc<FakeDriver>>>,
}

impl PdfManager {
    /// Builds the built-in drivers from `config`, then adds the application's own drivers, which
    /// replace built-in drivers of the same name.
    #[must_use]
    pub fn new(config: PdfConfig, custom: &PdfDrivers) -> Self {
        let mut chrome = ChromeDriver::new()
            .args(config.chrome_args.iter().cloned())
            .no_sandbox(config.chrome_no_sandbox)
            .timeout(config.timeout);
        if let Some(path) = &config.chrome_path {
            chrome = chrome.path(path.clone());
        }
        let mut gotenberg =
            GotenbergDriver::new(config.gotenberg_url.clone().unwrap_or_default()).timeout(config.timeout);
        if let Some(username) = &config.gotenberg_username {
            gotenberg = gotenberg.basic_auth(username.clone(), config.gotenberg_password.clone().unwrap_or_default());
        }

        let mut drivers: BTreeMap<String, Arc<dyn DynDriver>> = BTreeMap::new();
        drivers.insert(ChromeDriver::NAME.to_owned(), Arc::new(chrome));
        drivers.insert(GotenbergDriver::NAME.to_owned(), Arc::new(gotenberg));
        drivers.insert(FakeDriver::NAME.to_owned(), Arc::new(FakeDriver::new()));
        for (name, driver) in custom.entries() {
            drivers.insert(name.clone(), Arc::clone(driver));
        }

        Self {
            config,
            drivers,
            fake: Mutex::new(None),
        }
    }

    /// The settings the service was built with.
    #[must_use]
    pub const fn config(&self) -> &PdfConfig {
        &self.config
    }

    /// The names of every driver, built-in and the application's, in order.
    pub fn driver_names(&self) -> impl Iterator<Item = &str> {
        self.drivers.keys().map(String::as_str)
    }

    /// Checks that the settings can work: that `PDF_DRIVER` names a driver, that the timeout
    /// is positive, and that the Gotenberg URL is valid when the `gotenberg` driver is selected or
    /// the URL is set. A missing Chrome binary isn't checked, because a server may never print.
    ///
    /// # Errors
    ///
    /// Returns a message that explains the first setting that can't work.
    pub fn check(&self) -> Result<(), String> {
        let config = &self.config;
        if !self.drivers.contains_key(&config.driver) {
            return Err(format!(
                "pdf: there's no driver named `{}`: set PDF_DRIVER to one of {}, or register the driver with `PdfServiceProvider::driver`",
                config.driver,
                self.driver_names().collect::<Vec<_>>().join(", "),
            ));
        }
        if config.timeout.is_zero() {
            return Err(
                "pdf: the timeout must be longer than zero: set PDF_TIMEOUT to a duration such as 60s".to_owned(),
            );
        }
        if config.driver == GotenbergDriver::NAME || config.gotenberg_url.is_some() {
            let address = config.gotenberg_url.as_deref().unwrap_or_default();
            let valid = url::Url::parse(address).is_ok_and(|parsed| {
                matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some_and(|host| !host.is_empty())
            });
            if !valid {
                return Err(format!(
                    "pdf: the gotenberg driver needs the server's URL, and `{address}` isn't one: set PDF_GOTENBERG_URL to a URL such as http://gotenberg:3000"
                ));
            }
        }

        Ok(())
    }

    /// The driver named `name`, or the configured driver for `None`. While a fake is installed,
    /// the fake, whatever the name.
    pub(crate) fn driver(&self, name: Option<&str>) -> Result<Arc<dyn DynDriver>, PdfError> {
        if let Some(fake) = self.installed_fake() {
            return Ok(fake);
        }
        let name = name.unwrap_or(&self.config.driver);

        self.drivers
            .get(name)
            .cloned()
            .ok_or_else(|| PdfError::UnknownDriver(name.to_owned()))
    }

    fn installed_fake(&self) -> Option<Arc<dyn DynDriver>> {
        let fake = self.fake.lock().unwrap_or_else(PoisonError::into_inner);

        fake.clone().map(|fake| fake as Arc<dyn DynDriver>)
    }

    /// Prints every document with `fake`, whichever driver the application or the document
    /// chose, and returns the fake installed before, if any. Tests usually call
    /// [`crenspire_pdf::fake()`](crate::fake()) instead.
    pub fn install_fake(&self, fake: Option<Arc<FakeDriver>>) -> Option<Arc<FakeDriver>> {
        let mut installed = self.fake.lock().unwrap_or_else(PoisonError::into_inner);

        std::mem::replace(&mut *installed, fake)
    }
}

impl fmt::Debug for PdfManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PdfManager")
            .field("config", &self.config)
            .field("drivers", &self.drivers.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// The application's PDF service.
pub(crate) async fn resolve() -> Result<Arc<PdfManager>, PdfError> {
    laravel::resolve::<PdfManager>()
        .await
        .map(Arc::from)
        .map_err(PdfError::NotInstalled)
}
