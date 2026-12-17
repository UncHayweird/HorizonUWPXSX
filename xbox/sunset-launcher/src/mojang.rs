//! The pinned game files from Mojang's own servers, for the console to prepare its own game data
//! (unofficial Xbox port). Written for Sunset after Horizon's PC launcher (`launcher/src/mojang.rs`,
//! LGPL): the same pins (`horizon/research-lock.json`), the official launcher's layout, and the
//! same rule that only an owner of Minecraft: Java Edition gets the files ([`Owned`]).
//!
//! Files go only to the console's own LocalState, each checked by the SHA-1 Mojang lists for it
//! (and the jars by the pins). A file already there with the right SHA-1 isn't fetched again, so
//! a stopped download goes on where it was.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;
use sha1::{Digest, Sha1};

use crate::account::Owned;

/// Horizon's pins: the game version, its version JSON and jars, the Java it needs.
pub const RESEARCH_LOCK: &str = include_str!("../../../horizon/research-lock.json");

/// The only hosts game files come from (Mojang's), all over https.
const HOSTS: &[&str] = &[
    "piston-meta.mojang.com",
    "piston-data.mojang.com",
    "libraries.minecraft.net",
    "resources.download.minecraft.net",
];

/// The largest file Sunset takes from Mojang (the jars are tens of MB).
const MAX: u64 = 512 << 20;

/// The pins from research-lock.json's `minecraft`.
pub struct Pins {
    pub version: String,
    pub manifest_sha1: String,
    pub client_sha1: String,
    pub server_sha1: String,
}

impl Pins {
    pub fn read() -> Result<Self, String> {
        let lock: Value = serde_json::from_str(RESEARCH_LOCK).map_err(|e| e.to_string())?;
        let game = lock.get("minecraft").ok_or("research-lock.json has no minecraft")?;
        let field = |key: &str| {
            game.get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("research-lock.json has no minecraft {key}"))
        };
        let version = field("version")?;
        if version.is_empty()
            || !version.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || version.starts_with('.')
        {
            return Err("research-lock.json names an unsafe version".into());
        }
        Ok(Self {
            version,
            manifest_sha1: field("manifest_sha1")?,
            client_sha1: field("client_sha1")?,
            server_sha1: field("server_sha1")?,
        })
    }
}

/// Where the files go: the official launcher's layout under `minecraft`, which horizon-prepare
/// reads as a launcher folder (`--minecraft-dir`), and the server jar beside it.
pub struct Layout {
    pub minecraft: PathBuf,
}

impl Layout {
    pub fn version_json(&self, v: &str) -> PathBuf {
        self.minecraft.join("versions").join(v).join(format!("{v}.json"))
    }
    pub fn client_jar(&self, v: &str) -> PathBuf {
        self.minecraft.join("versions").join(v).join(format!("{v}.jar"))
    }
    pub fn server_jar(&self, v: &str) -> PathBuf {
        self.minecraft.join("server-jars").join(format!("{v}.jar"))
    }
    pub fn libraries(&self) -> PathBuf {
        self.minecraft.join("libraries")
    }
}

/// How far the download is, for the launcher to show.
#[derive(Default)]
pub struct Progress {
    pub current: Mutex<String>,
    /// Files checked or fetched so far, of `files`.
    pub done_files: AtomicU64,
    pub files: AtomicU64,
    /// Bytes fetched this time (files already there count nothing).
    pub bytes: AtomicU64,
}

impl Progress {
    pub fn line(&self) -> String {
        let name = self.current.lock().unwrap_or_else(|e| e.into_inner()).clone();
        format!(
            "Downloading from Mojang: file {} of {} ({} MB), {name}",
            self.done_files.load(Ordering::Relaxed),
            self.files.load(Ordering::Relaxed),
            self.bytes.load(Ordering::Relaxed) / 1_000_000,
        )
    }
}

/// One file to have: where from, where to, its SHA-1 and size.
struct Wanted {
    url: String,
    path: PathBuf,
    sha1: String,
    size: Option<u64>,
    name: String,
}

/// Whether `url` is https on one of Mojang's [`HOSTS`].
fn mojang_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    HOSTS.contains(&host)
}

