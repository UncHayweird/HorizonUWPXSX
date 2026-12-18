//! The prepare probe (build 56, unofficial Xbox port): the first steps of the console making its
//! own game files, each said in `output.txt`. Sign-in confirms ownership with Microsoft now; the
//! pinned files come from Mojang into LocalState (`mojang`); horizon-prepare's own import checks
//! them, as on a PC; then one Java virtual machine in Sunset's process (`java_vm`) starts Mojang's
//! code in separate class loaders, as horizon-prepare's separate Java processes would, and runs
//! Mojang's data generator (`xbox/prepare-java`). Its reports are compared with the ones the
//! PC made, when LocalState has those.
//!
//! The downloaded files stay in `LocalState\minecraft` and `LocalState\prepare`: never in the
//! package, and never sent anywhere.

use std::path::{Path, PathBuf};

use crate::account::{self, Endpoints};
use crate::mojang::{self, Layout, Pins, RESEARCH_LOCK};

/// The class `xbox/prepare-java` gives the probe.
#[cfg(target_vendor = "uwp")]
const CLASS: &str = "sunset/prepare/Probe";

/// The file at the top of a prepared game data folder.
const MANIFEST: &str = "horizon-resources.json";

/// The prepared game files in LocalState (`state`), as the host finds them: `resources`, or the
/// one other folder holding the manifest.
pub fn prepared_resources(state: &Path) -> Option<PathBuf> {
    let named = state.join("resources");
    if named.join(MANIFEST).is_file() {
        return Some(named);
    }
    let found: Vec<PathBuf> = std::fs::read_dir(state)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join(MANIFEST).is_file())
        .collect();
    match found.as_slice() {
        [only] => Some(only.clone()),
        _ => None,
    }
}

/// This build has the Java runtime and the probe's jar (`java=true` CI builds; never a release).
pub fn available() -> bool {
    java().is_some()
}

/// Java already started in this app start (it starts once per process).
pub fn java_started() -> bool {
    #[cfg(target_vendor = "uwp")]
    {
        crate::java_vm::started()
    }
    #[cfg(not(target_vendor = "uwp"))]
    {
        false
    }
}

/// The package's `java` folder, when it has the runtime and `sunset-prepare.jar`.
fn java() -> Option<PathBuf> {
    #[cfg(target_vendor = "uwp")]
    {
        crate::java_vm::java_folder().filter(|j| j.join("sunset-prepare.jar").is_file())
    }
    #[cfg(not(target_vendor = "uwp"))]
    {
        None
    }
}

