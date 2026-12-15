//! Native mods that edit the game's own code (`[[native.mixin]]`, `[[native.module]]`,
//! `[[native.bridge]]`). On a PC, Horizon's launcher patches copies of the edited functions into
//! a prebuilt game. The console build compiles the whole game anyway, so here the edits go
//! straight into the game's source before it is compiled. The tool is the one the PC launcher
//! uses: horizon-mixins at the pin Horizon names, with Horizon's patch on it and one of Sunset's
//! (`mixins-sunset.patch`): it lets the tool follow Horizon's own `#[path = "../…"]` modules,
//! and find a target written for an older Horizon the way the PC launcher's index does
//! (`Game::f` for `Game<'_>::f`, or a method since moved to another module of its crate, when
//! only one matches).
//!
//! Steps, each a function here: [`export`] a copy of Horizon the tool can read, write each mod's
//! [`bundle`] (its tool manifest and sources), run the tool (`apply`, in `main`), copy what it
//! changed back with [`copy_back`], and make each changed crate depend on the mods' crates
//! ([`add_dependency`]), since an edit calls its mod by its crate name.
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use horizon_mod_package::manifest::{self, Manifest};
use toml_edit::{DocumentMut, Item};

/// The tool's manifest in a bundle.
pub const TOOL_MANIFEST: &str = "horizon-mixin.toml";
/// Files the tool writes beside the staged copy's sources; never copied back.
const TOOL_FILES: [&str; 2] = [".horizon-mixins-stage.json", "native-post-build.json"];
/// Folders of the Horizon tree that hold no source the tool reads.
const SKIP_DIRS: [&str; 3] = ["target", ".git", ".local"];

/// Whether `m` edits the game's own code in a way this build can apply.
pub fn edits_code(m: &Manifest) -> bool {
    m.native
        .as_ref()
        .is_some_and(|n| !n.mixin.is_empty() || !n.module.is_empty() || !n.bridge.is_empty())
}

/// The tool manifest for `m`, like the PC launcher's (`launcher/src/native_mods/package.rs`)
/// without its `[compatibility]` line: that pins the exact Horizon commit the mod was made on,
/// and this build's Horizon is a different one. The tool still refuses an edit whose target
/// function or call site isn't there.
pub fn tool_manifest(m: &Manifest) -> Result<String, String> {
    let native = m.native.as_ref().ok_or("isn't a native mod")?;
    let mut out = toml::Table::new();
    out.insert(
        "mod".into(),
        toml::Value::Table(toml::Table::from_iter([
            ("id".into(), m.id.clone().into()),
            ("version".into(), m.version.clone().into()),
        ])),
    );
    let rows = [
        ("injection", toml::Value::try_from(&native.mixin)),
        ("bridge", toml::Value::try_from(&native.bridge)),
        ("module", toml::Value::try_from(&native.module)),
    ];
    for (name, rows) in rows {
        let rows = rows.map_err(|e| e.to_string())?;
        if rows.as_array().is_some_and(|r| !r.is_empty()) {
            out.insert(name.into(), rows);
        }
    }
    toml::to_string(&out).map_err(|e| e.to_string())
}

/// Writes `m`'s bundle into the new folder `dest` from its unpacked package `unpacked`: its
/// tool manifest and only its code (as the PC launcher's `copy_tool_input` picks it).
pub fn bundle(m: &Manifest, unpacked: &Path, dest: &Path) -> Result<(), String> {
    let helpers: Vec<&str> = m
        .native
        .iter()
        .flat_map(|n| n.mixin.iter().map(|row| row.helper.as_str()))
        .collect();
    for (name, path) in files(unpacked)? {
        if name == "Cargo.lock"
            || !(manifest::source_file(&name) || helpers.contains(&name.as_str()))
        {
            continue;
        }
        let to = dest.join(&name);
        fs::create_dir_all(to.parent().ok_or("bad file name")?).map_err(|e| e.to_string())?;
        fs::copy(&path, &to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    // The tool refuses a support module whose file has attributes, and an inner doc comment
    // (`//! …`) is one: it becomes a plain comment in the copy.
    for row in m.native.iter().flat_map(|n| n.module.iter()) {
        let path = dest.join(&row.source);
        if let Ok(text) = fs::read_to_string(&path) {
            let plain = plain_docs(&text);
            if plain != text {
                fs::write(&path, plain).map_err(|e| e.to_string())?;
            }
        }
    }
    fs::write(dest.join(TOOL_MANIFEST), tool_manifest(m)?).map_err(|e| e.to_string())
}

/// `text` with its inner doc comments (`//! …`) as plain comments (`// …`).
pub fn plain_docs(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|line| {
            let body = line.trim_start();
            match body.strip_prefix("//!") {
                Some(rest) => format!("{}//{rest}", &line[..line.len() - body.len()]),
                None => line.to_owned(),
            }
        })
        .collect()
}

/// Every file under `root`, by its `/`-separated name. Links are refused.
fn files(root: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_symlink() {
                return Err(format!("{} is a link", path.display()));
            }
            if kind.is_dir() {
                stack.push(path);
            } else {
                let name = path.strip_prefix(root).map_err(|e| e.to_string())?;
                let name = name
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>();
                out.insert(name.join("/"), path);
            }
        }
    }
    Ok(out)
}

