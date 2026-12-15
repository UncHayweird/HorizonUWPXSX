//! Game code under a feature nothing turns on. The mixin tool refuses a target whose body holds
//! a `cfg` it can't settle, and Horizon keeps some test-only code behind a feature
//! (`#[cfg(feature = "state-digest")]`) that no manifest and no build names. In the copy the
//! tool reads, that code is taken out and a `cfg` it settles as true is dropped: the build
//! compiles the same code.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use syn::visit_mut::VisitMut;

/// Every name a manifest under `roots` gives as a string (a feature list's entries, a
/// dependency's `features`, `dep/feature` by its feature), and `extra` (the features a build
/// names on its command line). A feature none of them names is never turned on.
pub fn named_features(roots: &[&Path], extra: &str) -> Result<BTreeSet<String>, String> {
    let mut out: BTreeSet<String> = extra
        .split([',', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.rsplit('/').next().unwrap_or(s).to_owned())
        .collect();
    for root in roots {
        manifests(root, &mut |text| {
            let value: toml::Value = toml::from_str(text).map_err(|e| e.to_string())?;
            strings(&value, &mut out);
            Ok(())
        })?;
    }
    Ok(out)
}

fn manifests(dir: &Path, each: &mut dyn FnMut(&str) -> Result<(), String>) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if name == "target" || name == ".git" || name == "mods" {
                continue;
            }
            manifests(&path, each)?;
        } else if name == "Cargo.toml" {
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            each(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

fn strings(value: &toml::Value, out: &mut BTreeSet<String>) {
    match value {
        toml::Value::String(s) => {
            let name = s.rsplit('/').next().unwrap_or(s);
            out.insert(name.trim_start_matches("dep:").to_owned());
        }
        toml::Value::Array(items) => items.iter().for_each(|v| strings(v, out)),
        toml::Value::Table(table) => table.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

/// The features a crate's manifest defines that no name in `named` turns on.
pub fn dead_features(manifest: &str, named: &BTreeSet<String>) -> Vec<String> {
    let Ok(value) = toml::from_str::<toml::Value>(manifest) else {
        return Vec::new();
    };
    value
        .get("features")
        .and_then(toml::Value::as_table)
        .map(|features| {
            features
                .keys()
                .filter(|f| *f != "default" && !named.contains(*f))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

/// `text` with the code under `dead` features taken out; `None` when it has none.
pub fn resolved(text: &str, dead: &BTreeSet<String>) -> Option<String> {
    if !dead.iter().any(|f| text.contains(&format!("\"{f}\""))) {
        return None;
    }
    // A file syn can't read stays as it is: the tool says what it can't take.
    let Ok(mut file) = syn::parse_file(text) else {
        return None;
    };
    let mut settle = Settle {
        dead,
        changed: false,
    };
    settle.visit_file_mut(&mut file);
    settle.changed.then(|| prettyplease::unparse(&file))
}

struct Settle<'a> {
    dead: &'a BTreeSet<String>,
    changed: bool,
}

impl Settle<'_> {
    /// What a `cfg` predicate is in this build, when its dead features (and `test`) settle it.
    fn eval(&self, meta: &syn::Meta) -> Option<bool> {
        match meta {
            syn::Meta::Path(path) if path.is_ident("test") => Some(false),
            syn::Meta::NameValue(nv) if nv.path.is_ident("feature") => match &nv.value {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) if self.dead.contains(&s.value()) => Some(false),
                _ => None,
            },
            syn::Meta::List(list) => {
                let args = list
                    .parse_args_with(
                        syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
                    )
                    .ok()?;
                let values: Vec<Option<bool>> = args.iter().map(|m| self.eval(m)).collect();
                if list.path.is_ident("not") {
                    match values.as_slice() {
                        [v] => v.map(|v| !v),
                        _ => None,
                    }
                } else if list.path.is_ident("all") {
                    if values.contains(&Some(false)) {
                        Some(false)
                    } else if values.iter().all(|v| *v == Some(true)) {
                        Some(true)
                    } else {
                        None
                    }
                } else if list.path.is_ident("any") {
                    if values.contains(&Some(true)) {
                        Some(true)
                    } else if values.iter().all(|v| *v == Some(false)) {
                        Some(false)
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Whether the node with `attrs` stays: `false` when a `cfg` of it is settled false. A
    /// `cfg` settled true and a `cfg_attr` settled false are dropped.
    fn keep(&mut self, attrs: &mut Vec<syn::Attribute>) -> bool {
        let mut keep = true;
        let before = attrs.len();
        attrs.retain(|attr| {
            if attr.path().is_ident("cfg") {
                match attr
                    .parse_args::<syn::Meta>()
                    .ok()
                    .and_then(|m| self.eval(&m))
                {
                    Some(false) => {
                        keep = false;
                        true
                    }
                    Some(true) => false,
                    None => true,
                }
            } else if attr.path().is_ident("cfg_attr") {
                let first = attr
                    .parse_args_with(
                        syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
                    )
                    .ok()
                    .and_then(|args| args.first().cloned());
                !matches!(first.map(|m| self.eval(&m)), Some(Some(false)))
            } else {
                true
            }
        });
        if !keep || attrs.len() != before {
            self.changed = true;
        }
        keep
    }

    fn items(&mut self, items: &mut Vec<syn::Item>) {
        items.retain_mut(|item| match item_attrs(item) {
            Some(attrs) => self.keep(attrs),
            None => true,
        });
    }
}

fn item_attrs(item: &mut syn::Item) -> Option<&mut Vec<syn::Attribute>> {
    use syn::Item::*;
    Some(match item {
        Const(i) => &mut i.attrs,
        Enum(i) => &mut i.attrs,
        ExternCrate(i) => &mut i.attrs,
        Fn(i) => &mut i.attrs,
        ForeignMod(i) => &mut i.attrs,
        Impl(i) => &mut i.attrs,
        Macro(i) => &mut i.attrs,
        Mod(i) => &mut i.attrs,
        Static(i) => &mut i.attrs,
        Struct(i) => &mut i.attrs,
        Trait(i) => &mut i.attrs,
        TraitAlias(i) => &mut i.attrs,
        Type(i) => &mut i.attrs,
        Union(i) => &mut i.attrs,
        Use(i) => &mut i.attrs,
        _ => return None,
    })
}

fn expr_attrs(expr: &mut syn::Expr) -> Option<&mut Vec<syn::Attribute>> {
    use syn::Expr::*;
    Some(match expr {
        Array(e) => &mut e.attrs,
        Assign(e) => &mut e.attrs,
        Async(e) => &mut e.attrs,
        Await(e) => &mut e.attrs,
        Binary(e) => &mut e.attrs,
        Block(e) => &mut e.attrs,
        Break(e) => &mut e.attrs,
        Call(e) => &mut e.attrs,
        Cast(e) => &mut e.attrs,
        Closure(e) => &mut e.attrs,
        Continue(e) => &mut e.attrs,
        Field(e) => &mut e.attrs,
        ForLoop(e) => &mut e.attrs,
        If(e) => &mut e.attrs,
        Index(e) => &mut e.attrs,
        Let(e) => &mut e.attrs,
        Lit(e) => &mut e.attrs,
        Loop(e) => &mut e.attrs,
        Macro(e) => &mut e.attrs,
        Match(e) => &mut e.attrs,
        MethodCall(e) => &mut e.attrs,
        Paren(e) => &mut e.attrs,
        Path(e) => &mut e.attrs,
        Range(e) => &mut e.attrs,
        Reference(e) => &mut e.attrs,
        Return(e) => &mut e.attrs,
        Struct(e) => &mut e.attrs,
        Try(e) => &mut e.attrs,
        Tuple(e) => &mut e.attrs,
        Unary(e) => &mut e.attrs,
        Unsafe(e) => &mut e.attrs,
        While(e) => &mut e.attrs,
        _ => return None,
    })
}

impl VisitMut for Settle<'_> {
    fn visit_file_mut(&mut self, file: &mut syn::File) {
        self.items(&mut file.items);
        syn::visit_mut::visit_file_mut(self, file);
    }

    fn visit_item_mod_mut(&mut self, m: &mut syn::ItemMod) {
        if let Some((_, items)) = &mut m.content {
            self.items(items);
        }
        syn::visit_mut::visit_item_mod_mut(self, m);
    }

    fn visit_item_impl_mut(&mut self, i: &mut syn::ItemImpl) {
        i.items.retain_mut(|item| match item {
            syn::ImplItem::Const(c) => self.keep(&mut c.attrs),
            syn::ImplItem::Fn(f) => self.keep(&mut f.attrs),
            syn::ImplItem::Type(t) => self.keep(&mut t.attrs),
            syn::ImplItem::Macro(m) => self.keep(&mut m.attrs),
            _ => true,
        });
        syn::visit_mut::visit_item_impl_mut(self, i);
    }

    fn visit_item_trait_mut(&mut self, t: &mut syn::ItemTrait) {
        t.items.retain_mut(|item| match item {
            syn::TraitItem::Const(c) => self.keep(&mut c.attrs),
            syn::TraitItem::Fn(f) => self.keep(&mut f.attrs),
            syn::TraitItem::Type(t) => self.keep(&mut t.attrs),
            syn::TraitItem::Macro(m) => self.keep(&mut m.attrs),
            _ => true,
        });
        syn::visit_mut::visit_item_trait_mut(self, t);
    }

    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        block.stmts.retain_mut(|stmt| match stmt {
            syn::Stmt::Local(l) => self.keep(&mut l.attrs),
            syn::Stmt::Item(i) => item_attrs(i).is_none_or(|a| self.keep(a)),
            syn::Stmt::Expr(e, _) => expr_attrs(e).is_none_or(|a| self.keep(a)),
            syn::Stmt::Macro(m) => self.keep(&mut m.attrs),
        });
        syn::visit_mut::visit_block_mut(self, block);
    }

    fn visit_expr_match_mut(&mut self, m: &mut syn::ExprMatch) {
        m.arms.retain_mut(|arm| self.keep(&mut arm.attrs));
        syn::visit_mut::visit_expr_match_mut(self, m);
    }

    fn visit_fields_named_mut(&mut self, fields: &mut syn::FieldsNamed) {
        let all = std::mem::take(&mut fields.named);
        fields.named = all
            .into_iter()
            .filter_map(|mut f| self.keep(&mut f.attrs).then_some(f))
            .collect();
        syn::visit_mut::visit_fields_named_mut(self, fields);
    }

    fn visit_expr_struct_mut(&mut self, s: &mut syn::ExprStruct) {
        let all = std::mem::take(&mut s.fields);
        s.fields = all
            .into_iter()
            .filter_map(|mut f| self.keep(&mut f.attrs).then_some(f))
            .collect();
        syn::visit_mut::visit_expr_struct_mut(self, s);
    }

    fn visit_item_enum_mut(&mut self, e: &mut syn::ItemEnum) {
        let all = std::mem::take(&mut e.variants);
        e.variants = all
            .into_iter()
            .filter_map(|mut v| self.keep(&mut v.attrs).then_some(v))
            .collect();
        syn::visit_mut::visit_item_enum_mut(self, e);
    }
}
