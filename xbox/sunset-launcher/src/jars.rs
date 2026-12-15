//! The original Java jars mods need (`[[jar]]` in `horizon-mod.toml`): a layer of assets and data
//! that Horizon reads, and never runs, from the exact file each mod pins by its SHA-512. Horizon
//! won't start with a built-in mod whose jar isn't in its jar folder (`<home>/jars/<sha512>.jar`)
//! and refuses a content mod without one. A PC launcher downloads them from Modrinth by their
//! hash. The console does the same at PLAY, before the game starts, with [`LISTED`] for jars
//! Modrinth doesn't have: Sunset's list of their publishers' own downloads. Every file is checked
//! against the hash its mod pins before it is kept, so only that exact file is ever used.
use horizon_mod_package::manifest::Manifest;
use sha2::{Digest, Sha512};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// A jar Modrinth doesn't have, at its publisher's own address.
pub struct Listed {
    pub id: &'static str,
    pub version: &'static str,
    /// The exact file's SHA-512, as the mods needing it pin it.
    pub sha512: &'static str,
    pub url: &'static str,
    /// Who publishes it there.
    pub from: &'static str,
}

/// Sunset's list of jars Modrinth doesn't have.
pub const LISTED: &[Listed] = &[Listed {
    id: "zhnarrator_de",
    version: "0.6.2+mc26.3",
    sha512: "3ac6188ef91006ec1e5cd5ce4319a3e4a21d8fe17d39a13a6938226f13f9edb5b0727b1d37ae97be713616b956279b6d45a56bfbc684bc854d99af60108403b1",
    url: "https://github.com/Larenlearn/learn-or-die/releases/download/v0.6.2/learn-or-die-german-0.6.2%2Bmc26.3.jar",
    from: "Learn or Die's official release",
}];

/// The largest jar the console downloads.
pub const MAX: u64 = 1 << 30;

/// Where Modrinth answers which files have these hashes.
pub const MODRINTH: &str = "https://api.modrinth.com/v2/version_files";

/// A jar the switched-on mods need that the jar folder doesn't hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Needed {
    pub id: String,
    pub version: String,
    pub sha512: String,
    /// The names of the mods that need it.
    pub owners: Vec<String>,
}

impl Needed {
    fn owners(&self) -> String {
        self.owners.join(", ")
    }
}

/// The jars `mods` (each a mod's name and manifest) need that `store` doesn't hold, each once.
pub fn missing<'a>(
    store: &Path,
    mods: impl IntoIterator<Item = (&'a str, &'a Manifest)>,
) -> Vec<Needed> {
    let mut out: Vec<Needed> = Vec::new();
    for (name, manifest) in mods {
        for jar in manifest
            .jar
            .iter()
            .filter(|jar| !jar.cache_path(store).is_file())
        {
            match out.iter_mut().find(|n| n.sha512 == jar.sha512()) {
                Some(n) if !n.owners.iter().any(|o| o == name) => n.owners.push(name.to_owned()),
                Some(_) => {}
                None => out.push(Needed {
                    id: jar.id().to_owned(),
                    version: jar.version().to_owned(),
                    sha512: jar.sha512().to_owned(),
                    owners: vec![name.to_owned()],
                }),
            }
        }
    }
    out
}

/// Sunset's listed download of the jar with this SHA-512.
pub fn listed(sha512: &str) -> Option<&'static Listed> {
    LISTED
        .iter()
        .find(|l| l.sha512.eq_ignore_ascii_case(sha512))
}

/// The body that asks Modrinth ([`MODRINTH`]) for the files with these SHA-512s.
pub fn modrinth_query(hashes: &[&str]) -> String {
    serde_json::json!({ "hashes": hashes, "algorithm": "sha512" }).to_string()
}

/// From Modrinth's answer to [`modrinth_query`] (each asked hash to the version holding it), the
/// https address of each file whose own SHA-512 is the hash asked for, by that hash in lowercase.
pub fn modrinth_urls(answer: &str) -> Result<BTreeMap<String, String>, String> {
    let value: serde_json::Value =
        serde_json::from_str(answer).map_err(|e| format!("Modrinth's answer: {e}"))?;
    let versions = value
        .as_object()
        .ok_or("Modrinth's answer isn't a list of versions")?;
    let mut out = BTreeMap::new();
    for (hash, version) in versions {
        let file = version
            .get("files")
            .and_then(|files| files.as_array())
            .into_iter()
            .flatten()
            .find(|file| {
                file.pointer("/hashes/sha512")
                    .and_then(|h| h.as_str())
                    .is_some_and(|h| h.eq_ignore_ascii_case(hash))
            });
        let url = file.and_then(|f| f.get("url")).and_then(|u| u.as_str());
        if let Some(url) = url.filter(|u| u.starts_with("https://")) {
            out.insert(hash.to_ascii_lowercase(), url.to_owned());
        }
    }
    Ok(out)
}

