//! What the fuzz targets in `fuzz/` call (feature `fuzzing`). Not an API: these wrap
//! crate-private parsers so the targets can reach them.

use std::path::Path;

use serde_json::Value;

/// `properties` rules: the text with `pairs` set.
pub fn edit_properties(text: &str, pairs: &[(&str, String)]) -> String {
    crate::minecraft::properties::apply(text, pairs)
}

/// The control API's request parser: `(id, method, params)` or the error reply.
pub fn parse_request(line: &[u8]) -> Result<(Value, String, Value), Value> {
    crate::integrations::control::parse_request(line)
}

/// A backup's zip entry name as a clean relative path, or `None` when it's unsafe.
pub fn backup_entry_path(name: &str) -> Option<String> {
    crate::storage::backup::clean_entry_path(Path::new(name))
}

/// A modpack (`.mrpack`) file path made safe to join onto the server folder.
pub fn modpack_path(path: &str) -> Option<std::path::PathBuf> {
    crate::minecraft::modpack::safe_path(path)
}

/// How downloads and imported servers are unpacked (a `.zip`, else a `.tar.gz`).
pub fn unpack_download(archive: &Path, dest: &Path) -> crate::Result<()> {
    crate::runtime::java::extract(archive, dest)
}
