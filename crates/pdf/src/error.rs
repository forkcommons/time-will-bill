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
    /// An HTML/Jinja invoice template could not be rendered (old `TemplateError`).
    Template {
        message: String,
        line: Option<usize>,
        hint: Option<String>,
    },
}

impl PdfError {
    /// The message, line and hint of a template error, when this is one.
    pub fn template_parts(&self) -> Option<(&str, Option<usize>, Option<&str>)> {
        match self {
            PdfError::Template {
                message,
                line,
                hint,
            } => Some((message.as_str(), *line, hint.as_deref())),
            _ => None,
        }
    }
}

impl fmt::Display for PdfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PdfError::Compile(msgs) => write!(f, "PDF template error: {}", msgs.join("; ")),
            PdfError::Pdf(m) => write!(f, "PDF export error: {m}"),
            PdfError::Invalid(m) => write!(f, "invalid input: {m}"),
            PdfError::PdfEdit(m) => write!(f, "PDF edit error: {m}"),
            PdfError::Template {
                message,
                line,
                hint,
            } => {
                write!(f, "{message}")?;
                if let Some(line) = line {
                    write!(f, " (line {line})")?;
                }
                if let Some(hint) = hint {
                    write!(f, ". Did you mean {hint}?")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for PdfError {}
