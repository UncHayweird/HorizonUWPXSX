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
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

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
    pub fn assets(&self) -> PathBuf {
        self.minecraft.join("assets")
    }
}

/// How many files the asset download fetches at once.
const AT_ONCE: usize = 8;

/// Tries for one file before it counts as failed.
const TRIES: u32 = 3;

/// After this many failed files the download stops (the connection is likely gone).
const GIVE_UP: u64 = 16;

/// How far the download is, for the launcher to show.
#[derive(Default)]
pub struct Progress {
    /// A download is under way: the launcher shows [`Progress::line`].
    pub active: AtomicBool,
    pub current: Mutex<String>,
    /// Files checked or fetched so far, of `files`.
    pub done_files: AtomicU64,
    pub files: AtomicU64,
    /// Bytes fetched this time (files already there count nothing).
    pub bytes: AtomicU64,
    /// Bytes of the files done (checked or fetched), of `total_bytes` (0 when not known).
    pub done_bytes: AtomicU64,
    pub total_bytes: AtomicU64,
}

impl Progress {
    /// Starts counting a new download of `files` files and `total_bytes` bytes.
    fn start(&self, files: u64, total_bytes: u64) {
        for counter in [&self.done_files, &self.bytes, &self.done_bytes] {
            counter.store(0, Ordering::Relaxed);
        }
        self.files.store(files, Ordering::Relaxed);
        self.total_bytes.store(total_bytes, Ordering::Relaxed);
        self.active.store(true, Ordering::Relaxed);
    }

    pub fn line(&self) -> String {
        let name = self.current.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let (done, total) =
            (self.done_bytes.load(Ordering::Relaxed), self.total_bytes.load(Ordering::Relaxed));
        let share = if total > 0 {
            format!("{}%, {} of {} MB", done * 100 / total, done / 1_000_000, total / 1_000_000)
        } else {
            format!("{} MB", self.bytes.load(Ordering::Relaxed) / 1_000_000)
        };
        format!(
            "Downloading from Mojang: {share}, file {} of {}, {name}",
            self.done_files.load(Ordering::Relaxed),
            self.files.load(Ordering::Relaxed),
        )
    }
}

/// What a download did.
#[derive(Debug, Default)]
pub struct Fetched {
    pub files: u64,
    /// Files already there and right.
    pub kept: u64,
    /// Bytes fetched this time.
    pub bytes: u64,
    pub seconds: u64,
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
    progress.start(1, 0);
    let fetched = fetch(
        &Wanted {
            url: json_url,
            path: json_path.clone(),
            sha1: pins.manifest_sha1.clone(),
            size: None,
            name: format!("{v}.json"),
        },
        progress,
    );
    if fetched.is_err() {
        progress.active.store(false, Ordering::Relaxed);
    }
    fetched?;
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
    progress
        .total_bytes
        .store(wanted.iter().filter_map(|w| w.size).sum::<u64>(), Ordering::Relaxed);
    progress.done_bytes.store(0, Ordering::Relaxed);
    let result = wanted.iter().try_for_each(|want| fetch(want, progress).map(drop));
    progress.active.store(false, Ordering::Relaxed);
    result
}

