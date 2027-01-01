//! Minimal stand-in for the real `anyhow` crate.

use std::fmt;

#[derive(Debug)]
pub struct Error;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "anyhow error")
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