/// Runs the probe for LocalState `state`, saying each step in `step` and the download's progress
/// in `progress`. Blocking: run it on a worker. The line for the player, or why it stopped.
pub fn run(
    state: &Path,
    progress: &mojang::Progress,
    step: &dyn Fn(&str),
) -> Result<String, String> {
    let say = |line: &str| {
        println!("Prepare probe: {line}");
        step(line);
    };
    // Before anything is downloaded: without Java the test can't finish.
    let java = java().ok_or("This build has no Java runtime.")?;
    if java_started() {
        return Err("Java already ran in this app start: close Sunset and open it again.".into());
    }
    let started = std::time::Instant::now();
    say("Checking with Microsoft that this account owns Java Edition…");
    let owner = account::confirm_ownership(&Endpoints::live(), state)?;
    say("Ownership confirmed. Downloading the game's jars and libraries from Mojang…");

    let layout = Layout { minecraft: state.join("minecraft") };
    mojang::download(&owner, &layout, progress)?;
    say(&format!("Downloaded ({}).", progress.line()));
    // The assets don't stop the Java step: a failure is said, Java still runs, and the test
    // ends with it.
    say("Downloading the sounds, fonts, languages, title panorama and built-in packs from Mojang…");
    let mut asset_error = match mojang::download_assets(&owner, &layout, progress) {
        Ok(assets) => {
            say(&format!(
                "Assets downloaded: {} files ({} already here), {} MB fetched in {} s.",
                assets.files,
                assets.kept,
                assets.bytes / 1_000_000,
                assets.seconds
            ));
            None
        }
        Err(why) => {
            say(&format!("The asset download stopped: {why}"));
            Some(why)
        }
    };

    let pins = Pins::read()?;
    let root = state.join("prepare").join("root");
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    std::fs::write(root.join("research-lock.json"), RESEARCH_LOCK)
        .map_err(|e| format!("research-lock.json: {e}"))?;
    say("Checking the files with horizon-prepare's import…");
    let lock = horizon_prepare::artifacts::Lock::read(&root)?;
    let log = |line: &str| println!("Prepare probe: horizon-prepare: {line}");
    horizon_prepare::artifacts::import(
        &root,
        &lock,
        Some(&layout.minecraft),
        &horizon_prepare::artifacts::Inputs::default(),
        Some(&layout.server_jar(&pins.version)),
        &log,
    )?;
    let checked = horizon_prepare::artifacts::verify(&lock)?;
    // The assets as a full preparation copies them, into the test's own resources folder
    // (`root`'s `.local/horizon-client/<version>`), never the one the game plays from.
    let copying = std::time::Instant::now();
    for kind in horizon_prepare::ASSET_KINDS {
        if asset_error.is_some() {
            break;
        }
        match horizon_prepare::add_assets(
            kind,
            &root,
            None,
            Some(&layout.minecraft),
            &horizon_prepare::artifacts::Inputs::default(),
            &log,
        ) {
            Ok(to) => say(&format!("horizon-prepare {kind}: copied into {}.", to.display())),
            Err(e) => {
                let why = format!("horizon-prepare {kind}: {e}");
                say(&format!("The asset import stopped: {why}"));
                asset_error = Some(why);
            }
        }
    }
    if asset_error.is_none() {
        say(&format!("Assets imported in {} s.", copying.elapsed().as_secs()));
    }
    let client_libraries = horizon_prepare::artifacts::client_libraries(&lock, &checked.manifest)?;
    let jar = |side: &str| checked.jars.get(side).cloned().ok_or(format!("no {side} jar"));
    let joined = |first: PathBuf, rest: &[PathBuf]| {
        std::iter::once(first)
            .chain(rest.iter().cloned())
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(";")
    };
    let server = joined(jar("server")?, &checked.libraries);
    let client = joined(jar("client")?, &client_libraries);
    say(&format!(
        "Import checked: {} server and {} client libraries.",
        checked.libraries.len(),
        client_libraries.len()
    ));

    run_java(&java, state, &root, &server, &client)?;
    if let Some(why) = asset_error {
        return Err(format!("Java ran, but the assets didn't: {why}"));
    }
    Ok(format!("Prepare test finished in {} s: send output.txt.", started.elapsed().as_secs()))
}

#[cfg(target_vendor = "uwp")]
fn run_java(
    java: &Path,
    state: &Path,
    root: &Path,
    server: &str,
    client: &str,
) -> Result<(), String> {
    let home = state.join("home");
    let temporary = home.join("java-temp");
    std::fs::create_dir_all(&temporary).map_err(|e| format!("{}: {e}", temporary.display()))?;
    let out = root.join(".local").join("datagen").join("out");
    let _ = std::fs::remove_dir_all(&out);
    let options = vec![
        format!("-Djava.class.path={}", java.join("sunset-prepare.jar").display()),
        // horizon-prepare gives its batched workers 2 GB; the launcher beside it takes about 1.
        "-Xmx2g".to_owned(),
        // The console gives Sunset 6 of the 8 processors Java sees.
        "-XX:ActiveProcessorCount=6".to_owned(),
        format!("-XX:ErrorFile={}", home.join("java-crash-%p.log").display()),
        "-Xlog:gc:stdout".to_owned(),
        format!("-Djava.io.tmpdir={}", temporary.display()),
        format!("-Duser.home={}", home.display()),
        "-Djava.awt.headless=true".to_owned(),
        // Each class loader's log4j would add a shutdown hook that keeps it alive.
        "-Dlog4j.shutdownHookEnabled=false".to_owned(),
    ];
    let pc = prepared_resources(state).map(|p| p.display().to_string()).unwrap_or_default();
    let argument = format!("server={server}\nclient={client}\nout={}\npc={pc}\n", out.display());
    crate::java_vm::call(options, CLASS, "run", &argument)
}

#[cfg(not(target_vendor = "uwp"))]
fn run_java(_: &Path, _: &Path, _: &Path, _: &str, _: &str) -> Result<(), String> {
    Err("The in-process Java runs only on the console.".into())
}
