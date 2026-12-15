//! Sunset's fixes for registry mods written for an older Horizon than this build's, where
//! Horizon changed something the mod relies on and no rule in the tool can bridge it safely
//! (a function that gained an argument, a field whose type changed). Each is a file
//! `xbox/native-gen/mod-fixes/<id>.toml`, for one version of the mod: exact text edits of its
//! unpacked source, each old text found exactly once. Another version of the mod gets none
//! (its author may have updated it); a fix that doesn't match is not applied at all. Line
//! endings don't count: a Windows checkout gives the fix files `\r\n`, and a mod may have them.
//!
//! ```toml
//! version = "1.2.0"
//! why = "render_with gained `worn: &WornArmor`"
//! [[edit]]
//! file = "src/preview.rs"
//! old = "data, &armor"
//! new = "data, &Default::default(), &armor"
//! ```
use std::fs;
use std::path::{Component, Path};

use serde::Deserialize;

#[derive(Deserialize)]
pub struct Fix {
    pub version: String,
    pub why: String,
    #[serde(default)]
    pub edit: Vec<Edit>,
}

#[derive(Deserialize)]
pub struct Edit {
    pub file: String,
    pub old: String,
    pub new: String,
}

/// What became of mod `id`'s fix.
#[derive(Debug, PartialEq)]
pub enum Applied {
    /// Sunset has none for it.
    None,
    /// It's for another version of the mod.
    OtherVersion(String),
    /// Applied: its reason, and whether it changed the mod's manifest.
    Done { why: String, manifest: bool },
}

/// Applies Sunset's fix for mod `id` at `version` (from `fixes`, the `mod-fixes` folder) to
/// its unpacked source in `dir`: all of its edits, or none.
pub fn apply(fixes: &Path, id: &str, version: &str, dir: &Path) -> Result<Applied, String> {
    let file = fixes.join(format!("{id}.toml"));
    let Ok(text) = fs::read_to_string(&file) else {
        return Ok(Applied::None);
    };
    let fix: Fix = toml::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    if fix.version != version {
        return Ok(Applied::OtherVersion(fix.version));
    }
    let mut texts: Vec<(String, String)> = Vec::new();
    for edit in &fix.edit {
        let inside = Path::new(&edit.file)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
        if !inside {
            return Err(format!(
                "{}: {} is outside the mod",
                file.display(),
                edit.file
            ));
        }
        let current = match texts.iter().position(|(f, _)| *f == edit.file) {
            Some(n) => texts[n].1.clone(),
            None => fs::read_to_string(dir.join(&edit.file))
                .map_err(|e| format!("{}: {e}", edit.file))?
                .replace("\r\n", "\n"),
        };
        let (old, new) = (edit.old.replace("\r\n", "\n"), edit.new.replace("\r\n", "\n"));
        let found = current.matches(&old).count();
        if found != 1 {
            return Err(format!(
                "Sunset's fix doesn't match it: {} has the text it changes {found} times",
                edit.file
            ));
        }
        let changed = current.replacen(&old, &new, 1);
        match texts.iter().position(|(f, _)| *f == edit.file) {
            Some(n) => texts[n].1 = changed,
            None => texts.push((edit.file.clone(), changed)),
        }
    }
    for (name, text) in &texts {
        fs::write(dir.join(name), text).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(Applied::Done {
        why: fix.why,
        manifest: texts.iter().any(|(f, _)| f == "horizon-mod.toml"),
    })
}
