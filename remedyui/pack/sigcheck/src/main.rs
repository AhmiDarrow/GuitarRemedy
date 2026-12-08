//! sigcheck <tauri.conf.json> <latest.json> <folder>
//!
//! Fails unless every `<file>.sig` in `<folder>` and every update entry in `latest.json` holds
//! for both updaters, with the public key GuitarRemedy 0.3.x ships:
//! - Tauri 0.3.x: base64 key text, base64 signature, legacy signatures allowed;
//!   `version` semver, `pub_date` RFC 3339, `platforms["windows-x86_64-nsis"]` or `["windows-x86_64"]`.
//! - GuitarRemedy 1.x and 2.x: the key's base64 line, prehashed signatures only, plus `sha256`
//!   and `size`; 2.x also wants the signature's trusted comment to name the version.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use minisign_verify::{PublicKey, Signature};
use sha2::Digest as _;
use std::path::Path;

/// Every platform a release has shipped: one missing here leaves its installs without updates.
const PLATFORMS: [&str; 5] =
    ["windows-x86_64-nsis", "windows-x86_64", "android-aarch64", "android-armv7", "linux-x86_64"];

fn text_of_base64(s: &str) -> Result<String, String> {
    let bytes = STANDARD.decode(s.trim()).map_err(|e| format!("base64: {e}"))?;
    String::from_utf8(bytes).map_err(|e| format!("utf-8: {e}"))
}

struct Keys {
    tauri: PublicKey,
    remedy: PublicKey,
}

impl Keys {
    /// `sig` is the minisign signature text.
    fn verify(&self, data: &[u8], sig: &str) -> Result<(), String> {
        if !sig.starts_with("untrusted comment:") {
            return Err("not minisign signature text".into());
        }
        let sig = Signature::decode(sig).map_err(|e| format!("signature: {e}"))?;
        self.tauri.verify(data, &sig, true).map_err(|e| format!("Tauri check: {e}"))?;
        self.remedy.verify(data, &sig, false).map_err(|e| format!("1.x check: {e}"))
    }
}

fn run(conf: &Path, feed: &Path, dir: &Path) -> Result<usize, String> {
    let read = |p: &Path| std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()));
    let conf: serde_json::Value = serde_json::from_str(&read(conf)?).map_err(|e| e.to_string())?;
    let pubkey = conf["plugins"]["updater"]["pubkey"].as_str().ok_or("no plugins.updater.pubkey")?;
    let key_text = text_of_base64(pubkey)?;
    let line = key_text.lines().nth(1).ok_or("public key has no key line")?;
    let keys = Keys {
        tauri: PublicKey::decode(&key_text).map_err(|e| format!("public key: {e}"))?,
        remedy: PublicKey::from_base64(line.trim()).map_err(|e| format!("public key: {e}"))?,
    };

    let mut checked = 0;
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let Some(data_path) = path.to_str().and_then(|p| p.strip_suffix(".sig")) else { continue };
        let data = std::fs::read(data_path).map_err(|e| format!("{data_path}: {e}"))?;
        keys.verify(&data, &read(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        checked += 1;
    }

    let feed: serde_json::Value = serde_json::from_str(&read(feed)?).map_err(|e| format!("latest.json: {e}"))?;
    let version = feed["version"].as_str().ok_or("latest.json: no version")?;
    semver::Version::parse(version.trim_start_matches('v')).map_err(|e| format!("version {version}: {e}"))?;
    let date = feed["pub_date"].as_str().ok_or("latest.json: no pub_date")?;
    // RFC 3339 in the one form latest_json.py writes: 2026-11-29T12:00:00Z.
    let shape = date.len() == 20
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            19 => b == b'Z',
            _ => b.is_ascii_digit(),
        });
    if !shape {
        return Err(format!("pub_date {date} is not RFC 3339 (YYYY-MM-DDTHH:MM:SSZ)"));
    }
    // Tauri reads a document with a top-level url and signature as one platform-less entry.
    if feed.get("signature").is_some() {
        return Err("latest.json: a top-level signature makes Tauri ignore platforms".into());
    }
    for key in PLATFORMS {
        let bad = |e: String| format!("latest.json {key}: {e}");
        let e = &feed["platforms"][key];
        let url = e["url"].as_str().ok_or_else(|| bad("no url".into()))?;
        let name = url.rsplit('/').next().unwrap_or_default();
        let data = std::fs::read(dir.join(name)).map_err(|err| bad(format!("{name}: {err}")))?;
        let sig = text_of_base64(e["signature"].as_str().ok_or_else(|| bad("no signature".into()))?).map_err(bad)?;
        if sig != read(&dir.join(format!("{name}.sig")))? {
            return Err(bad(format!("signature is not {name}.sig")));
        }
        keys.verify(&data, &sig).map_err(bad)?;
        // 2.x refuses a signature that does not say which version it signed (`version:<v>`, or
        // the signed file's name, which holds it).
        let comment = Signature::decode(&sig).map_err(|e| bad(e.to_string()))?.trusted_comment().to_owned();
        if !comment.contains(version.trim_start_matches('v')) {
            return Err(bad(format!("the trusted comment does not name {version}: {comment}")));
        }
        let sha: String = sha2::Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        if e["sha256"].as_str() != Some(sha.as_str()) {
            return Err(bad("sha256 does not match".into()));
        }
        if e["size"].as_u64() != Some(data.len() as u64) {
            return Err(bad("size does not match".into()));
        }
        println!("ok   {key}: {name}");
    }
    Ok(checked)
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [conf, feed, dir] = a.as_slice() else {
        eprintln!("usage: sigcheck <tauri.conf.json> <latest.json> <folder>");
        std::process::exit(2);
    };
    match run(Path::new(conf), Path::new(feed), Path::new(dir)) {
        Ok(n) => println!("ok   {n} signatures"),
        Err(e) => {
            eprintln!("sigcheck: {e}");
            std::process::exit(1);
        }
    }
}
