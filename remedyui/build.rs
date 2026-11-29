//! Packs the shipped catalogs (`../src/i18n/messages` and `../src/i18n/content`) into one
//! compressed file per language, so the web app and this one read the same source.
//! Each pack is the files' bytes, each after its length (u32, little endian), deflated.

use std::path::PathBuf;

const LOCALES: [&str; 11] = ["en", "es", "fr", "de", "pt-BR", "it", "ru", "pl", "ja", "ko", "zh-CN"];
/// In the order the web app merges them (later files win).
const CONTENT: [&str; 7] = ["lessons-1", "lessons-2", "lessons-3", "lessons-4", "wiki", "library", "coach"];

fn main() {
    let i18n = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../src/i18n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed={}", i18n.join("messages").display());
    println!("cargo:rerun-if-changed={}", i18n.join("content").display());
    for id in LOCALES {
        let mut files = vec![i18n.join("messages").join(format!("{id}.json"))];
        if id != "en" {
            files.extend(
                CONTENT.iter().map(|name| i18n.join("content").join(id).join(format!("{name}.json"))),
            );
        }
        let mut pack = Vec::new();
        for file in files {
            println!("cargo:rerun-if-changed={}", file.display());
            // A missing file is an empty catalog, as the web app's loader treats it.
            let bytes = std::fs::read(&file).unwrap_or_default();
            pack.extend_from_slice(&u32::try_from(bytes.len()).unwrap().to_le_bytes());
            pack.extend_from_slice(&bytes);
        }
        let packed = miniz_oxide::deflate::compress_to_vec(&pack, 9);
        std::fs::write(out.join(format!("i18n-{id}.bin")), packed).unwrap();
    }
}
