//! Packs the server library (`eggs/<category>/<name>/{egg-*.json, raptr.yaml,
//! icon.png}`) into one zstd-compressed blob that `library.rs` embeds. Each file is
//! stored as `u32 path length, path, u32 data length, data` (little endian), with
//! paths `<category>/<name>/egg.json`, `…/raptr.yaml` and `…/icon.png`.

use std::path::Path;

fn main() {
    let manifest = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let library = Path::new(&manifest).join("../../eggs");
    println!("cargo:rerun-if-changed={}", library.display());

    let mut packed = Vec::new();
    let mut add = |path: &str, data: &[u8]| {
        packed.extend_from_slice(&(path.len() as u32).to_le_bytes());
        packed.extend_from_slice(path.as_bytes());
        packed.extend_from_slice(&(data.len() as u32).to_le_bytes());
        packed.extend_from_slice(data);
    };
    let mut dirs = Vec::new();
    for category in sorted(&library) {
        if category.is_dir() {
            dirs.extend(sorted(&category).into_iter().filter(|d| d.is_dir()));
        }
    }
    for dir in dirs {
        let id = format!(
            "{}/{}",
            dir.parent().unwrap().file_name().unwrap().to_string_lossy(),
            dir.file_name().unwrap().to_string_lossy()
        );
        for file in sorted(&dir) {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let stored = if name.starts_with("egg-") && name.ends_with(".json") {
                "egg.json"
            } else if name == "raptr.yaml" || name == "icon.png" {
                &name
            } else {
                continue;
            };
            add(&format!("{id}/{stored}"), &std::fs::read(&file).unwrap());
        }
    }
    let compressed = zstd::encode_all(&packed[..], 19).unwrap();
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("library.bin.zst");
    std::fs::write(out, compressed).unwrap();
}

fn sorted(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut list: Vec<_> = std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    list.sort();
    list
}
