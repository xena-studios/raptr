//! Raptr's engine. It has no UI dependencies: the desktop app and the CLI are
//! both thin layers over [`Core`].
//!
//! Everything async runs on a tokio runtime that [`Core`] owns, so callers can use any
//! executor. Public async methods spawn onto that runtime and await
//! the result, and state changes arrive as [`Event`]s on [`Core::events`].

pub mod blueprint;
pub mod catalog;
pub mod crash;
pub mod databases;
pub mod error;
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzzing;
pub mod integrations;
pub mod minecraft;
pub mod model;
pub mod protocol;
pub mod runtime;
pub mod schedules;
pub mod server;
pub mod storage;

pub use catalog::providers::GameVersion;
pub use catalog::recipe::Recipe;
pub use error::{Error, Result};
pub use model::*;
pub use server::Core;
pub use storage::backup::BackupInfo;

/// The User-Agent sent to every API Raptr talks to. PaperMC asks clients to
/// identify themselves.
pub const USER_AGENT: &str = concat!("raptr/", env!("CARGO_PKG_VERSION"), " (+https://raptr.dev)");
