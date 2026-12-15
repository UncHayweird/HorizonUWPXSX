//! Game functions the mods' mixins change in a crate the mods themselves use
//! (`horizon-mod-render`'s render places). Made there, the edits would have that crate use the
//! mods that use it, which cargo refuses; so the crate is left as it is and the edited functions
//! are compiled as copies in `sunset-native-mods`, which installs each in the crate's
//! `sunset_replaced` slot for it at start.

use std::collections::BTreeSet;

use proc_macro2::{Delimiter, Group, Spacing, TokenStream, TokenTree};
use quote::ToTokens;

/// The module a static build keeps its copies' slots in (Sunset's, in the game crate).
const SLOTS: &str = "sunset_replaced";

/// What the copies add to `sunset-native-mods`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Replaced {
    /// The copies: a module per Horizon file, each with an `install` function.
    pub modules: Vec<(String, String)>,
    /// The mods the copies call, by (library name, mod id).
    pub uses: Vec<(String, String)>,
    /// Dependency lines the copies need (the copied crate's own).
    pub deps: Vec<String>,
}

/// Whether the edits to this Horizon file are compiled as copies: it keeps slots for them.
pub fn is_copied(text: &str) -> bool {
    text.contains(&format!("pub mod {SLOTS}"))
}

/// Where the copies find the mods: `crate::list::replaced_mods::<library>`.
pub const MODS_PATH: &str = "crate::list::replaced_mods";

/// The copies of the functions the tool changed from `staged` (Horizon's file as the tool read
/// it) to `edited` (its output), for module `module` (its crate's library name, then its
/// modules): the module's items (the file's own imports, the copies, `install`). `libs` are the
/// code mods' library names; the ones the copies name go in `used`. Refused when the tool
/// changed anything but functions this file keeps slots for.
pub fn copies(
    staged: &str,
    edited: &str,
    module: &[String],
    libs: &BTreeSet<String>,
    used: &mut BTreeSet<String>,
) -> Result<String, String> {
    let parse = |text: &str| syn::parse_file(text).map_err(|e| e.to_string());
    // The tool prints what it writes with prettyplease, which writes some code differently
    // (a closure's body in braces): Horizon's file as it would print it.
    let staged = parse(&prettyplease::unparse(&parse(staged)?))?;
    let edited = parse(edited)?;
    let slots = slots(&staged);
    let mut changed: Vec<syn::ItemFn> = Vec::new();
    let mut restored = edited.clone();
    for item in &mut restored.items {
        let syn::Item::Fn(f) = item else {
            continue;
        };
        let Some(before) = staged.items.iter().find_map(|i| match i {
            syn::Item::Fn(o) if o.sig.ident == f.sig.ident => Some(o),
            _ => None,
        }) else {
            continue;
        };
        if tokens(before) == tokens(f) {
            continue;
        }
        let name = f.sig.ident.to_string();
        if !slots.contains(&name) {
            return Err(format!("`{name}` has no slot for an edited copy"));
        }
        changed.push(f.clone());
        *f = before.clone();
    }
    if tokens(&restored) != tokens(&staged) {
        return Err("the edits reach past the functions this build can copy".into());
    }
    if changed.is_empty() {
        return Ok(String::new());
    }
    let here = module.join("::");
    let mut items: Vec<syn::Item> = vec![syn::parse_str(&format!("use {here}::*;")).unwrap()];
    let rewrite = |item: &dyn ToTokens, used: &mut BTreeSet<String>| -> Result<syn::Item, String> {
        let out = paths(item.to_token_stream(), module, libs, used);
        syn::parse2(out).map_err(|e| e.to_string())
    };
    // The file's own imports (its public ones come with the glob above).
    for item in &staged.items {
        if let syn::Item::Use(u) = item
            && !matches!(u.vis, syn::Visibility::Public(_))
        {
            items.push(rewrite(u, used)?);
        }
    }
    let mut install = String::new();
    for mut f in changed {
        f.attrs.retain(|a| {
            let path: Vec<String> = a
                .path()
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            !matches!(path.as_slice(), [d] if d == "doc" || d == "inline")
                && path != ["horizon_mod_api_macros", "replaceable"]
        });
        f.vis = syn::Visibility::Inherited;
        let name = f.sig.ident.to_string();
        install += &format!("    let _ = {here}::{SLOTS}::{name}.set({name});\n");
        items.push(rewrite(&f, used)?);
    }
    items.push(
        syn::parse_str(&format!("pub(super) fn install() {{\n{install}}}"))
            .map_err(|e| e.to_string())?,
    );
    let file = syn::File {
        shebang: None,
        attrs: Vec::new(),
        items,
    };
    Ok(prettyplease::unparse(&file))
}

