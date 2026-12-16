//! The UwUDocs client core: everything an app needs to talk to a UwUDocs server, without UI.
//! The mobile apps (Slint) and the web interface (uwudocs-wasm) share it.

#[cfg(feature = "http")]
mod client;
pub mod wire;

#[cfg(feature = "http")]
pub use client::{Area, Client, Document, Error};
