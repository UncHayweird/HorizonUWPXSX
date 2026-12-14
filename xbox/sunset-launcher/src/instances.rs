//! Instances: separate game folders, each with its own mods, worlds, resource packs, shader packs
//! and options. The first is `LocalState\game` ("Main"); the others are `LocalState\instances\<name>`.
//! The host starts the one `LocalState\instance.txt` names (`xbox/uwp-host`, `Folders::game`), so
//! switching writes that file and restarts the app. The game data (`resources`) and logs (`home`)
//! are shared.
use std::fs;
use std::path::{Path, PathBuf};

/// The file in LocalState naming the instance to start; none or empty is Main.
pub const SELECTED: &str = "instance.txt";
/// The folder in LocalState that holds the instances other than Main.
pub const DIR: &str = "instances";
/// The first instance's name: its folder is `LocalState\game`.
pub const MAIN: &str = "Main";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instance {
    pub name: String,
    pub dir: PathBuf,
    /// The instance this game was started in.
    pub current: bool,
    pub mods: usize,
    pub worlds: usize,
}

/// Whether `name` can name an instance's folder: letters, digits, spaces, `-` and `_`, at most 32,
/// not starting or ending with a space. The host checks the same.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name.trim() == name
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
}

/// LocalState, found from the folder the game runs in (`game` or `instances\<name>`).
pub fn state_dir(game_dir: &Path) -> PathBuf {
    let parent = game_dir.parent().unwrap_or(game_dir);
    if parent.file_name().is_some_and(|n| n == DIR) {
        parent.parent().unwrap_or(parent).to_owned()
    } else {
        parent.to_owned()
    }
}

/// The folder of instance `name`.
pub fn dir_of(state: &Path, name: &str) -> PathBuf {
    if name == MAIN { state.join("game") } else { state.join(DIR).join(name) }
}

/// Main, then the others by name, each with what it holds.
pub fn list(state: &Path, game_dir: &Path) -> Vec<Instance> {
    let mut names: Vec<String> = fs::read_dir(state.join(DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| valid_name(n) && n != MAIN)
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.insert(0, MAIN.to_owned());
    names
        .into_iter()
        .map(|name| {
            let dir = dir_of(state, &name);
            Instance {
                current: same(&dir, game_dir),
                mods: count(&dir.join("horizon-mods"), |p| {
                    p.extension().is_some_and(|e| e == "hmod")
                }) + count(&dir.join("horizon-native-mods"), |p| {
                    p.extension().is_some_and(|e| e == "hmod")
                }),
                worlds: count(&dir.join("saves"), |p| p.is_dir()),
                name,
                dir,
            }
        })
        .collect()
}

fn same(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn count(dir: &Path, keep: impl Fn(&Path) -> bool) -> usize {
    fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| keep(&e.path())).count()
}

/// Makes a new instance, "Instance 2" or the next free number, with a copy of `options_from`'s
/// `options.txt` (so the controls and screen settings carry over) and no mods or worlds.
pub fn create(state: &Path, options_from: &Path) -> Result<String, String> {
    let name = (2..1000)
        .map(|n| format!("Instance {n}"))
        .find(|n| !dir_of(state, n).exists())
        .ok_or("too many instances")?;
    let dir = dir_of(state, &name);
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let options = options_from.join("options.txt");
    if options.is_file() {
        fs::copy(&options, dir.join("options.txt")).map_err(|e| format!("options.txt: {e}"))?;
    }
    Ok(name)
}

/// Deletes instance `name` and everything in it. Main and the running instance can't go.
pub fn delete(state: &Path, game_dir: &Path, name: &str) -> Result<(), String> {
    if name == MAIN || !valid_name(name) {
        return Err(format!("{name} can't be deleted"));
    }
    let dir = dir_of(state, name);
    if same(&dir, game_dir) {
        return Err("the running instance can't be deleted: switch to another first".into());
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if selected(state).as_deref() == Some(name) {
        select(state, MAIN)?;
    }
    Ok(())
}

/// The instance `instance.txt` names, if it is a valid one.
pub fn selected(state: &Path) -> Option<String> {
    let text = fs::read_to_string(state.join(SELECTED)).ok()?;
    let name = text.trim();
    (valid_name(name) && name != MAIN).then(|| name.to_owned())
}

/// Makes `name` the instance the next start opens.
pub fn select(state: &Path, name: &str) -> Result<(), String> {
    let path = state.join(SELECTED);
    let result = if name == MAIN {
        match fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else if valid_name(name) && dir_of(state, name).is_dir() {
        fs::write(&path, name)
    } else {
        return Err(format!("there is no instance {name}"));
    };
    result.map_err(|e| format!("{}: {e}", path.display()))
}
