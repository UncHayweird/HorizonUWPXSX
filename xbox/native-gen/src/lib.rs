//! Compiling registry native mods into the console build. A UWP app cannot load a mod library,
//! so the build machine fetches the mods a build names, unpacks each one's source into
//! `xbox/native-mods/mods/<id>/`, points its SDK paths at this repository's Horizon, and names
//! it in the `sunset-native-mods` crate, which the game's UWP `main` hands to the mod host.
//! Each mod's package ships beside the game as `horizon-native-mods/<id>`.
//!
//! Only mods that use the mod API alone can be built this way. A mod that edits the game's own
//! code (`[[native.mixin]]` and the like) needs Horizon's PC launcher, which patches the game's
//! source first; it is left out with the reason.
use std::fs;
use std::path::Path;

use horizon_mod_package::manifest::Manifest;
use toml_edit::{DocumentMut, Item, TableLike};

/// Where a mod's `Cargo.toml` finds the mod API on a PC (`.horizon/sdk/api/crates/…`).
pub const SDK: &str = ".horizon/sdk/api/";
/// From `xbox/native-mods/mods/<id>/` back to the repository root.
pub const ROOT_FROM_MOD: &str = "../../../../";
/// The line in `xbox/native-mods/Cargo.toml` after which the chosen mods are listed.
pub const MARK: &str = "# native-gen: mods";

/// The mod ids in a list: separated by commas, spaces or lines, `#` starting a comment.
/// Each id once, in the order first given.
pub fn ids(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        for id in line.split(|c: char| c == ',' || c.is_whitespace()) {
            if !id.is_empty() && !out.iter().any(|o| o == id) {
                out.push(id.to_owned());
            }
        }
    }
    out
}

/// Why the mod `m` can't be compiled into the console build, from its manifest alone.
pub fn refusal(m: &Manifest) -> Option<String> {
    let Some(native) = &m.native else {
        return Some("isn't a native mod".into());
    };
    let edits = [
        (native.mixin.is_empty(), "[[native.mixin]]"),
        (native.module.is_empty(), "[[native.module]]"),
        (native.bridge.is_empty(), "[[native.bridge]]"),
        (native.state.is_empty(), "[[native.state]]"),
        (native.r#loop.is_empty(), "[[native.loop]]"),
        (m.internals.is_empty(), "[[internals]]"),
    ];
    edits.iter().find(|(none, _)| !none).map(|(_, table)| {
        format!(
            "it changes the game's own code ({table}), which only Horizon's PC launcher can build"
        )
    })
}

/// The required mods `m` names that aren't in `built`.
pub fn missing<'a>(m: &'a Manifest, built: &[&str]) -> Vec<&'a str> {
    m.dependencies
        .iter()
        .filter(|(id, d)| !d.details().optional && !built.contains(&id.as_str()))
        .map(|(id, _)| id.as_str())
        .collect()
}

/// A mod's `Cargo.toml` made to build inside this repository: its SDK paths point at Horizon
/// (`root` is the path back to the repository root), and what only a stand-alone build uses
/// (its own workspace, profiles, patches, a library type, dev-dependencies) is dropped. Returns
/// the package's name and the new text, or why the mod can't be built here.
pub fn adapt_cargo(text: &str, root: &str) -> Result<(String, String), String> {
    let mut doc: DocumentMut = text.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    let name = doc
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(Item::as_str)
        .ok_or("Cargo.toml has no package name")?
        .to_owned();
    for key in [
        "workspace",
        "profile",
        "patch",
        "replace",
        "dev-dependencies",
    ] {
        doc.remove(key);
    }
    if let Some(lib) = doc.get_mut("lib").and_then(Item::as_table_like_mut) {
        lib.remove("crate-type");
    }
    for key in ["dependencies", "build-dependencies"] {
        if let Some(deps) = doc.get_mut(key) {
            fix_deps(deps, root)?;
        }
    }
    if let Some(targets) = doc.get_mut("target").and_then(Item::as_table_like_mut) {
        for (_, target) in targets.iter_mut() {
            if let Some(target) = target.as_table_like_mut() {
                target.remove("dev-dependencies");
                for key in ["dependencies", "build-dependencies"] {
                    if let Some(deps) = target.get_mut(key) {
                        fix_deps(deps, root)?;
                    }
                }
            }
        }
    }
    Ok((name, doc.to_string()))
}

