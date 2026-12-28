#![forbid(unsafe_code)]
//! The sitesync library.
//!
//! It reads a site's manifest and rows, checks them against the manifest and
//! merges rows that readers wrote on a host into the files git holds. It
//! plans and carries out publishes, and reads rows, through host adapters:
//! separate programs the user chooses. It uses the Rust standard library
//! alone, opens no network connection and reads no environment variable.
//! It never reads the clock; the one timer it reads is the monotonic time
//! limit on an adapter (see `adapter::run`).

/// The version of this library.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod adapter;
pub mod agent;
pub mod backup;
pub mod data_root;
pub mod digest;
pub mod export;
pub mod files;
pub mod fit;
pub mod git;
pub mod json;
pub mod manifest;
pub mod media;
pub mod merge;
pub mod protocol;
pub mod publish;
pub mod record;
pub mod restore;
pub mod restore_apply;
pub mod restore_plan;
pub mod schema;
pub mod site;
pub mod stamp;
pub mod store;
pub mod sync;
pub mod text;
