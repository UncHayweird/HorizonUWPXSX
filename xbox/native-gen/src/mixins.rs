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
use std::collections::BTreeMap;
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
    inline_includes(dest)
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
        if let Some(inlined) = inlined(&text, dir, 0)? {
            fs::write(&path, inlined).map_err(|e| format!("{name}: {e}"))?;
        }
    }
    Ok(())
}

/// `text` with its item-level `include!("…");` lines replaced by the files they name (relative
/// to `dir`), followed into the files' own; `None` when there are none.
fn inlined(text: &str, dir: &Path, depth: usize) -> Result<Option<String>, String> {
    if depth > 8 {
        return Err("include!s nest too deep".into());
    }
    let mut out = String::new();
    let mut any = false;
    for line in text.split_inclusive('\n') {
        let included = line
            .trim()
            .strip_prefix("include!(\"")
            .and_then(|rest| rest.strip_suffix("\");"))
            .filter(|file| file.ends_with(".rs") && !file.contains(".."))
            .map(|file| dir.join(file))
            .filter(|file| file.is_file());
        let Some(file) = included else {
            out.push_str(line);
            continue;
        };
        let body = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        if body.lines().any(|l| l.trim_start().starts_with("#![")) {
            out.push_str(line);
            continue;
        }
        let body = plain_docs(&body);
        let body = inlined(&body, file.parent().unwrap_or(dir), depth + 1)?.unwrap_or(body);
        out.push_str(&body);
        if !body.ends_with('\n') {
            out.push('\n');
        }
        any = true;
    }
    Ok(any.then_some(out))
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
/// visibilities the written-out one doesn't have.
pub fn copy_back(
    names: &[String],
    out: &Path,
    staged: &Path,
    horizon: &Path,
) -> Result<(), String> {
    for name in names {
        if !name.ends_with(".rs") {
            return Err(format!(
                "the tool changed {name}, which this build doesn't take"
            ));
        }
        let to = horizon.join(name);
        let edited = fs::read_to_string(out.join(name)).map_err(|e| format!("{name}: {e}"))?;
        // Horizon's file as the export had it before the generated lists: its own includes
        // written out.
        let original = fs::read_to_string(&to).and_then(|text| {
            let dir = to.parent().unwrap_or(horizon);
            let full = inlined(&text, dir, 0).map_err(std::io::Error::other)?;
            Ok(full.unwrap_or(text))
        });
        let text = match (original, fs::read_to_string(staged.join(name))) {
            (Ok(original), Ok(staged)) if original != staged => {
                unmaterialize(&original, &staged, &edited).unwrap_or_else(|why| {
                    println!("game edits: {name}: {why}; it keeps the written-out list");
                    edited
                })
            }
            _ => edited,
        };
        let text = match fs::read_to_string(&to) {
            Ok(original) => with_headers(&original, &text),
            Err(_) => text,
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
    // A literal `include!("file.rs")` stays written out ([`inline_includes`]): the edit may be
    // in what it brought.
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
    /// item is defined, as the compiler names the file, and its name.
    pub private: Option<(String, String)>,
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
        let private = private_item(&v["message"], &message);
        if let Some(span) = spans.iter().find(|s| s["is_primary"] == true) {
            out.push(Place {
                file: span["file_name"].as_str().unwrap_or("").to_owned(),
                line: span["line_start"].as_u64().unwrap_or(0) as usize,
                message,
                code: span["text"][0]["text"].as_str().unwrap_or("").to_owned(),
                private,
            });
        }
    }
    out
}

/// A privacy error's item (E0624: a private method; E0603: a private function, struct…): the
/// file of the span the compiler says it is defined at, and its name (the message's first
/// `` `name` ``).
fn private_item(message: &serde_json::Value, text: &str) -> Option<(String, String)> {
    let code = message["code"]["code"].as_str()?;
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

/// `text` with the item `name` it defines (a `fn`, `struct`, `enum`, `mod`, `const`, `static`,
/// `type` or `trait`) made `pub`, wherever it is; `None` if there is none to change.
pub fn widened(text: &str, name: &str) -> Option<String> {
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

/// The names of the items around line `line` (1-based) of `text`: the innermost `mod name {`
/// and the nearest functions above it, as a mod's edit names them (a module's `name`, a
/// row's `id` or its target's last part).
pub fn names_around(text: &str, line: usize) -> Vec<String> {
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
