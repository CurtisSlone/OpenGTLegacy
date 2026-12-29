//! The renderer's error.

use std::fmt;

/// A renderer error. Library calls return these; nothing in the renderer panics on bad input.
#[derive(Debug, Clone)]
pub enum RenderError {
    /// No adapter could be opened (each adapter tried, with why it failed).
    NoAdapter(String),
    /// The device or a window surface could not be made or used.
    Device(String),
    /// Bad input: an unknown id, an index out of range, an empty or mis-sized image.
    Invalid(String),
    /// The GPU API reported an error (validation, out of memory) for a call.
    Gpu(String),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::NoAdapter(s) => write!(f, "no adapter: {s}"),
            RenderError::Device(s) => write!(f, "device: {s}"),
            RenderError::Invalid(s) => write!(f, "invalid input: {s}"),
            RenderError::Gpu(s) => write!(f, "gpu: {s}"),
        }
    }
}

impl std::error::Error for RenderError {}