/// Copies Horizon's tree `horizon` to the new folder `dest` for the tool: without build output
/// or links, and with the port's own crates (outside Horizon's tree, which the tool refuses)
/// taken out of its `Cargo.toml` files. The tool reads modules from source, so the module lists
/// Horizon's build scripts generate are written out in place (`materialize`, Horizon's own
/// function for this).
pub fn export(
    horizon: &Path,
    dest: &Path,
    materialize: impl Fn(&Path) -> Result<(), String>,
) -> Result<(), String> {
    if dest.exists() {
        fs::remove_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    copy_tree(horizon, dest)?;
    for (name, path) in files(dest)? {
        if name.ends_with("Cargo.toml") {
            let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let kept = without_port_crates(&text);
            if kept != text {
                fs::write(&path, kept).map_err(|e| e.to_string())?;
            }
        }
    }
    materialize(dest)?;
    inline_includes(dest)?;
    settle_cfgs(horizon, dest)
}

/// Takes the code under features nothing turns on out of the crate sources in `dest` (a copy of
/// `horizon`): see [`crate::cfgs`]. The repository's `xbox` manifests and the build's
/// `SUNSET_CHECK_FEATURES` count as naming features too.
pub fn settle_cfgs(horizon: &Path, dest: &Path) -> Result<(), String> {
    let xbox = horizon.parent().map(|p| p.join("xbox"));
    let mut roots = vec![horizon];
    roots.extend(xbox.as_deref());
    let extra = std::env::var("SUNSET_CHECK_FEATURES").unwrap_or_default();
    let named = crate::cfgs::named_features(&roots, &extra)?;
    let mut dead: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for entry in fs::read_dir(dest.join("crates"))
        .map_err(|e| e.to_string())?
        .flatten()
    {
        if let Ok(text) = fs::read_to_string(entry.path().join("Cargo.toml")) {
            let features = crate::cfgs::dead_features(&text, &named);
            if !features.is_empty() {
                let name = entry.file_name().to_string_lossy().into_owned();
                dead.insert(name, features.into_iter().collect());
            }
        }
    }
    if dead.is_empty() {
        return Ok(());
    }
    for (name, path) in files(dest)? {
        if !(name.starts_with("crates/") && name.contains("/src/") && name.ends_with(".rs")) {
            continue;
        }
        let features: BTreeSet<String> = crates_of(dest, &name)
            .iter()
            .filter_map(|c| dead.get(c))
            .flatten()
            .cloned()
            .collect();
        if features.is_empty() {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        if let Some(settled) = crate::cfgs::resolved(&text, &features) {
            fs::write(&path, settled).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    Ok(())
}

/// Writes every item-level `include!("file.rs");` of the crates' sources out in place, for the
/// tool to see what it brings (`native_hooks/mod.rs`'s `shared.rs` holds functions mods
/// target). A file whose own text has inner attributes stays included.
pub fn inline_includes(root: &Path) -> Result<(), String> {
    for (name, path) in files(root)? {
        if !(name.starts_with("crates/") && name.contains("/src/") && name.ends_with(".rs")) {
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
        if !text.contains("include!(\"") {
            continue;
        }
        let dir = path.parent().ok_or("bad file name")?;
        if let Some(inlined) = inlined(&text, dir, 0, &mut 0)? {
            fs::write(&path, inlined).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    Ok(())
}

/// `text` with its item-level `include!("…");` lines replaced by the files they name (relative
/// to `dir`), followed into the files' own; `None` when there are none. Each file's text sits
/// between two marker constants that name it, `next` numbering them, for [`split_includes`]
/// to put it back in its file after the edit.
fn inlined(
    text: &str,
    dir: &Path,
    depth: usize,
    next: &mut usize,
) -> Result<Option<String>, String> {
    if depth > 8 {
        return Err("include!s nest too deep".into());
    }
    let mut out = String::new();
    let mut any = false;
    for line in text.split_inclusive('\n') {
        let named = line
            .trim()
            .strip_prefix("include!(\"")
            .and_then(|rest| rest.strip_suffix("\");"))
            .filter(|file| file.ends_with(".rs") && !file.contains("..") && !file.contains('"'))
            .filter(|file| dir.join(file).is_file());
        let Some(name) = named else {
            out.push_str(line);
            continue;
        };
        let file = dir.join(name);
        let body = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        if body.lines().any(|l| l.trim_start().starts_with("#![")) {
            out.push_str(line);
            continue;
        }
        let n = *next;
        *next += 1;
        let body = plain_docs(&body);
        let body = inlined(&body, file.parent().unwrap_or(dir), depth + 1, next)?.unwrap_or(body);
        out.push_str(&format!("const {INCLUDE_BEGIN}{n}: &str = \"{name}\";\n"));
        out.push_str(&body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("const {INCLUDE_END}{n}: &str = \"{name}\";\n"));
        any = true;
    }
    Ok(any.then_some(out))
}

const INCLUDE_BEGIN: &str = "__SUNSET_INCLUDE_BEGIN_";
const INCLUDE_END: &str = "__SUNSET_INCLUDE_END_";

/// A file's text (as [`inlined`] wrote it and the tool edited it) with each included file's
/// items, between their markers, taken out again and its `include!` put back: the file's own
/// text and each included file's (path, text). `None` when it has no markers.
pub fn split_includes(
    text: &str,
    dir: &Path,
) -> Result<Option<(String, Vec<(PathBuf, String)>)>, String> {
    if !text.contains(INCLUDE_BEGIN) {
        return Ok(None);
    }
    let file = syn::parse_file(text).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    let items = split_items(file.items, dir, &mut files)?;
    let own = syn::File { items, ..file };
    let files = files
        .into_iter()
        .map(|(path, items)| {
            let file = syn::File {
                shebang: None,
                attrs: Vec::new(),
                items,
            };
            (path, prettyplease::unparse(&file))
        })
        .collect();
    Ok(Some((prettyplease::unparse(&own), files)))
}

/// The marker [`inlined`] wrote, if `item` is one: its number and the file it names.
fn include_marker(item: &syn::Item, prefix: &str) -> Option<(String, String)> {
    let syn::Item::Const(c) = item else {
        return None;
    };
    let n = c.ident.to_string().strip_prefix(prefix)?.to_owned();
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(name),
        ..
    }) = &*c.expr
    else {
        return None;
    };
    Some((n, name.value()))
}

fn split_items(
    items: Vec<syn::Item>,
    dir: &Path,
    files: &mut Vec<(PathBuf, Vec<syn::Item>)>,
) -> Result<Vec<syn::Item>, String> {
    let mut out = Vec::new();
    let mut items = items.into_iter();
    while let Some(item) = items.next() {
        let Some((n, name)) = include_marker(&item, INCLUDE_BEGIN) else {
            out.push(item);
            continue;
        };
        let mut inner = Vec::new();
        loop {
            let item = items
                .next()
                .ok_or_else(|| format!("{name}: its end marker is gone"))?;
            if include_marker(&item, INCLUDE_END).is_some_and(|(m, _)| m == n) {
                break;
            }
            inner.push(item);
        }
        let path = dir.join(&name);
        let inner = split_items(inner, path.parent().unwrap_or(dir), files)?;
        files.push((path, inner));
        out.push(syn::parse_str(&format!("include!(\"{name}\");")).map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// Whether two Rust sources hold the same code (comments and layout aside).
fn same_code(a: &str, b: &str) -> bool {
    match (syn::parse_file(a), syn::parse_file(b)) {
        (Ok(a), Ok(b)) => prettyplease::unparse(&a) == prettyplease::unparse(&b),
        _ => false,
    }
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if kind.is_symlink() || SKIP_DIRS.iter().any(|s| name == *s) {
            continue;
        }
        let (from, to) = (entry.path(), to.join(&name));
        if kind.is_dir() {
            copy_tree(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
        }
    }
    Ok(())
}

/// A `Cargo.toml` without its dependencies on the port's crates (`…/xbox/…` paths).
pub fn without_port_crates(text: &str) -> String {
    let port = |line: &str| {
        let line = line.trim_start();
        !line.starts_with('#') && line.contains("path") && line.contains("/xbox/")
    };
    let mut out: String = text
        .lines()
        .filter(|line| !port(line))
        .map(|line| format!("{line}\n"))
        .collect();
    if !text.ends_with('\n') {
        out.pop();
    }
    out
}

/// The files the tool changed or added in its output `out`, against the copy it read, `before`.
pub fn changed(before: &Path, out: &Path) -> Result<Vec<String>, String> {
    let old = files(before)?;
    let mut changed = Vec::new();
    for (name, path) in files(out)? {
        if TOOL_FILES.contains(&name.as_str()) {
            continue;
        }
        let new = fs::read(&path).map_err(|e| e.to_string())?;
        if old.get(&name).and_then(|p| fs::read(p).ok()).as_ref() != Some(&new) {
            changed.push(name);
        }
    }
    Ok(changed)
}

/// Copies the source files `names` from the tool's output `out` into Horizon's tree `horizon`.
/// Only Rust sources: a manifest change would undo [`export`]'s edits and isn't expected. A
/// file whose module list [`export`] wrote out (`staged`, the tool's input) gets its
/// `include!` back ([`unmaterialize`]): Horizon's build script writes that list itself, with
/// visibilities the written-out one doesn't have. The files [`inline_includes`] wrote out go
/// back to their own files ([`split_includes`]), each changed one passed to `remember` first.
pub fn copy_back(
    names: &[String],
    out: &Path,
    staged: &Path,
    horizon: &Path,
    remember: &mut dyn FnMut(&Path),
) -> Result<(), String> {
    for name in names {
        if !name.ends_with(".rs") {
            return Err(format!(
                "the tool changed {name}, which this build doesn't take"
            ));
        }
        let to = horizon.join(name);
        let dir = to.parent().unwrap_or(horizon);
        let edited = fs::read_to_string(out.join(name)).map_err(|e| format!("{name}: {e}"))?;
        let (edited, included) = split_includes(&edited, dir)
            .map_err(|e| format!("{name}: {e}"))?
            .unwrap_or((edited, Vec::new()));
        let staged = match fs::read_to_string(staged.join(name)) {
            Ok(text) => Some(
                match split_includes(&text, dir).map_err(|e| format!("{name}: {e}"))? {
                    Some((own, _)) => own,
                    None => text,
                },
            ),
            Err(_) => None,
        };
        let original = fs::read_to_string(&to).ok();
        let text = match (&original, staged) {
            (Some(original), Some(staged)) if *original != staged => {
                unmaterialize(original, &staged, &edited).unwrap_or_else(|why| {
                    println!("game edits: {name}: {why}; it keeps the written-out list");
                    edited
                })
            }
            _ => edited,
        };
        for (path, text) in included {
            let before = fs::read_to_string(&path).unwrap_or_default();
            if same_code(&plain_docs(&before), &text) {
                continue;
            }
            remember(&path);
            fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let text = match &original {
            // Only what it includes changed.
            Some(original) if same_code(original, &text) => continue,
            Some(original) => with_headers(original, &text),
            None => text,
        };
        fs::create_dir_all(to.parent().ok_or("bad file name")?).map_err(|e| e.to_string())?;
        fs::write(&to, text).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    Ok(())
}

/// `edited` with `original`'s `// game-module-…` header lines on top. Horizon's build reads a
/// game file's module declaration (visibility, cfg, name) from them, and the tool's output has
/// no comments.
pub fn with_headers(original: &str, edited: &str) -> String {
    let headers: String = original
        .lines()
        .filter(|line| line.starts_with("// game-module-") && !edited.contains(*line))
        .map(|line| format!("{line}\n"))
        .collect();
    headers + edited
}

/// `edited` (the tool's output for a file) with the module declarations that `staged` (its
/// input) has and `original` (Horizon's file) doesn't taken out again, and `original`'s
/// `include!`s put where they were: the declarations Horizon's build script generates.
pub fn unmaterialize(original: &str, staged: &str, edited: &str) -> Result<String, String> {
    let parse = |text: &str| syn::parse_file(text).map_err(|e| e.to_string());
    let (original, staged, mut edited) = (parse(original)?, parse(staged)?, parse(edited)?);
    let declared = |file: &syn::File| -> Vec<String> {
        file.items
            .iter()
            .filter_map(|item| match item {
                syn::Item::Mod(m) if m.content.is_none() => Some(m.ident.to_string()),
                _ => None,
            })
            .collect()
    };
    let own = declared(&original);
    let written: Vec<String> = declared(&staged)
        .into_iter()
        .filter(|m| !own.contains(m))
        .collect();
    // A literal `include!("file.rs")` is back in `edited` already ([`split_includes`]).
    let includes: Vec<syn::Item> = original
        .items
        .iter()
        .filter(|item| {
            matches!(item, syn::Item::Macro(m) if m.mac.path.is_ident("include")
                && syn::parse2::<syn::LitStr>(m.mac.tokens.clone()).is_err())
        })
        .cloned()
        .collect();
    if written.is_empty() && includes.is_empty() {
        return Ok(prettyplease::unparse(&edited));
    }
    if written.is_empty() || includes.is_empty() {
        return Err("its module list couldn't be put back".into());
    }
    let mut at = None;
    let mut n = 0;
    edited.items.retain(|item| {
        let drop = matches!(item, syn::Item::Mod(m) if m.content.is_none() && written.contains(&m.ident.to_string()));
        if drop && at.is_none() {
            at = Some(n);
        }
        if !drop {
            n += 1;
        }
        !drop
    });
    let at = at.ok_or("its module list couldn't be put back")?;
    for (k, item) in includes.into_iter().enumerate() {
        edited.items.insert(at + k, item);
    }
    Ok(prettyplease::unparse(&edited))
}

/// The Horizon crates (their folders under `crates/`) whose sources include `file`: the one it
/// sits in and any whose library is rooted in that crate's `src/` (horizon-client-lib's is in
/// horizon-client's).
pub fn crates_of(horizon: &Path, file: &str) -> Vec<String> {
    let Some(rest) = file.strip_prefix("crates/") else {
        return Vec::new();
    };
    let Some((home, _)) = rest.split_once('/') else {
        return Vec::new();
    };
    let mut out = vec![home.to_owned()];
    let Ok(dirs) = fs::read_dir(horizon.join("crates")) else {
        return out;
    };
    for dir in dirs.flatten() {
        let name = dir.file_name().to_string_lossy().into_owned();
        if name == home {
            continue;
        }
        let Ok(text) = fs::read_to_string(dir.path().join("Cargo.toml")) else {
            continue;
        };
        let lib = text
            .parse::<DocumentMut>()
            .ok()
            .and_then(|d| d.get("lib")?.get("path")?.as_str().map(str::to_owned));
        if lib.is_some_and(|p| p.starts_with(&format!("../{home}/src/"))) {
            out.push(name);
        }
    }
    out
}

/// Whether Rust source `text` names crate `lib` in a path (`lib::…`).
pub fn mentions(text: &str, lib: &str) -> bool {
    let needle = format!("{lib}::");
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(&needle).any(|(at, _)| {
        let before = &text[..at];
        match before.strip_suffix("::") {
            // `::lib::…` from the crate root, not `a::lib::…` (a keyword before it, as in
            // `match ::lib::f()`, is not a path's).
            Some(rest) => {
                let rest = rest.trim_end();
                let word: String = rest
                    .chars()
                    .rev()
                    .take_while(|&c| ident(c))
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                (!word.is_empty() && crate::copies::KEYWORDS.contains(&word.as_str()))
                    || !rest.chars().next_back().is_some_and(|c| ident(c) || c == '>')
            }
            None => !before
                .chars()
                .next_back()
                .is_some_and(|c| ident(c) || c == ':'),
        }
    })
}

/// A crate's library name, from its `Cargo.toml`: `[lib] name`, else the package name with `_`.
pub fn lib_name(cargo: &str) -> Result<String, String> {
    let doc: DocumentMut = cargo.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    if let Some(name) = doc
        .get("lib")
        .and_then(|l| l.get("name"))
        .and_then(Item::as_str)
    {
        return Ok(name.to_owned());
    }
    let name = doc
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(Item::as_str)
        .ok_or("Cargo.toml has no package name")?;
    Ok(name.replace('-', "_"))
}

/// `cargo` (a Horizon crate's `Cargo.toml`) depending on the package `package` at `path` under
/// the name `lib`, the name a mod's edits call it by.
pub fn add_dependency(cargo: &str, lib: &str, package: &str, path: &str) -> Result<String, String> {
    let mut doc: DocumentMut = cargo.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    let deps = doc
        .entry("dependencies")
        .or_insert(toml_edit::table())
        .as_table_like_mut()
        .ok_or("[dependencies] isn't a table")?;
    let mut dep = toml_edit::InlineTable::new();
    dep.insert("package", package.into());
    dep.insert("path", path.into());
    deps.insert(lib, toml_edit::value(dep));
    Ok(doc.to_string())
}

/// The mod a failed run of the tool names (its JSON error's `mod_id`), if any.
pub fn failed_mod(error: &str) -> Option<String> {
    let at = error.find("\"mod_id\"")?;
    let rest = &error[at + "\"mod_id\"".len()..];
    let rest = rest
        .trim_start()
        .strip_prefix(':')?
        .trim_start()
        .strip_prefix('"')?;
    Some(rest[..rest.find('"')?].to_owned())
}

/// The tool's JSON error `error` said in a line: its message and target, if it gives them.
pub fn reason(error: &str) -> String {
    let field = |key: &str| {
        let at = error.find(&format!("\"{key}\""))?;
        let rest = &error[at + key.len() + 2..];
        let rest = rest
            .trim_start()
            .strip_prefix(':')?
            .trim_start()
            .strip_prefix('"')?;
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => out.extend(chars.next()),
                c => out.push(c),
            }
        }
        None
    };
    match (field("code"), field("message")) {
        (Some(code), Some(message)) => {
            format!("its game edit doesn't fit this build ({code}: {message})")
        }
        _ => format!(
            "its game edit doesn't fit this build ({})",
            error.lines().last().unwrap_or("").trim()
        ),
    }
}

/// A compile error: where (file as cargo names it, 1-based line) and its message.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub file: String,
    pub line: usize,
    pub message: String,
    /// The source line the error is on, as the compiler quotes it.
    pub code: String,
    /// For an item a mod's code can't reach (`method `x` is private`, E0624, E0603): where the
    /// item is defined, as the compiler names the file, and its name. For a field (E0616,
    /// E0451) no file, and `Struct.field`; for a private type the code reaches through a public
    /// field ("type `m::S` is private") no file, and its path (`m::S`).
    pub private: Option<(String, String)>,
    /// A crate the code names that its crate doesn't use (E0433, E0432: `unlinked crate`).
    pub unlinked: Option<String>,
    /// A name the code uses that the compiler can't find (E0599 `no method named`, E0425,
    /// E0412, E0432, E0433…), and the type the error names it on, if any (its last part).
    pub missing: Option<(String, Option<String>)>,
}

/// The errors in `cargo check --message-format=json` output, at their primary spans.
pub fn errors(json: &str) -> Vec<Place> {
    let mut out = Vec::new();
    for line in json.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v["reason"] != "compiler-message" || v["message"]["level"] != "error" {
            continue;
        }
        let message = v["message"]["message"].as_str().unwrap_or("").to_owned();
        let spans = v["message"]["spans"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut private = private_item(&v["message"], &message);
        // "fields `a` and `b` of struct `S` are private": a place for each, the same error.
        let more = more_private_fields(&v["message"], &message);
        let unlinked = unlinked_crate(&v["message"]);
        let missing = if unlinked.is_none() {
            missing_name(&v["message"], &message)
        } else {
            None
        };
        if let Some(span) = spans.iter().find(|s| s["is_primary"] == true) {
            let place = Place {
                file: span["file_name"].as_str().unwrap_or("").to_owned(),
                line: span["line_start"].as_u64().unwrap_or(0) as usize,
                message,
                code: span["text"][0]["text"].as_str().unwrap_or("").to_owned(),
                private: private.take(),
                unlinked,
                missing,
            };
            for item in more {
                out.push(Place {
                    private: Some(item),
                    ..place.clone()
                });
            }
            out.push(place);
        }
    }
    out
}

/// The fields after the first of an E0616/E0451 error that names several: "fields `a`, `b`
/// and `c` of struct `S` are private" (the first is [`private_item`]'s), as `S.b`, `S.c`.
fn more_private_fields(message: &serde_json::Value, text: &str) -> Vec<(String, String)> {
    let code = message["code"]["code"].as_str().unwrap_or("");
    if !matches!(code, "E0616" | "E0451") || !text.starts_with("fields `") {
        return Vec::new();
    }
    // Inside backticks at the odd places, outside at the even ones.
    let parts: Vec<&str> = text.split('`').collect();
    let Some(of) = (2..parts.len())
        .step_by(2)
        .find(|&i| parts[i].contains("of struct"))
    else {
        return Vec::new();
    };
    let Some(strukt) = parts
        .get(of + 1)
        .and_then(|s| s.split('<').next())
        .and_then(|s| s.rsplit("::").next())
    else {
        return Vec::new();
    };
    (3..of)
        .step_by(2)
        .map(|i| (String::new(), format!("{strukt}.{}", parts[i])))
        .collect()
}

/// A privacy error's item (E0624: a private method; E0603: a private function, struct…): the
/// file of the span the compiler says it is defined at, and its name (the message's first
/// `` `name` ``).
fn private_item(message: &serde_json::Value, text: &str) -> Option<(String, String)> {
    // "type `m::S` is private" (no code): a private type reached through a public field or
    // function. Its path, as the compiler writes it.
    if message["code"]["code"].is_null()
        && let Some(path) = text
            .strip_prefix("type `")
            .and_then(|r| r.strip_suffix("` is private"))
    {
        let path = path.split('<').next()?.trim();
        return Some((String::new(), path.to_owned()));
    }
    let code = message["code"]["code"].as_str()?;
    if matches!(code, "E0616" | "E0451") {
        // "field `f` of struct `S` is private"; of several ("fields `a` and `b` of struct `S`
        // are private"), the first ([`more_private_fields`] has the others).
        let parts: Vec<&str> = text.split('`').collect();
        let of = (2..parts.len())
            .step_by(2)
            .find(|&i| parts[i].contains("of struct"))?;
        let strukt = parts.get(of + 1)?.split('<').next()?.rsplit("::").next()?;
        return Some((String::new(), format!("{strukt}.{}", parts.get(1)?)));
    }
    if !matches!(code, "E0624" | "E0603") {
        return None;
    }
    let name = text.split('`').nth(1)?.rsplit("::").next()?.to_owned();
    // E0624 labels a second span "… defined here"; E0603 says it in a note with its span.
    let labelled = message["spans"].as_array().and_then(|spans| {
        spans.iter().find(|s| {
            s["is_primary"] != true
                && s["label"]
                    .as_str()
                    .is_some_and(|l| l.contains("defined here"))
        })
    });
    let noted = || {
        message["children"].as_array()?.iter().find(|c| {
            c["message"]
                .as_str()
                .is_some_and(|m| m.contains("defined here"))
        })?["spans"]
            .as_array()?
            .first()
    };
    let file = labelled.or_else(noted)?["file_name"].as_str()?.to_owned();
    Some((file, name))
}

/// A crate an error says its code names but its crate doesn't use: E0433's and E0432's
/// "unresolved module or unlinked crate `name`".
fn unlinked_crate(message: &serde_json::Value) -> Option<String> {
    let code = message["code"]["code"].as_str()?;
    if !matches!(code, "E0433" | "E0432") {
        return None;
    }
    let mut texts: Vec<&str> = vec![message["message"].as_str().unwrap_or("")];
    for span in message["spans"].as_array().into_iter().flatten() {
        texts.extend(span["label"].as_str());
    }
    texts.iter().find_map(|t| {
        let (_, rest) = t.split_once("unlinked crate `")?;
        Some(rest.split('`').next()?.to_owned())
    })
}

/// The name an error says the code uses but the compiler can't find, with the type it names
/// it on: "no method named `x` found for struct `T`" (E0599), "cannot find function `x`"
/// (E0425), "cannot find type `X`" (E0412), "could not find `X` in `m`" (E0433), "unresolved
/// import `m::X`" (E0432).
fn missing_name(message: &serde_json::Value, text: &str) -> Option<(String, Option<String>)> {
    let code = message["code"]["code"].as_str()?;
    let parts: Vec<&str> = text.split('`').collect();
    let last = |path: &str| path.rsplit("::").next().map(str::to_owned);
    match code {
        "E0599" => {
            let name = parts.get(1)?.to_string();
            let owner = parts.get(3).and_then(|ty| type_name(ty));
            Some((name, owner))
        }
        "E0425" | "E0412" | "E0422" | "E0423" | "E0531" | "E0574"
            if text.starts_with("cannot find") =>
        {
            Some((parts.get(1)?.to_string(), None))
        }
        "E0433" => {
            if let Some((_, rest)) = text.split_once("could not find `") {
                return Some((rest.split('`').next()?.to_owned(), None));
            }
            if let Some((_, rest)) = text.split_once("undeclared type `") {
                return Some((rest.split('`').next()?.to_owned(), None));
            }
            None
        }
        "E0432" => {
            if let Some((_, rest)) = text.split_once("no `") {
                return Some((rest.split('`').next()?.to_owned(), None));
            }
            let (_, rest) = text.split_once("unresolved import `")?;
            Some((last(rest.split('`').next()?)?, None))
        }
        _ => None,
    }
}

/// The last name of type `ty` as an error writes it (`&mut game::Game<'_>` is `Game`).
fn type_name(ty: &str) -> Option<String> {
    let ty = ty.trim().trim_start_matches('&').trim_start();
    let ty = ty.strip_prefix("mut ").unwrap_or(ty);
    let ty = ty.strip_prefix("dyn ").unwrap_or(ty);
    let name = ty.split('<').next()?.rsplit("::").next()?.trim();
    (!name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'))
        .then(|| name.to_owned())
}

/// An item of a crate's source that Horizon builds only for its tests (`#[cfg(test)]` on it,
/// or on the `impl` it is in), outside its test modules.
#[derive(Debug, Clone, PartialEq)]
pub struct TestOnly {
    pub name: String,
    /// The type of the `impl` it is in.
    pub owner: Option<String>,
    /// The line (1-based) of the `#[cfg(test)]` that makes it test-only.
    pub line: usize,
    /// What its code calls or names: `self.f()` and `Self::f` (with its own `owner`), `T::f`
    /// (with `T`), and plain `f` or type `T` (no owner).
    pub calls: Vec<(String, Option<String>)>,
    /// The same file defines an item by this name (and `impl` type) for the game's own build
    /// (a `#[cfg(not(test))]` twin): taking the `cfg` off would define it twice.
    pub twin: bool,
}

/// The test-only items of `text` ([`TestOnly`]); none when syn can't read it.
pub fn test_only(text: &str) -> Vec<TestOnly> {
    let Ok(file) = syn::parse_file(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut built = BTreeSet::new();
    test_only_items(&file.items, &mut out, &mut built);
    for item in &mut out {
        item.twin = built.contains(&(item.name.clone(), item.owner.clone()));
    }
    out
}

fn is_test_cfg(attr: &syn::Attribute) -> bool {
    attr.path().is_ident("cfg")
        && attr
            .parse_args::<syn::Meta>()
            .is_ok_and(|m| matches!(&m, syn::Meta::Path(p) if p.is_ident("test")))
}

fn test_attr_line(attrs: &[syn::Attribute]) -> Option<usize> {
    attrs
        .iter()
        .find(|a| is_test_cfg(a))
        .map(|a| a.pound_token.span.start().line)
}

/// What the code of a test-only item calls or names ([`TestOnly::calls`]).
struct Calls {
    owner: Option<String>,
    out: Vec<(String, Option<String>)>,
}

impl<'ast> syn::visit::Visit<'ast> for Calls {
    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        if let syn::Expr::Path(p) = &*call.receiver
            && p.path.is_ident("self")
        {
            self.out.push((call.method.to_string(), self.owner.clone()));
        }
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let names: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        match names.as_slice() {
            [name] => self.out.push((name.clone(), None)),
            [.., ty, name] => {
                let ty = if ty == "Self" {
                    self.owner.clone()
                } else {
                    Some(ty.clone())
                };
                self.out.push((name.clone(), ty));
                self.out.push((names[names.len() - 2].clone(), None));
            }
            _ => {}
        }
        syn::visit::visit_path(self, path);
    }
}

fn calls_of(
    owner: &Option<String>,
    visit: impl FnOnce(&mut Calls),
) -> Vec<(String, Option<String>)> {
    let mut calls = Calls {
        owner: owner.clone(),
        out: Vec::new(),
    };
    visit(&mut calls);
    calls.out.sort();
    calls.out.dedup();
    calls.out
}

fn use_names(tree: &syn::UseTree, out: &mut Vec<String>) {
    match tree {
        syn::UseTree::Path(p) => use_names(&p.tree, out),
        syn::UseTree::Name(n) => out.push(n.ident.to_string()),
        syn::UseTree::Rename(r) => out.push(r.rename.to_string()),
        syn::UseTree::Group(g) => g.items.iter().for_each(|t| use_names(t, out)),
        syn::UseTree::Glob(_) => {}
    }
}

fn test_only_items(
    items: &[syn::Item],
    out: &mut Vec<TestOnly>,
    built: &mut BTreeSet<(String, Option<String>)>,
) {
    use syn::visit::Visit;
    for item in items {
        match item {
            syn::Item::Mod(m) => {
                if test_attr_line(&m.attrs).is_none()
                    && let Some((_, inner)) = &m.content
                {
                    test_only_items(inner, out, built);
                }
            }
            syn::Item::Impl(imp) => {
                let owner = match &*imp.self_ty {
                    syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
                    _ => None,
                };
                let whole = test_attr_line(&imp.attrs);
                for inner in &imp.items {
                    let (name, attrs) = match inner {
                        syn::ImplItem::Fn(f) => (f.sig.ident.to_string(), &f.attrs),
                        syn::ImplItem::Const(c) => (c.ident.to_string(), &c.attrs),
                        syn::ImplItem::Type(t) => (t.ident.to_string(), &t.attrs),
                        _ => continue,
                    };
                    match whole.or_else(|| test_attr_line(attrs)) {
                        Some(line) => out.push(TestOnly {
                            name,
                            owner: owner.clone(),
                            line,
                            calls: calls_of(&owner, |c| c.visit_impl_item(inner)),
                            twin: false,
                        }),
                        None => {
                            built.insert((name, owner.clone()));
                        }
                    }
                }
            }
            syn::Item::Use(u) => {
                let mut names = Vec::new();
                use_names(&u.tree, &mut names);
                for name in names {
                    match test_attr_line(&u.attrs) {
                        Some(line) => out.push(TestOnly {
                            name,
                            owner: None,
                            line,
                            calls: Vec::new(),
                            twin: false,
                        }),
                        None => {
                            built.insert((name, None));
                        }
                    }
                }
            }
            _ => {
                let (name, attrs) = match item {
                    syn::Item::Fn(f) => (f.sig.ident.to_string(), &f.attrs),
                    syn::Item::Const(c) => (c.ident.to_string(), &c.attrs),
                    syn::Item::Static(s) => (s.ident.to_string(), &s.attrs),
                    syn::Item::Struct(s) => (s.ident.to_string(), &s.attrs),
                    syn::Item::Enum(e) => (e.ident.to_string(), &e.attrs),
                    syn::Item::Type(t) => (t.ident.to_string(), &t.attrs),
                    syn::Item::Trait(t) => (t.ident.to_string(), &t.attrs),
                    syn::Item::Macro(m) => match &m.ident {
                        Some(ident) => (ident.to_string(), &m.attrs),
                        None => continue,
                    },
                    _ => continue,
                };
                match test_attr_line(attrs) {
                    Some(line) => out.push(TestOnly {
                        name,
                        owner: None,
                        line,
                        calls: calls_of(&None, |c| c.visit_item(item)),
                        twin: false,
                    }),
                    None => {
                        built.insert((name, None));
                    }
                }
            }
        }
    }
}

/// `text` with the `#[cfg(test)]` on each of `lines` (1-based) taken off; `None` if none was.
pub fn ungated(text: &str, lines: &BTreeSet<usize>) -> Option<String> {
    let mut any = false;
    let mut out = String::with_capacity(text.len());
    for (n, line) in text.split_inclusive('\n').enumerate() {
        if !lines.contains(&(n + 1)) {
            out.push_str(line);
            continue;
        }
        let body = line.trim();
        if body == "#[cfg(test)]" {
            any = true;
            continue;
        }
        match line.find("#[cfg(test)]") {
            Some(at) => {
                any = true;
                out.push_str(&line[..at]);
                out.push_str(line[at + "#[cfg(test)]".len()..].trim_start_matches(' '));
            }
            None => out.push_str(line),
        }
    }
    any.then_some(out)
}

/// `cargo --config` settings that give another workspace the `[patch]` tables of manifest
/// `cargo` (in folder `dir`), its paths made whole.
pub fn patch_configs(cargo: &str, dir: &Path) -> Vec<String> {
    let Ok(doc) = cargo.parse::<DocumentMut>() else {
        return Vec::new();
    };
    let key = |k: &str| toml_edit::Key::new(k).to_string().trim().to_owned();
    let mut out = Vec::new();
    let Some(patch) = doc.get("patch").and_then(|p| p.as_table_like()) else {
        return out;
    };
    for (source, table) in patch.iter() {
        let Some(table) = table.as_table_like() else {
            continue;
        };
        for (name, spec) in table.iter() {
            let Some(spec) = spec.as_table_like() else {
                continue;
            };
            for (k, v) in spec.iter() {
                let Some(v) = v.as_value() else {
                    continue;
                };
                let value = match (k, v.as_str()) {
                    ("path", Some(path)) => {
                        let whole = dir.join(path);
                        toml_edit::Value::from(whole.to_string_lossy().replace('\\', "/"))
                    }
                    _ => v.clone(),
                };
                out.push(format!(
                    "patch.{}.{}.{}={}",
                    key(source),
                    key(name),
                    key(k),
                    value.decorated("", "")
                ));
            }
        }
    }
    out
}

/// `text` with the item `name` it defines (a `fn`, `struct`, `enum`, `mod`, `const`, `static`,
/// `type` or `trait`) made `pub`, wherever it is; `None` if there is none to change. A name
/// `Struct.field` is that struct's field.
pub fn widened(text: &str, name: &str) -> Option<String> {
    if let Some((strukt, field)) = name.split_once('.') {
        return widened_field(text, strukt, field);
    }
    const KINDS: [&str; 8] = [
        "fn", "struct", "enum", "mod", "const", "static", "type", "trait",
    ];
    const QUALIFIERS: [&str; 4] = ["const ", "async ", "unsafe ", "extern \"C\" "];
    let mut any = false;
    let out: String = text
        .split_inclusive('\n')
        .map(|line| {
            let body = line.trim_start();
            let indent = &line[..line.len() - body.len()];
            // What follows the visibility: qualifiers, the kind and the name.
            let rest = match body.strip_prefix("pub") {
                Some(r) if r.starts_with(' ') => r.trim_start(),
                Some(r) if r.starts_with('(') => match r.find(')') {
                    Some(end) => r[end + 1..].trim_start(),
                    None => return line.to_owned(),
                },
                Some(_) => return line.to_owned(),
                None => body,
            };
            let mut item = rest;
            while let Some(q) = QUALIFIERS.iter().find(|q| item.starts_with(**q)) {
                item = &item[q.len()..];
            }
            let named = KINDS.iter().any(|kind| {
                item.strip_prefix(kind)
                    .and_then(|r| r.strip_prefix(' '))
                    .and_then(|r| r.strip_prefix(name))
                    .is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
            });
            if !named || body.starts_with("pub ") {
                return line.to_owned();
            }
            any = true;
            format!("{indent}pub {rest}")
        })
        .collect();
    any.then_some(out)
}

/// Whether `text` defines a `struct strukt`.
pub fn defines_struct(text: &str, strukt: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(&format!("struct {strukt}"))
        .any(|(at, m)| !text[..at].ends_with(word) && !text[at + m.len()..].starts_with(word))
}

/// The items `text` imports under the name `name` (`use flat::State as FlatEditor`): each as
/// the last module of its path and its own name.
pub fn aliases(text: &str, name: &str) -> Vec<(String, String)> {
    fn walk(
        tree: &syn::UseTree,
        module: Option<String>,
        name: &str,
        out: &mut Vec<(String, String)>,
    ) {
        match tree {
            syn::UseTree::Path(p) => walk(&p.tree, Some(p.ident.to_string()), name, out),
            syn::UseTree::Group(g) => {
                for t in &g.items {
                    walk(t, module.clone(), name, out);
                }
            }
            syn::UseTree::Rename(r) if r.rename == name => {
                if let Some(module) = module {
                    out.push((module, r.ident.to_string()));
                }
            }
            _ => {}
        }
    }
    let Ok(file) = syn::parse_file(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut items: Vec<&syn::Item> = file.items.iter().collect();
    while let Some(item) = items.pop() {
        match item {
            syn::Item::Use(u) => walk(&u.tree, None, name, &mut out),
            syn::Item::Mod(m) => items.extend(m.content.iter().flat_map(|(_, i)| i)),
            _ => {}
        }
    }
    out
}

/// `text` with field `field` of each `struct strukt { … }` it defines made `pub`; `None` if
/// there is none to change.
pub fn widened_field(text: &str, strukt: &str, field: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    let mut any = false;
    let word = |c: char| c.is_alphanumeric() || c == '_';
    while let Some(at) = rest.find(&format!("struct {strukt}")) {
        let after = &rest[at + 7 + strukt.len()..];
        let before_ok = !rest[..at].ends_with(word);
        if !before_ok || after.starts_with(word) {
            out.push_str(&rest[..at + 7 + strukt.len()]);
            rest = after;
            continue;
        }
        // Its body: from its `{` (unless it's a tuple or unit struct) to the matching `}`.
        let Some(open) = after
            .find(['{', ';', '('])
            .filter(|&i| after.as_bytes()[i] == b'{')
        else {
            out.push_str(&rest[..at + 7 + strukt.len()]);
            rest = after;
            continue;
        };
        let body_start = at + 7 + strukt.len() + open + 1;
        let mut depth = 1;
        let mut end = body_start;
        for (i, c) in rest[body_start..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = body_start + i;
                        break;
                    }
                }
                _ => {}
            }
        }
        out.push_str(&rest[..body_start]);
        for line in rest[body_start..end].split_inclusive('\n') {
            let body = line.trim_start();
            let indent = &line[..line.len() - body.len()];
            let named = |r: &str| {
                r.trim_start()
                    .strip_prefix(field)
                    .is_some_and(|r| r.trim_start().starts_with(':') && !r.starts_with(word))
            };
            let restricted = body
                .strip_prefix("pub(")
                .and_then(|r| r.split_once(')'))
                .map(|(_, r)| r);
            match restricted {
                Some(r) if named(r) => {
                    any = true;
                    out.push_str(&format!("{indent}pub {}", r.trim_start()));
                }
                None if !body.starts_with("pub ") && named(body) => {
                    any = true;
                    out.push_str(&format!("{indent}pub {body}"));
                }
                _ => out.push_str(line),
            }
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    any.then_some(out)
}

/// How a manifest names dependency `name` (from `[dependencies]` or a target's), for another
/// crate to name it the same way: without `optional`. `None` for a path or workspace one.
pub fn dependency_spec(cargo: &str, name: &str) -> Option<String> {
    let doc: DocumentMut = cargo.parse().ok()?;
    let mut found: Vec<&Item> = Vec::new();
    found.extend(doc.get("dependencies").and_then(|d| d.get(name)));
    if let Some(targets) = doc.get("target").and_then(|t| t.as_table_like()) {
        for (_, target) in targets.iter() {
            found.extend(target.get("dependencies").and_then(|d| d.get(name)));
        }
    }
    let item = found.into_iter().next()?;
    if let Some(t) = item.as_table_like()
        && (t.contains_key("path") || t.contains_key("workspace"))
    {
        return None;
    }
    if let Some(t) = item.as_table_like() {
        let mut inline = toml_edit::InlineTable::new();
        for (k, v) in t.iter() {
            if k != "optional"
                && let Some(v) = v.as_value()
            {
                inline.insert(k, v.clone());
            }
        }
        inline.fmt();
        return Some(inline.to_string());
    }
    Some(item.as_value()?.clone().decorated("", "").to_string())
}

/// `cargo` with dependency `name = spec` added to `[dependencies]`; `None` if it names one
/// by that name already.
pub fn with_dependency(cargo: &str, name: &str, spec: &str) -> Result<Option<String>, String> {
    let mut doc: DocumentMut = cargo.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    if doc.get("dependencies").and_then(|d| d.get(name)).is_some() {
        return Ok(None);
    }
    let value: DocumentMut = format!("{name} = {spec}")
        .parse()
        .map_err(|e| format!("{name} = {spec}: {e}"))?;
    let item = value.get(name).cloned().ok_or("bad dependency")?;
    let deps = doc
        .entry("dependencies")
        .or_insert(toml_edit::table())
        .as_table_like_mut()
        .ok_or("[dependencies] isn't a table")?;
    deps.insert(name, item);
    Ok(Some(doc.to_string()))
}

/// The names of the items around line `line` (1-based) of `text`: the innermost `mod name {`
/// and the nearest functions above it, as a mod's edit names them (a module's `name`, a
/// row's `id` or its target's last part).
pub fn names_around(text: &str, line: usize) -> Vec<String> {
    // The functions and modules that hold the line, innermost first, when the file parses: the
    // nearest functions above it can be helpers an edit put inside the function the error is in.
    if let Some(names) = enclosing(text, line).filter(|n| !n.is_empty()) {
        return names;
    }
    let lines: Vec<&str> = text.lines().take(line).collect();
    let mut out = Vec::new();
    let mut fns = 0;
    for l in lines.iter().rev() {
        let words: Vec<&str> = l
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty())
            .collect();
        for pair in words.windows(2) {
            if pair[0] == "fn" && fns < 3 {
                fns += 1;
                out.push(pair[1].to_owned());
            }
            if pair[0] == "mod" && l.trim_end().ends_with('{') {
                out.push(pair[1].to_owned());
                return out;
            }
        }
    }
    out
}

/// The functions and modules of `text` whose bodies hold line `line` (1-based), innermost
/// first; `None` if it doesn't parse.
fn enclosing(text: &str, line: usize) -> Option<Vec<String>> {
    use syn::visit::Visit;
    struct Holders {
        line: usize,
        out: Vec<String>,
    }
    impl Holders {
        fn holds(&self, from: proc_macro2::Span, body: &syn::token::Brace) -> bool {
            from.start().line <= self.line && self.line <= body.span.close().end().line
        }
    }
    impl<'ast> Visit<'ast> for Holders {
        fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
            if self.holds(f.sig.fn_token.span, &f.block.brace_token) {
                self.out.push(f.sig.ident.to_string());
            }
            syn::visit::visit_item_fn(self, f);
        }
        fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
            if self.holds(f.sig.fn_token.span, &f.block.brace_token) {
                self.out.push(f.sig.ident.to_string());
            }
            syn::visit::visit_impl_item_fn(self, f);
        }
        fn visit_trait_item_fn(&mut self, f: &'ast syn::TraitItemFn) {
            if let Some(block) = &f.default
                && self.holds(f.sig.fn_token.span, &block.brace_token)
            {
                self.out.push(f.sig.ident.to_string());
            }
            syn::visit::visit_trait_item_fn(self, f);
        }
        fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
            if let Some((brace, _)) = &m.content
                && self.holds(m.mod_token.span, brace)
            {
                self.out.push(m.ident.to_string());
            }
            syn::visit::visit_item_mod(self, m);
        }
    }
    let file = syn::parse_file(text).ok()?;
    let mut holders = Holders {
        line,
        out: Vec::new(),
    };
    holders.visit_file(&file);
    holders.out.reverse();
    Some(holders.out)
}

/// Whether `m`'s edits name any of `names`.
pub fn names_any(m: &Manifest, names: &[String]) -> bool {
    let Some(native) = &m.native else {
        return false;
    };
    let has = |n: &str| names.iter().any(|w| w == n);
    native.module.iter().any(|row| has(&row.name))
        || native
            .mixin
            .iter()
            .any(|row| has(&row.id) || row.target.rsplit("::").next().is_some_and(has))
}

/// Copies the folder `from` to the new folder `to`.
pub fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    copy_tree(from, to)
}

/// Rust code without its whitespace and `//` comments, to compare code the tool reformatted.
pub fn squash(code: &str) -> String {
    code.lines()
        .map(|line| match line.find("//") {
            Some(at) => &line[..at],
            None => line,
        })
        .flat_map(|line| line.chars().filter(|c| !c.is_whitespace()))
        .collect()
}

/// Whether the error on line `line` (1-based) of `text` (a game file after the edits) is in code
/// from the bundle in `dir`: a mod's helpers and modules reach the game reformatted but
/// otherwise as written. The line alone, or with a neighbour or two when it is too short to tell
/// (`}`, `.ready`), has to be in one of the bundle's files.
pub fn code_from(text: &str, line: usize, dir: &Path) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    if line == 0 || line > lines.len() {
        return false;
    }
    let at = line - 1;
    let sources: Vec<String> = files(dir)
        .map(|files| {
            files
                .iter()
                .filter(|(name, _)| name.ends_with(".rs"))
                .filter_map(|(_, path)| fs::read_to_string(path).ok())
                .map(|text| squash(&text))
                .collect()
        })
        .unwrap_or_default();
    let windows = [(0, 0), (1, 0), (0, 1), (1, 1), (2, 1), (1, 2), (2, 2)];
    windows.iter().any(|&(before, after)| {
        let (from, to) = (at.saturating_sub(before), (at + after).min(lines.len() - 1));
        let code = squash(&lines[from..=to].join("\n"));
        let code = code.trim_end_matches([',', ';', '{']);
        code.len() >= 8 && sources.iter().any(|s| s.contains(code))
    })
}

/// Whether a mod's source `text` draws into Horizon's one shared mod image (the HUD atlas slot
/// `horizon/modimage`): by uploading to it or by drawing or patching its sprite.
pub fn uses_mod_image(text: &str) -> bool {
    text.contains("MOD_IMAGE_SPRITE")
        || text.contains("\"horizon/modimage\"")
        || text.contains(".mod_image(")
        || text.contains("native_mod_image(")
}
