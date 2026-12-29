//! The converter's error.

use std::fmt;

use engine_render::RenderError;
use ovol::models::records::RecordError;

/// A conversion error: the record could not be read, is missing, does not hold together, or the renderer refused.
#[derive(Debug)]
pub enum DrawError {
    /// No such record under the root.
    Missing(String),
    /// The record could not be read (I/O, check, kind, version, decode).
    Record(String, RecordError),
    /// The record's drawing data does not hold together (an index past its table).
    Invalid(String),
    /// The renderer refused a resource.
    Render(RenderError),
}

impl fmt::Display for DrawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DrawError::Missing(s) => write!(f, "missing: {s}"),
            DrawError::Record(k, e) => write!(f, "record {k}: {e}"),
            DrawError::Invalid(s) => write!(f, "invalid record: {s}"),
            DrawError::Render(e) => write!(f, "renderer: {e}"),
        }
    }
}

impl std::error::Error for DrawError {}

impl From<RenderError> for DrawError {
    fn from(e: RenderError) -> Self {
        DrawError::Render(e)
    }
}
