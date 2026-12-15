//! `sunset-native-gen <repository root> [mod ids…]`: compiles the native mods named in
//! `xbox/native-mods.txt` and on the command line into the console build (see the library).
//! Mods it can't build are left out with the reason; the build goes on without them. Prints a
//! summary, also to the CI run's page, and the number compiled in as `count` for later steps.
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use horizon_mod_package::index::{self, Index, Kind};
use sunset_launcher::registry;
use sunset_native_gen::{
    Built, ROOT_FROM_MOD, adapt_cargo, crate_toml, ids, list_rs, missing, refusal, unpack,
};

const GAME: &str = "26.3";

struct Fetched {
    built: Built,
    manifest: horizon_mod_package::manifest::Manifest,
    hmod: PathBuf,
}

fn main() {
    let mut args = std::env::args().skip(1);
    let root = PathBuf::from(args.next().expect("give the repository root"));
    let mut text = fs::read_to_string(root.join("xbox/native-mods.txt")).unwrap_or_default();
    for arg in args {
        text = text + "\n" + &arg;
    }
    let wanted = ids(&text);
    let crate_dir = root.join("xbox/native-mods");
    let mods_dir = crate_dir.join("mods");
    let work = mods_dir.join(".work");
    let package = crate_dir.join("package/horizon-native-mods");
    for dir in [&mods_dir, &package] {
        let _ = fs::remove_dir_all(dir);
    }
    fs::create_dir_all(&work).expect("make xbox/native-mods/mods/.work");
    fs::create_dir_all(&package).expect("make xbox/native-mods/package");

    let mut left_out: Vec<(String, String)> = Vec::new();
    let mut fetched: Vec<Fetched> = Vec::new();
    if !wanted.is_empty() {
        match registry_index(&work) {
            Ok(index) => {
                for id in &wanted {
                    match fetch(&index, id, &work) {
                        Ok(f) => fetched.push(f),
                        Err(why) => left_out.push((id.clone(), why)),
                    }
                }
            }
            Err(why) => left_out.extend(wanted.iter().map(|id| (id.clone(), why.clone()))),
        }
    }
    // A mod whose required mods are left out can't start either.
    loop {
        let ids: Vec<String> = fetched.iter().map(|f| f.built.id.clone()).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let Some(n) = fetched
            .iter()
            .position(|f| !missing(&f.manifest, &ids).is_empty())
        else {
            break;
        };
        let f = fetched.remove(n);
        let needs = missing(&f.manifest, &ids).join(", ");
        left_out.push((f.built.id, format!("it needs {needs}: add it to the list")));
    }
    let mut built = Vec::new();
    for f in fetched {
        match place(&f, &mods_dir, &package) {
            Ok(package_name) => built.push(Built {
                package: package_name,
                ..f.built
            }),
            Err(why) => left_out.push((f.built.id, why)),
        }
    }

    let base =
        fs::read_to_string(crate_dir.join("Cargo.toml")).expect("read xbox/native-mods/Cargo.toml");
    fs::write(crate_dir.join("Cargo.toml"), crate_toml(&base, &built)).expect("write Cargo.toml");
    fs::write(crate_dir.join("src/list.rs"), list_rs(&built)).expect("write src/list.rs");

    let summary = summary(&built, &left_out);
    print!("{summary}");
    append_env("GITHUB_STEP_SUMMARY", &summary);
    append_env("GITHUB_OUTPUT", &format!("count={}\n", built.len()));
}

/// Downloads `url` with curl (on the build machines, and it uses the system's certificates),
/// refusing more than `max` bytes.
fn get(url: &str, max: u64) -> Result<Vec<u8>, String> {
    let out = std::process::Command::new("curl")
        .args([
            "-sSfL",
            "--retry",
            "3",
            "--max-filesize",
            &max.to_string(),
            url,
        ])
        .output()
        .map_err(|e| format!("curl: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{url}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

/// Horizon's registry list, checked with its signature (the launcher's own sync).
fn registry_index(work: &Path) -> Result<Index, String> {
    let (dist, game) = (work.join("dist"), work.join("game"));
    registry::sync_with(&dist, &game, &get)
        .map_err(|e| format!("Horizon's registry couldn't be read: {e}"))?;
    let text = index::record::read(&game, None).map_err(|e| format!("registry: {e}"))?;
    Index::parse(&text).map_err(|e| format!("registry: {e}"))
}

/// Downloads and checks the newest version of native mod `id` that this game can load.
fn fetch(index: &Index, id: &str, work: &Path) -> Result<Fetched, String> {
    let p = index.project(id).ok_or("it isn't in Horizon's registry")?;
    if p.kind != Kind::NativeMod {
        return Err(format!(
            "{} isn't a native mod (install it from the launcher)",
            p.name
        ));
    }
    let v = index
        .installable(p, GAME)
        .filter(|v| index.revoked(&p.id, &v.file.sha256).is_none())
        .ok_or_else(|| format!("{} has no version for {GAME}", p.name))?;
    let hmod = work.join(format!("{id}.hmod"));
    let bytes = get(&v.file.url, v.file.size)?;
    fs::write(&hmod, bytes).map_err(|e| format!("{}: {e}", hmod.display()))?;
    index::check_file(index, p, v, &hmod)?;
    let manifest = horizon_mod_package::packages::read_native(&hmod)
        .map_err(|e| e.to_string())?
        .manifest;
    if manifest.id != id {
        return Err(format!("its package is named {}", manifest.id));
    }
    if let Some(why) = refusal(&manifest) {
        return Err(why);
    }
    let built = Built {
        id: id.to_owned(),
        package: String::new(),
        version: manifest.version.clone(),
        side: format!("{:?}", manifest.side),
    };
    Ok(Fetched {
        built,
        manifest,
        hmod,
    })
}

/// Unpacks a mod's source for the build and its package for the app. Returns its Cargo name.
fn place(f: &Fetched, mods_dir: &Path, package: &Path) -> Result<String, String> {
    let dir = mods_dir.join(&f.built.id);
    unpack(&f.hmod, &dir)?;
    let cargo = dir.join("Cargo.toml");
    let text =
        fs::read_to_string(&cargo).map_err(|_| "its package has no Cargo.toml".to_owned())?;
    let (name, text) = adapt_cargo(&text, ROOT_FROM_MOD)?;
    fs::write(&cargo, text).map_err(|e| format!("{}: {e}", cargo.display()))?;
    let _ = fs::remove_file(dir.join("Cargo.lock"));
    // The game reads it again at start, by this name (`runtime::Runtime::load`).
    let shipped = package.join(&f.built.id);
    fs::copy(&f.hmod, &shipped).map_err(|e| format!("package: {e}"))?;
    horizon_mod_package::packages::read_native(&shipped).map_err(|e| e.to_string())?;
    Ok(name)
}

fn summary(built: &[Built], left_out: &[(String, String)]) -> String {
    let mut out = String::from("## Native mods\n\n");
    if built.is_empty() && left_out.is_empty() {
        return out + "None named: this build compiles no native mods.\n";
    }
    for b in built {
        out += &format!("- compiled in: **{}** {}\n", b.id, b.version);
    }
    for (id, why) in left_out {
        out += &format!("- left out: **{id}**: {why}\n");
    }
    out
}

fn append_env(var: &str, text: &str) {
    let Some(path) = std::env::var_os(var) else {
        return;
    };
    if let Ok(mut file) = fs::OpenOptions::new().append(true).create(true).open(path) {
        let _ = file.write_all(text.as_bytes());
    }
}
