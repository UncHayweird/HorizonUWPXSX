//! Resource packs and shader packs from Horizon's registry, for an instance: the steps of Horizon's
//! PC launcher (`launcher/src/browser/horizon.rs`, `install_version`) that apply to a pack. The
//! newest version this game loads, not taken down, downloaded beside the target, checked against
//! the index (size, SHA-256, the author's signature, the file's own check by kind:
//! `index::check_file`), then moved into `resourcepacks/` or `shaderpacks/`. The player picks
//! them in the game's own options.
use horizon_mod_package::index::{self, Index, Kind, Project, Version};
use std::fs;
use std::path::{Path, PathBuf};

use crate::registry::Get;

/// The Minecraft version this port's game is.
pub const GAME: &str = "26.3";

/// The pack folders, by what they hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Resource,
    Shader,
}

impl Folder {
    pub fn dir(self) -> &'static str {
        match self {
            Folder::Resource => "resourcepacks",
            Folder::Shader => "shaderpacks",
        }
    }

    /// The folder a registry project of `kind` goes to, if it is a pack.
    pub fn of(kind: &Kind) -> Option<Self> {
        match kind {
            Kind::ResourcePack => Some(Folder::Resource),
            Kind::Shader | Kind::ShaderPack => Some(Folder::Shader),
            _ => None,
        }
    }
}

/// The version of pack `p` this game installs.
pub fn installable<'a>(index: &Index, p: &'a Project) -> Option<&'a Version> {
    Folder::of(&p.kind)?;
    index.installable(p, GAME).filter(|v| index.revoked(&p.id, &v.file.sha256).is_none())
}

/// A file name the registry gives: one plain name, nothing that leaves the folder.
fn plain_name(name: &str) -> Option<&str> {
    let ok = !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && name.len() <= 128;
    ok.then_some(name)
}

/// Where version `v` of pack `p` goes in `game_dir`.
pub fn target(game_dir: &Path, p: &Project, v: &Version) -> Option<PathBuf> {
    let folder = Folder::of(&p.kind)?;
    Some(game_dir.join(folder.dir()).join(plain_name(&v.file.name)?))
}

/// Installs the newest version of pack `id` into `game_dir`. Returns its version.
pub fn install(index: &Index, game_dir: &Path, id: &str, get: Get) -> Result<String, String> {
    let p = index.project(id).ok_or_else(|| format!("{id} isn't in Horizon's registry"))?;
    let v = installable(index, p)
        .ok_or_else(|| format!("{} has no version this game can load", p.name))?;
    let target = target(game_dir, p, v).ok_or_else(|| format!("{}: bad file name", p.name))?;
    let _lock = horizon_mod_package::install_lock::lock_home(game_dir)
        .map_err(|e| format!("cannot lock {}: {e}", game_dir.display()))?;
    if target.exists() {
        return Ok(v.version.clone());
    }
    let dir = target.parent().expect("a pack has a folder");
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let bytes = get(&v.file.url, v.file.size)?;
    let part = dir.join(format!(".{}.part", v.file.name));
    fs::write(&part, &bytes).map_err(|e| format!("{}: {e}", part.display()))?;
    let checked = index::check_file(index, p, v, &part)
        .and_then(|_| fs::rename(&part, &target).map_err(|e| format!("{}: {e}", target.display())));
    if checked.is_err() {
        let _ = fs::remove_file(&part);
    }
    checked.map(|()| v.version.clone())
}

/// The packs in `game_dir`'s `folder`: files and unpacked folders, by name.
pub fn installed(game_dir: &Path, folder: Folder) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(game_dir.join(folder.dir()))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// Removes pack `name` (a file or an unpacked folder) from `game_dir`'s `folder`.
pub fn remove(game_dir: &Path, folder: Folder, name: &str) -> Result<(), String> {
    let name = plain_name(name).ok_or_else(|| format!("{name}: bad name"))?;
    let path = game_dir.join(folder.dir()).join(name);
    let gone = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
    gone.map_err(|e| format!("{}: {e}", path.display()))
}
