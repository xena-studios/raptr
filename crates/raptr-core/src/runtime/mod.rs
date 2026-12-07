//! What a server runs on: the Native and Docker backends, the supervisor that owns a
//! running process, its CPU/memory stats, and what has to be downloaded first (Java,
//! SteamCMD, server archives).

pub mod archive;
pub(crate) mod awake;
pub(crate) mod backend;
pub mod docker;
pub mod download;
pub mod java;
pub(crate) mod stats;
pub mod steam;
pub(crate) mod supervisor;
