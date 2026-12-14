#![forbid(unsafe_code)]
//! The sitesync library.
//!
//! It reads a site's manifest and rows, checks them against the manifest and
//! merges rows that readers wrote on a host into the files git holds. It uses
//! the Rust standard library alone, opens no network connection, reads no
//! environment variable and never reads the clock.

/// The version of this library.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod digest;
pub mod json;
pub mod manifest;
pub mod merge;
pub mod site;
pub mod text;
