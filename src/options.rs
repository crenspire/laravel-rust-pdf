//! Paper formats, units of length, and a document's page settings.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A paper format, such as [`Format::A4`] or [`Format::Letter`].
///
/// `PDF_FORMAT` reads one by name, in any letter case, so `a4`, `A4`, and `letter` all work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(into = "&'static str", try_from = "String")]
pub enum Format {
    /// 841 × 1189 mm.
    A0,
    /// 594 × 841 mm.
    A1,
    /// 420 × 594 mm.
    A2,
    /// 297 × 420 mm.
    A3,
    /// 210 × 297 mm, the default.
    #[default]
    A4,
    /// 148 × 210 mm.
    A5,
    /// 105 × 148 mm.
    A6,
    /// 8.5 × 11 in.
    Letter,
    /// 8.5 × 14 in.
    Legal,
    /// 11 × 17 in.
    Tabloid,
    /// 17 × 11 in.
    Ledger,
}

impl Format {
    /// Every format, smallest A-series first.
    pub const ALL: [Self; 11] = [
        Self::A0,
        Self::A1,
        Self::A2,
        Self::A3,
        Self::A4,
        Self::A5,
        Self::A6,
        Self::Letter,
        Self::Legal,
        Self::Tabloid,
        Self::Ledger,
    ];

    /// The format's name, such as `A4` or `Letter`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::A0 => "A0",
            Self::A1 => "A1",
            Self::A2 => "A2",
            Self::A3 => "A3",
            Self::A4 => "A4",
            Self::A5 => "A5",
            Self::A6 => "A6",
            Self::Letter => "Letter",
            Self::Legal => "Legal",
            Self::Tabloid => "Tabloid",
            Self::Ledger => "Ledger",
        }
    }

    /// The format's size in millimeters, upright as the standard defines it.
    #[must_use]
    pub const fn size(self) -> PaperSize {
        let (width, height) = match self {
            Self::A0 => (841.0, 1189.0),
            Self::A1 => (594.0, 841.0),
            Self::A2 => (420.0, 594.0),
            Self::A3 => (297.0, 420.0),
            Self::A4 => (210.0, 297.0),
            Self::A5 => (148.0, 210.0),
            Self::A6 => (105.0, 148.0),
            Self::Letter => (215.9, 279.4),
            Self::Legal => (215.9, 355.6),
            Self::Tabloid => (279.4, 431.8),
            Self::Ledger => (431.8, 279.4),
        };

        PaperSize { width, height }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The error of parsing a name that isn't a [`Format`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` isn't a paper format: use A0 to A6, Letter, Legal, Tabloid, or Ledger")]
pub struct UnknownFormat(pub String);

impl FromStr for Format {
    type Err = UnknownFormat;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let trimmed = name.trim();
        Self::ALL
            .into_iter()
            .find(|format| format.name().eq_ignore_ascii_case(trimmed))
            .ok_or_else(|| UnknownFormat(name.to_owned()))
    }
}

impl From<Format> for &'static str {
    fn from(format: Format) -> Self {
        format.name()
    }
}

impl TryFrom<String> for Format {
    type Error = UnknownFormat;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

/// A unit of length for [`Pdf::margins`](crate::Pdf::margins) and
/// [`Pdf::paper_size`](crate::Pdf::paper_size). Lengths are stored in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Unit {
    /// Millimeters.
    #[default]
    Millimeters,
    /// Centimeters.
    Centimeters,
    /// Inches.
    Inches,
    /// Points, 1/72 of an inch.
    Points,
    /// CSS pixels, 1/96 of an inch.
    Pixels,
}

impl Unit {
    /// Converts `value` in this unit to millimeters.
    #[must_use]
    pub fn to_millimeters(self, value: f64) -> f64 {
        match self {
            Self::Millimeters => value,
            Self::Centimeters => value * 10.0,
            Self::Inches => value * 25.4,
            Self::Points => value * 25.4 / 72.0,
            Self::Pixels => value * 25.4 / 96.0,
        }
    }
}

/// A paper size in millimeters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PaperSize {
    /// The width in millimeters.
    pub width: f64,
    /// The height in millimeters.
    pub height: f64,
}

/// Page margins in millimeters, in CSS order.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Margins {
    /// The top margin in millimeters.
    pub top: f64,
    /// The right margin in millimeters.
    pub right: f64,
    /// The bottom margin in millimeters.
    pub bottom: f64,
    /// The left margin in millimeters.
    pub left: f64,
}

/// A document's page settings. Lengths are in millimeters.
///
/// In a [`Document`](crate::Document) that a driver receives, `format` is always set: a document
/// that chose neither a format nor a custom size gets the application's `PDF_FORMAT`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PageOptions {
    /// The paper format, or `None` for the application's `PDF_FORMAT`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    /// A custom paper size, which replaces `format`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<PaperSize>,
    /// Whether the paper is turned sideways.
    #[serde(default)]
    pub landscape: bool,
    /// The page margins, or `None` for the printer's default margins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margins: Option<Margins>,
    /// Whether an `@page { size: .. }` rule in the document's CSS wins over the paper size.
    #[serde(default)]
    pub prefer_css_page_size: bool,
}

impl PageOptions {
    /// The size of the page: the custom size, else the format, else A4, turned sideways when
    /// `landscape` is set.
    #[must_use]
    pub fn paper_size(&self) -> PaperSize {
        let mut size = self.size.unwrap_or_else(|| self.format.unwrap_or_default().size());
        if self.landscape && size.width < size.height {
            std::mem::swap(&mut size.width, &mut size.height);
        }

        size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_parse_in_any_case() {
        assert_eq!("a4".parse::<Format>(), Ok(Format::A4));
        assert_eq!(" LETTER ".parse::<Format>(), Ok(Format::Letter));
        assert!("B7".parse::<Format>().is_err());
    }

    #[test]
    fn landscape_turns_the_paper() {
        let options = PageOptions {
            format: Some(Format::Letter),
            landscape: true,
            ..PageOptions::default()
        };

        assert_eq!(
            options.paper_size(),
            PaperSize {
                width: 279.4,
                height: 215.9
            }
        );
    }

    #[test]
    fn units_convert_to_millimeters() {
        assert!((Unit::Inches.to_millimeters(4.0) - 101.6).abs() < 1e-9);
        assert!((Unit::Centimeters.to_millimeters(2.0) - 20.0).abs() < 1e-9);
        assert!((Unit::Points.to_millimeters(72.0) - 25.4).abs() < 1e-9);
    }
}