/// The asset index the pinned version JSON names, and the objects in it that horizon-prepare
/// copies (`horizon_prepare::indexed_asset_wanted`: sounds, the title panorama, fonts, the
/// built-in packs and the languages), into `layout`'s `assets` (the official launcher's
/// `indexes/` and `objects/`). [`AT_ONCE`] files at a time, each tried [`TRIES`] times; what's
/// there and right is kept, so a stopped download goes on where it was. Call after
/// [`download`], which fetches the version JSON. Blocking.
pub fn download_assets(
    _owner: &Owned,
    layout: &Layout,
    progress: &Progress,
) -> Result<Fetched, String> {
    let started = std::time::Instant::now();
    let pins = Pins::read()?;
    let v = &pins.version;
    let json_path = layout.version_json(v);
    // The version JSON is pinned: its asset index's SHA-1 pins the index, and the index each
    // object's.
    if !file_sha1(&json_path).is_some_and(|s| s.eq_ignore_ascii_case(&pins.manifest_sha1)) {
        return Err(format!("{v}.json isn't the pinned one: download the jars first"));
    }
    let text =
        std::fs::read_to_string(&json_path).map_err(|e| format!("{}: {e}", json_path.display()))?;
    let manifest: Value = serde_json::from_str(&text).map_err(|e| format!("{v}.json: {e}"))?;
    let info = manifest.get("assetIndex").ok_or_else(|| format!("{v}.json has no assetIndex"))?;
    let field = |key: &str| info.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    let id = field("id");
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)) {
        return Err(format!("{v}.json names an unsafe asset index {id:?}"));
    }
    let index = Wanted {
        url: field("url"),
        path: layout.assets().join("indexes").join(format!("{id}.json")),
        sha1: field("sha1"),
        size: info.get("size").and_then(Value::as_u64),
        name: format!("the asset index {id}"),
    };
    progress.start(1, index.size.unwrap_or(0));
    let fetched = fetch(&index, progress);
    if fetched.is_err() {
        progress.active.store(false, Ordering::Relaxed);
    }
    fetched?;
    let text = std::fs::read_to_string(&index.path)
        .map_err(|e| format!("{}: {e}", index.path.display()))?;
    let wanted = wanted_objects(&text, &layout.assets())?;

    let files = wanted.len() as u64;
    progress.start(files, wanted.iter().filter_map(|w| w.size).sum());
    let next = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::<String>::new());
    let failures = AtomicU64::new(0);
    let kept = AtomicU64::new(0);
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(wanted.len().max(1)) {
            scope.spawn(|| {
                loop {
                    if failures.load(Ordering::Relaxed) >= GIVE_UP {
                        return;
                    }
                    let Some(want) = wanted.get(next.fetch_add(1, Ordering::Relaxed)) else {
                        return;
                    };
                    match fetch(want, progress) {
                        Ok(true) => _ = kept.fetch_add(1, Ordering::Relaxed),
                        Ok(false) => {}
                        Err(why) => {
                            failures.fetch_add(1, Ordering::Relaxed);
                            failed.lock().unwrap_or_else(|e| e.into_inner()).push(why);
                        }
                    }
                }
            });
        }
    });
    progress.active.store(false, Ordering::Relaxed);
    let failed = failed.into_inner().unwrap_or_else(|e| e.into_inner());
    if let Some(first) = failed.first() {
        let stopped = if failed.len() as u64 >= GIVE_UP { " (stopped there)" } else { "" };
        return Err(format!(
            "{} of {files} asset files didn't download{stopped}; the first: {first}. Press it \
             again to go on where it stopped.",
            failed.len()
        ));
    }
    Ok(Fetched {
        files,
        kept: kept.into_inner(),
        bytes: progress.bytes.load(Ordering::Relaxed),
        seconds: started.elapsed().as_secs(),
    })
}

/// The objects of the asset index `text` that horizon-prepare copies, once each (several names
/// can share one object), with where they go in the asset store `assets`.
fn wanted_objects(text: &str, assets: &Path) -> Result<Vec<Wanted>, String> {
    let index: Value = serde_json::from_str(text).map_err(|e| format!("the asset index: {e}"))?;
    let objects =
        index.get("objects").and_then(Value::as_object).ok_or("the asset index has no objects")?;
    let mut seen = std::collections::HashSet::new();
    let mut wanted = Vec::new();
    for (name, info) in objects {
        if !horizon_prepare::indexed_asset_wanted(name) {
            continue;
        }
        let hash = info.get("hash").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("{name} has a bad hash in the asset index"));
        }
        let size = info
            .get("size")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("{name} has no size in the asset index"))?;
        if !seen.insert(hash.clone()) {
            continue;
        }
        wanted.push(Wanted {
            url: format!("https://resources.download.minecraft.net/{}/{hash}", &hash[..2]),
            path: assets.join("objects").join(&hash[..2]).join(&hash),
            sha1: hash,
            size: Some(size),
            name: name.clone(),
        });
    }
    if wanted.is_empty() {
        return Err("the asset index lists none of the files horizon-prepare copies".into());
    }
    Ok(wanted)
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