/// The names of the slots in `file`'s `sunset_replaced` module.
fn slots(file: &syn::File) -> BTreeSet<String> {
    file.items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Mod(m) if m.ident == SLOTS => m.content.as_ref(),
            _ => None,
        })
        .flat_map(|(_, items)| items)
        .filter_map(|item| match item {
            syn::Item::Static(s) => Some(s.ident.to_string()),
            _ => None,
        })
        .collect()
}

fn tokens(item: &dyn ToTokens) -> String {
    item.to_token_stream().to_string()
}

/// `stream` with each path that starts at `crate`, `self` or `super` (of `module`) or at a
/// mod's library (in `libs`) written from outside: from the copied crate, and from
/// [`MODS_PATH`]. Macro bodies too.
/// Keywords that may stand before a path that starts with `::`.
pub const KEYWORDS: [&str; 28] = [
    "as", "async", "await", "box", "break", "const", "continue", "dyn", "else", "for", "if",
    "impl", "in", "let", "loop", "match", "move", "mut", "pub", "ref", "return", "static", "type",
    "unsafe", "use", "where", "while", "yield",
];

pub fn paths(
    stream: TokenStream,
    module: &[String],
    libs: &BTreeSet<String>,
    used: &mut BTreeSet<String>,
) -> TokenStream {
    let input: Vec<TokenTree> = stream.into_iter().collect();
    let mut out: Vec<TokenTree> = Vec::new();
    for (i, token) in input.iter().enumerate() {
        let TokenTree::Ident(ident) = token else {
            if let TokenTree::Group(g) = token {
                let mut group = Group::new(g.delimiter(), paths(g.stream(), module, libs, used));
                group.set_span(g.span());
                out.push(group.into());
            } else {
                out.push(token.clone());
            }
            continue;
        };
        let name = ident.to_string();
        let sep = |k: usize, spacing: Option<Spacing>| {
            matches!(input.get(k), Some(TokenTree::Punct(p)) if p.as_char() == ':'
                && spacing.is_none_or(|s| p.spacing() == s))
        };
        let before_sep = sep(i + 1, Some(Spacing::Joint)) && sep(i + 2, None);
        let n = out.len();
        let colons =
            |k: usize| matches!(out.get(k), Some(TokenTree::Punct(p)) if p.as_char() == ':');
        let leading = n >= 2 && colons(n - 2) && colons(n - 1);
        let first = if leading {
            // `if ::lib::f()`: a keyword before the colons doesn't make them a path's.
            !matches!(out.get(n.wrapping_sub(3)), Some(TokenTree::Ident(i)) if !KEYWORDS.contains(&i.to_string().as_str()))
                && !matches!(out.get(n.wrapping_sub(3)), Some(TokenTree::Punct(p)) if p.as_char() == '>')
                && !matches!(out.get(n.wrapping_sub(3)), Some(TokenTree::Group(g)) if g.delimiter() != Delimiter::Brace)
        } else {
            !matches!(out.last(), Some(TokenTree::Punct(p)) if p.as_char() == '.' || p.as_char() == '$')
        };
        let replacement = if !before_sep || !first {
            None
        } else if leading {
            // `::lib::…`: only a crate.
            libs.contains(&name).then(|| {
                used.insert(name.clone());
                format!("{MODS_PATH}::{name}")
            })
        } else {
            match name.as_str() {
                "crate" => Some(module[0].clone()),
                "self" => Some(module.join("::")),
                "super" if module.len() > 1 => Some(module[..module.len() - 1].join("::")),
                _ if libs.contains(&name) => {
                    used.insert(name.clone());
                    Some(format!("{MODS_PATH}::{name}"))
                }
                _ => None,
            }
        };
        match replacement {
            Some(path) => {
                if leading {
                    out.truncate(n - 2);
                }
                out.extend(path.parse::<TokenStream>().expect("a path"));
            }
            None => out.push(token.clone()),
        }
    }
    out.into_iter().collect()
}

