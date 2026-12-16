//! The queued job that generates a document and saves it.

use laravel::queue::{Queueable, job};

use crate::builder::{Pdf, Spec};

/// A queued job that generates a document and saves it to a storage disk.
///
/// Build one with [`Pdf::job`], or dispatch one with [`Pdf::queue`]. A failed print is tried
/// three times, 10 seconds and then a minute apart, and each attempt may take three minutes. If
/// `PDF_TIMEOUT` is longer, write a job of your own that calls [`Pdf::save`].
#[derive(Debug, Clone, Queueable)]
pub struct GeneratePdf {
    /// What to render and how to print it.
    pub spec: Spec,
    /// The disk to save to, or `None` for the default disk.
    pub disk: Option<String>,
    /// Where the document is saved on the disk.
    pub path: String,
}

#[job(name = "pdf.generate", tries = 3, backoff = [10.seconds(), 1.minutes()], timeout = 3.minutes())]
impl GeneratePdf {
    async fn handle(self) -> laravel::Result<()> {
        let mut pdf = Pdf::from_spec(self.spec);
        if let Some(disk) = self.disk {
            pdf = pdf.disk(disk);
        }
        pdf.save(&self.path).await?;

        Ok(())
    }
}
