//! Errors from license verification.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// File could not be parsed as a license.
    Malformed,
    /// Signature does not verify against the built-in public key.
    BadSignature,
    /// The license names a feature this build doesn't know.
    UnknownFeature,
    /// Hardware binding does not match this machine.
    WrongMachine,
    /// The license is valid but expired.
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    pub message: String,
}

impl Error {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