/// Where each jar comes from: Sunset's list, else Modrinth (`post` sends a JSON body to an https
/// address and returns the answer; it is asked only for jars the list lacks). The first jar with
/// neither is the error.
pub fn sources(
    needed: &[Needed],
    post: impl Fn(&str, &str) -> Result<String, String>,
) -> Result<Vec<(Needed, String)>, String> {
    let unlisted: Vec<&str> = needed
        .iter()
        .filter(|n| listed(&n.sha512).is_none())
        .map(|n| n.sha512.as_str())
        .collect();
    let found = if unlisted.is_empty() {
        BTreeMap::new()
    } else {
        post(MODRINTH, &modrinth_query(&unlisted))
            .and_then(|answer| modrinth_urls(&answer))
            .map_err(|why| format!("Couldn't ask Modrinth for the files mods need: {why}"))?
    };
    needed
        .iter()
        .map(|n| {
            let url = listed(&n.sha512)
                .map(|l| l.url.to_owned())
                .or_else(|| found.get(&n.sha512.to_ascii_lowercase()).cloned());
            url.map(|url| (n.clone(), url)).ok_or_else(|| {
                format!(
                    "{} needs the original {} {} jar, which isn't on Modrinth or in Sunset's \
                     list of downloads",
                    n.owners(),
                    n.id,
                    n.version
                )
            })
        })
        .collect()
}

/// How far a download is, for the launcher to show while it runs.
#[derive(Default)]
pub struct Progress {
    /// The names of the mods whose jar is downloading.
    pub current: Mutex<String>,
    /// Bytes of it received so far.
    pub done: AtomicU64,
    /// Its size, when the host said (0 when not).
    pub total: AtomicU64,
}

impl Progress {
    /// A line such as `Getting Learn or Die's file: 45 of 116 MB`.
    pub fn line(&self) -> String {
        let name = self
            .current
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mb = |bytes: u64| bytes / 1_000_000;
        let (done, total) = (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        );
        match total {
            0 => format!("Getting the file {name} needs: {} MB", mb(done)),
            _ => format!(
                "Getting the file {name} needs: {} of {} MB",
                mb(done),
                mb(total)
            ),
        }
    }
}

/// Saves `body` as `store/<sha512>.jar` when its SHA-512 is `sha512`, counting bytes into
/// `progress`. It is written beside the jar first and moved into place once checked, so an
/// interrupted or wrong download never looks like the jar.
pub fn save_checked(
    mut body: impl Read,
    sha512: &str,
    store: &Path,
    progress: &Progress,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(store).map_err(|e| format!("{}: {e}", store.display()))?;
    let target = store.join(format!("{sha512}.jar"));
    let part = store.join(format!("{sha512}.part"));
    let saved = (|| {
        let mut file =
            std::fs::File::create(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        let mut hasher = Sha512::new();
        let mut buf = vec![0u8; 1 << 16];
        let mut size = 0u64;
        loop {
            let n = body
                .read(&mut buf)
                .map_err(|e| format!("the download was cut off: {e}"))?;
            if n == 0 {
                break;
            }
            size += n as u64;
            if size > MAX {
                return Err("the file is larger than any jar Sunset downloads".to_owned());
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n])
                .map_err(|e| format!("{}: {e}", part.display()))?;
            progress.done.fetch_add(n as u64, Ordering::Relaxed);
        }
        file.sync_all()
            .map_err(|e| format!("{}: {e}", part.display()))?;
        drop(file);
        let actual: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if !actual.eq_ignore_ascii_case(sha512) {
            return Err(
                "the file downloaded isn't the one the mod pins (its SHA-512 differs)".to_owned(),
            );
        }
        std::fs::rename(&part, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        Ok(target.clone())
    })();
    if saved.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    saved
}

/// Downloads each jar of `sources` into `store`. `open` starts reading an https address and gives
/// its length when the host says it. Stops at the first jar that fails, naming its mods.
pub fn fetch<R: Read>(
    sources: &[(Needed, String)],
    store: &Path,
    progress: &Progress,
    open: impl Fn(&str) -> Result<(R, Option<u64>), String>,
) -> Result<(), String> {
    for (n, url) in sources {
        *progress.current.lock().unwrap_or_else(|e| e.into_inner()) = n.owners();
        progress.done.store(0, Ordering::Relaxed);
        progress.total.store(0, Ordering::Relaxed);
        let failed = |why: String| {
            format!(
                "Couldn't get the original {} {} jar {} needs: {why}",
                n.id,
                n.version,
                n.owners()
            )
        };
        let (body, size) = open(url).map_err(failed)?;
        progress.total.store(size.unwrap_or(0), Ordering::Relaxed);
        save_checked(body, &n.sha512, store, progress).map_err(failed)?;
    }
    Ok(())
}

/// What PLAY does before the game starts: finds and downloads each of `needed` into `store`,
/// over the network ([`crate::registry`]'s https client). Returns how many it saved.
pub fn get_all(needed: &[Needed], store: &Path, progress: &Progress) -> Result<usize, String> {
    let sources = sources(needed, crate::registry::post_json)?;
    fetch(&sources, store, progress, crate::registry::open)?;
    Ok(sources.len())
}
