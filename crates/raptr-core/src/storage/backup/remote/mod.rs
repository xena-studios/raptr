//! Backups at destinations: folders (an external drive, a NAS) and S3-compatible
//! storage (AWS S3, Backblaze B2, Cloudflare R2, Wasabi, MinIO), optionally encrypted
//! with a password.
//!
//! After each backup, the server's destinations get a copy in the background: only the
//! chunks they don't have yet, then the manifest. Each destination keeps its own
//! retention. A backup that's only at a destination is downloaded when it's restored.
//!
//! - [`store`]: the folder and S3 storage behind one small interface.
//! - [`crypto`]: password-derived keys and encrypted objects.
//! - [`repo`]: one server's backups at a destination, and their layout.
//! - [`destinations`]: the saved destinations; testing and saving one.
//! - [`sync`]: uploading, downloading, pruning and collecting there.
//! - [`copy`]: background copies, their progress, and what Raptr remembers.

pub(crate) mod copy;
pub(crate) mod crypto;
pub(crate) mod destinations;
pub(crate) mod repo;
pub(crate) mod store;
pub(crate) mod sync;

#[cfg(test)]
mod tests;
