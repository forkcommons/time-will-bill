use std::fmt;

/// Why a PDF could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    /// The document template failed to compile. Messages are Typst diagnostics.
    Compile(Vec<String>),
    /// PDF export failed.
    Pdf(String),
    /// Bad input (bad image, bad template JSON, bad PDF, bad XML).
    Invalid(String),
    /// An operation on an existing PDF failed.
    PdfEdit(String),
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PdfError::Compile(msgs) => write!(f, "PDF template error: {}", msgs.join("; ")),
            PdfError::Pdf(m) => write!(f, "PDF export error: {m}"),
            PdfError::Invalid(m) => write!(f, "invalid input: {m}"),
            PdfError::PdfEdit(m) => write!(f, "PDF edit error: {m}"),
        }
    }
}

impl std::error::Error for PdfError {}
