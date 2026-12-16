//! The built-in drivers.

mod chrome;
mod fake;
mod gotenberg;

pub use self::chrome::{ChromeDriver, find_chrome};
pub use self::fake::{FakeDriver, Saved, blank_pdf};
pub use self::gotenberg::GotenbergDriver;