/// Has `want` at its path: kept when its SHA-1 is right (`Ok(true)`), else fetched beside it,
/// checked, and moved into place (`Ok(false)`), so a cut-off or wrong download never looks like
/// the file. [`TRIES`] tries, waiting a little longer after each.
fn fetch(want: &Wanted, progress: &Progress) -> Result<bool, String> {
    *progress.current.lock().unwrap_or_else(|e| e.into_inner()) = want.name.clone();
    if want.sha1.len() != 40 || !want.sha1.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("{}: no SHA-1 listed", want.name));
    }
    let done = |kept: bool| {
        progress.done_files.fetch_add(1, Ordering::Relaxed);
        let size =
            want.size.or_else(|| std::fs::metadata(&want.path).ok().map(|m| m.len())).unwrap_or(0);
        progress.done_bytes.fetch_add(size, Ordering::Relaxed);
        Ok(kept)
    };
    let right_size = want
        .size
        .is_none_or(|listed| std::fs::metadata(&want.path).is_ok_and(|m| m.len() == listed));
    if right_size && file_sha1(&want.path).is_some_and(|s| s.eq_ignore_ascii_case(&want.sha1)) {
        return done(true);
    }
    if !mojang_url(&want.url) {
        return Err(format!("{}: {} isn't one of Mojang's addresses", want.name, want.url));
    }
    let mut last = String::new();
    for attempt in 0..TRIES {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_secs(u64::from(attempt) * 2));
        }
        match fetch_once(want, progress) {
            Ok(()) => return done(false),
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
    fn the_asset_objects_are_the_ones_horizon_prepare_copies() {
        let a = "aa".repeat(20);
        let b = "bb".repeat(20);
        let c = "cc".repeat(20);
        let index = format!(
            r#"{{"objects": {{
                "minecraft/sounds/ambient/cave/cave1.ogg": {{"hash": "{a}", "size": 10}},
                "minecraft/sounds/ambient/cave/cave2.ogg": {{"hash": "{a}", "size": 10}},
                "minecraft/lang/fr_fr.json": {{"hash": "{b}", "size": 20}},
                "minecraft/textures/block/stone.png": {{"hash": "{c}", "size": 30}}
            }}}}"#
        );
        let wanted = wanted_objects(&index, Path::new("assets")).unwrap();
        let mut names: Vec<_> = wanted.iter().map(|w| w.sha1.as_str()).collect();
        names.sort();
        // The texture is in the client jar; a shared object is fetched once.
        assert_eq!(names, [a.as_str(), b.as_str()]);
        let lang = wanted.iter().find(|w| w.sha1 == b).unwrap();
        assert_eq!(lang.url, format!("https://resources.download.minecraft.net/bb/{b}"));
        assert_eq!(lang.path, Path::new("assets").join("objects").join("bb").join(&b));
        assert_eq!(lang.size, Some(20));
    }

    #[test]
    fn a_bad_asset_hash_is_refused() {
        let index = r#"{"objects": {"minecraft/lang/fr_fr.json": {"hash": "../../x", "size": 1}}}"#;
        assert!(wanted_objects(index, Path::new("assets")).is_err());
    }

    #[test]
    fn the_pins_are_horizons() {
        let pins = Pins::read().unwrap();
        assert_eq!(pins.client_sha1.len(), 40);
        assert_eq!(pins.server_sha1.len(), 40);
        assert!(!pins.version.is_empty());
    }
}