/// The version JSON, client jar, server jar and the client's libraries for this OS, into
/// `layout`. What's there and right is kept. Blocking; `_owner` is the proof of ownership.
pub fn download(_owner: &Owned, layout: &Layout, progress: &Progress) -> Result<(), String> {
    let pins = Pins::read()?;
    let v = &pins.version;
    let json_path = layout.version_json(v);
    let json_url =
        format!("https://piston-meta.mojang.com/v1/packages/{}/{v}.json", pins.manifest_sha1);
    progress.files.store(1, Ordering::Relaxed);
    fetch(
        &Wanted {
            url: json_url,
            path: json_path.clone(),
            sha1: pins.manifest_sha1.clone(),
            size: None,
            name: format!("{v}.json"),
        },
        progress,
    )?;
    let text =
        std::fs::read_to_string(&json_path).map_err(|e| format!("{}: {e}", json_path.display()))?;
    let manifest: Value = serde_json::from_str(&text).map_err(|e| format!("{v}.json: {e}"))?;

    let mut wanted = Vec::new();
    for (key, sha1, path) in [
        ("client", &pins.client_sha1, layout.client_jar(v)),
        ("server", &pins.server_sha1, layout.server_jar(v)),
    ] {
        let d = manifest
            .get("downloads")
            .and_then(|d| d.get(key))
            .ok_or_else(|| format!("{v}.json has no {key} download"))?;
        let listed = d.get("sha1").and_then(Value::as_str).unwrap_or("");
        if !listed.eq_ignore_ascii_case(sha1) {
            return Err(format!("{v}.json lists a {key} jar that isn't the pinned one"));
        }
        wanted.push(Wanted {
            url: d.get("url").and_then(Value::as_str).unwrap_or("").to_owned(),
            path,
            sha1: sha1.clone(),
            size: d.get("size").and_then(Value::as_u64),
            name: format!("the {key} jar"),
        });
    }
    // The libraries the official launcher installs on this OS, chosen by horizon-prepare's own
    // rules, so the import finds each one it looks for.
    let listed = horizon_prepare::pyjson::loads(&text)?;
    for (name, artifact) in horizon_prepare::artifacts::client_library_artifacts(&listed)? {
        let field = |k: &str| artifact.get(k).and_then(|v| v.as_str()).unwrap_or("");
        let relative = field("path");
        if relative.is_empty()
            || relative.starts_with(['/', '\\'])
            || relative
                .split(['/', '\\'])
                .any(|p| p.is_empty() || p == "." || p == ".." || p.contains(':'))
        {
            return Err(format!("{name} has an unsafe path"));
        }
        wanted.push(Wanted {
            url: field("url").to_owned(),
            path: layout.libraries().join(relative),
            sha1: field("sha1").to_owned(),
            size: artifact.get("size").and_then(|v| v.as_i64()).and_then(|n| u64::try_from(n).ok()),
            name: name.to_owned(),
        });
    }
    progress.files.store(1 + wanted.len() as u64, Ordering::Relaxed);
    for want in &wanted {
        fetch(want, progress)?;
    }
    Ok(())
}

/// The SHA-1 of the file at `path`, if it can be read.
fn file_sha1(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha1::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Has `want` at its path: kept when its SHA-1 is right, else fetched beside it, checked, and
/// moved into place, so a cut-off or wrong download never looks like the file. Two tries.
fn fetch(want: &Wanted, progress: &Progress) -> Result<(), String> {
    *progress.current.lock().unwrap_or_else(|e| e.into_inner()) = want.name.clone();
    if want.sha1.len() != 40 || !want.sha1.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{}: no SHA-1 listed", want.name));
    }
    if file_sha1(&want.path).is_some_and(|s| s.eq_ignore_ascii_case(&want.sha1)) {
        progress.done_files.fetch_add(1, Ordering::Relaxed);
        return Ok(());
    }
    if !mojang_url(&want.url) {
        return Err(format!("{}: {} isn't one of Mojang's addresses", want.name, want.url));
    }
    let mut last = String::new();
    for _ in 0..2 {
        match fetch_once(want, progress) {
            Ok(()) => {
                progress.done_files.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            }
            Err(e) => last = e,
        }
    }
    Err(format!("{}: {last}", want.name))
}

fn fetch_once(want: &Wanted, progress: &Progress) -> Result<(), String> {
    let dir = want.path.parent().ok_or("no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let part = want.path.with_extension("partial");
    let saved = (|| {
        let (mut body, _) = crate::registry::open(&want.url)?;
        let mut file =
            std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        let mut hasher = Sha1::new();
        let mut buf = vec![0u8; 1 << 16];
        let mut size = 0u64;
        loop {
            let n = body.read(&mut buf).map_err(|e| format!("the download was cut off: {e}"))?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > MAX {
                return Err("larger than any game file".to_owned());
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| format!("{}: {e}", part.display()))?;
            progress.bytes.fetch_add(n as u64, Ordering::Relaxed);
        }
        file.sync_all().map_err(|e| format!("{}: {e}", part.display()))?;
        drop(file);
        if want.size.is_some_and(|listed| listed != size) {
            return Err(format!("{size} bytes, not the {} listed", want.size.unwrap_or(0)));
        }
        if !hex(&hasher.finalize()).eq_ignore_ascii_case(&want.sha1) {
            return Err("its SHA-1 isn't the one listed".to_owned());
        }
        let _ = std::fs::remove_file(&want.path);
        std::fs::rename(&part, &want.path).map_err(|e| format!("{}: {e}", want.path.display()))
    })();
    if saved.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mojang_https_addresses_are_used() {
        assert!(mojang_url("https://piston-data.mojang.com/v1/objects/abc/client.jar"));
        assert!(mojang_url("https://libraries.minecraft.net/a/b.jar"));
        assert!(!mojang_url("http://piston-data.mojang.com/v1/objects/abc/client.jar"));
        assert!(!mojang_url("https://piston-data.mojang.com.evil.test/x.jar"));
        assert!(!mojang_url("https://example.com/piston-data.mojang.com/x.jar"));
    }

    #[test]
    fn the_pins_are_horizons() {
        let pins = Pins::read().unwrap();
        assert_eq!(pins.client_sha1.len(), 40);
        assert_eq!(pins.server_sha1.len(), 40);
        assert!(!pins.version.is_empty());
    }
}