/// The module path of Horizon file `name` (`crates/<dir>/src/…`) in its crate, `lib` its
/// library name: `crates/horizon-mod-render/src/render.rs` → `mod_render::render`.
pub fn module_of(name: &str, lib: &str) -> Option<Vec<String>> {
    let rest = name.strip_prefix("crates/")?;
    let (_, file) = rest.split_once("/src/")?;
    let file = file.strip_suffix(".rs")?;
    let mut out = vec![lib.to_owned()];
    let parts: Vec<&str> = file.split('/').collect();
    for (k, part) in parts.iter().enumerate() {
        let last = k + 1 == parts.len();
        if last && (*part == "mod" || (k == 0 && (*part == "lib" || *part == "main"))) {
            continue;
        }
        out.push((*part).to_owned());
    }
    Some(out)
}

/// The dependency lines a copy of a file of the crate with manifest `cargo` (in folder `dir`
/// under `horizon/crates/`, library `lib`) needs in `sunset-native-mods`: the crate, and its
/// registry dependencies as it names them. Its path dependencies the copies reach through it.
pub fn deps(cargo: &str, dir: &str, lib: &str) -> Result<Vec<String>, String> {
    let doc: toml_edit::DocumentMut = cargo.parse().map_err(|e| format!("{dir}: {e}"))?;
    let package = doc
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(|n| n.as_str())
        .ok_or_else(|| format!("{dir}: no package name"))?;
    let mut out = vec![format!(
        "{lib} = {{ package = {package:?}, path = \"../../horizon/crates/{dir}\" }}"
    )];
    let mut tables: Vec<&dyn toml_edit::TableLike> = Vec::new();
    if let Some(t) = doc.get("dependencies").and_then(|t| t.as_table_like()) {
        tables.push(t);
    }
    if let Some(targets) = doc.get("target").and_then(|t| t.as_table_like()) {
        for (_, target) in targets.iter() {
            if let Some(t) = target.get("dependencies").and_then(|t| t.as_table_like()) {
                tables.push(t);
            }
        }
    }
    for table in tables {
        for (name, item) in table.iter() {
            let local = item
                .as_table_like()
                .is_some_and(|t| t.contains_key("path") || t.contains_key("workspace"));
            if local
                || item
                    .as_table_like()
                    .is_some_and(|t| t.contains_key("optional"))
            {
                continue;
            }
            let value = match item {
                toml_edit::Item::Value(v) => v.clone().decorated("", "").to_string(),
                toml_edit::Item::Table(t) => {
                    let mut inline = toml_edit::InlineTable::new();
                    for (k, v) in t.iter() {
                        if let Some(v) = v.as_value() {
                            inline.insert(k, v.clone().decorated(" ", " "));
                        }
                    }
                    inline.to_string()
                }
                _ => continue,
            };
            let line = format!("{name} = {}", value.trim());
            if !out.contains(&line) {
                out.push(line);
            }
        }
    }
    Ok(out)
}

/// Whether `path` names a copied Horizon file's place in the check's errors: the copies sit in
/// `sunset-native-mods`' `src/list.rs`.
pub fn in_copies(path: &str) -> bool {
    let path = path.replace('\\', "/");
    path == "src/list.rs" || path.ends_with("native-mods/src/list.rs")
}

/// `name`'s folder under `crates/`.
pub fn crate_dir(name: &str) -> Option<&str> {
    name.strip_prefix("crates/")?.split('/').next()
}