fn fix_deps(deps: &mut Item, root: &str) -> Result<(), String> {
    let Some(deps) = deps.as_table_like_mut() else {
        return Ok(());
    };
    for (name, dep) in deps.iter_mut() {
        let Some(dep) = dep.as_table_like_mut() else {
            continue;
        };
        fix_dep(name.get(), dep, root)?;
    }
    Ok(())
}

fn fix_dep(name: &str, dep: &mut dyn TableLike, root: &str) -> Result<(), String> {
    if dep.contains_key("git") {
        return Err(format!(
            "it fetches {name} from git, which this build doesn't do"
        ));
    }
    let Some(path) = dep.get("path").and_then(Item::as_str) else {
        return Ok(());
    };
    let rest = path
        .trim_start_matches("./")
        .strip_prefix(SDK)
        .ok_or_else(|| format!("it needs {name} from {path}, outside its own package"))?;
    if rest.split('/').any(|part| part == "..") {
        return Err(format!(
            "it needs {name} from {path}, outside Horizon's SDK"
        ));
    }
    dep.insert("path", toml_edit::value(format!("{root}horizon/{rest}")));
    Ok(())
}

/// A mod compiled into the build.
#[derive(Debug, Clone, PartialEq)]
pub struct Built {
    pub id: String,
    /// Its Cargo package name.
    pub package: String,
    pub version: String,
    /// `Client`, `Server` or `Both`, as `mod_api::Side` names it.
    pub side: String,
}

/// `xbox/native-mods/Cargo.toml` (`base`) naming `mods` after [`MARK`], as `mod_0`, `mod_1`, …
pub fn crate_toml(base: &str, mods: &[Built]) -> String {
    let head = base.split(MARK).next().unwrap_or(base);
    let mut out = format!("{head}{MARK}\n");
    for (n, m) in mods.iter().enumerate() {
        out += &format!(
            "mod_{n} = {{ package = {:?}, path = \"mods/{}\" }}\n",
            m.package, m.id
        );
    }
    out
}

/// `xbox/native-mods/src/list.rs` for `mods`.
pub fn list_rs(mods: &[Built]) -> String {
    let mut entries = String::new();
    let mut built = String::new();
    for (n, m) in mods.iter().enumerate() {
        entries += &format!(
            "        mod_api::ModEntry::new({:?}, mod_{n}::hooks()),\n",
            m.id
        );
        built += &format!(
            "    mod_api::__private::native::BuiltMod {{ id: {:?}, version: {:?}, side: mod_api::Side::{} }},\n",
            m.id, m.version, m.side
        );
    }
    let what = if mods.is_empty() {
        "this build compiles no native mods".to_owned()
    } else {
        format!("the {} native mods this build compiles in", mods.len())
    };
    format!(
        "// Written by xbox/native-gen: {what}.\n\n\
         /// Each compiled-in mod's hooks.\n\
         pub fn entries() -> Vec<mod_api::ModEntry> {{\n    vec![\n{entries}    ]\n}}\n\n\
         /// What each compiled-in mod was built as.\n\
         pub static BUILT: &[mod_api::__private::native::BuiltMod] = &[\n{built}];\n"
    )
}

/// Unpacks the mod package (a zip) `hmod` into the new folder `dest`. Refuses entries that
/// would land outside it, and links.
pub fn unpack(hmod: &Path, dest: &Path) -> Result<(), String> {
    let file = fs::File::open(hmod).map_err(|e| format!("{}: {e}", hmod.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("not a zip: {e}"))?;
    if dest.exists() {
        fs::remove_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    for n in 0..zip.len() {
        let mut entry = zip.by_index(n).map_err(|e| e.to_string())?;
        let label = entry.name().map(|n| n.into_owned()).unwrap_or_default();
        let Some(rel) = entry.enclosed_name() else {
            return Err(format!("{label} leaves the package"));
        };
        if entry.is_symlink() {
            return Err(format!("{label} is a link"));
        }
        let out = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut to = fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        std::io::copy(&mut entry, &mut to).map_err(|e| format!("{}: {e}", out.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
