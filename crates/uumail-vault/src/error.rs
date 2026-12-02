//! Errors from the encrypted local-folder vault.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// The container file is missing, truncated, or has an unknown magic/version.
    InvalidContainer,
    /// The password (or key) did not unlock the vault key.
    WrongPassword,
    /// Authentication failed while reading a block: wrong key or tampered data.
    Corrupt,
    /// The requested block does not exist.
    NotFound,
    /// A write conflict, e.g. reusing a live block id.
    Conflict,
    /// An I/O error on the container file.
    Io(&'static str),
    /// Encryption, KDF, or compression failed (details are in `Error.message`).
    Crypto(&'static str),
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

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::new(ErrorKind::Io("io"), e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
