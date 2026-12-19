//! First start with no game files (build 64, unofficial Xbox port). When the console has no
//! prepared files, the game shows a screen that signs in and runs this: the player's ownership of
//! Java Edition is confirmed, the pinned files come from Mojang, and horizon-prepare makes the game
//! files ([`probe::make_files`]) into `LocalState\prepare\resources`. Only once they pass
//! horizon-prepare's own check are they renamed to `LocalState\resources`, where the host looks
//! first, so the game never finds a half-made folder. The app then restarts to use them.
//!
//! Mojang's files stay in LocalState (`minecraft`, `prepare`, `resources`): never in the package
//! and never sent anywhere.

use std::fs;
use std::path::{Path, PathBuf};

use crate::mojang;
use crate::probe::{self, MANIFEST};

/// The prefix of first start's lines in `output.txt`.
pub const PREFIX: &str = "Sunset setup";

/// The game files in `resources` (the folder the host chose) aren't prepared: no
/// `horizon-resources.json`. A folder that has one but is damaged isn't first start's to fix.
pub fn needed(resources: &Path) -> bool {
    !resources.join(MANIFEST).is_file()
}

/// This build can make the game files: it has the Java runtime and Sunset's jar (`java=true` CI
/// builds; never a release).
pub fn available() -> bool {
    probe::available()
}

/// Java can't be used again in this app start: it failed to start, or a call is stuck in it. Only
/// then does making the files again need a restart; Java that started fine is reused.
pub fn needs_restart() -> bool {
    #[cfg(target_vendor = "uwp")]
    {
        crate::java_vm::unusable()
    }
    #[cfg(not(target_vendor = "uwp"))]
    {
        false
    }
}

/// Where the files are made before they are put in place: beside horizon-prepare's `root`, not
/// directly in LocalState, so the host never takes them for the game's.
pub fn staging(state: &Path) -> PathBuf {
    state.join("prepare").join("resources")
}

/// Makes the game files for LocalState `state` and puts them in `state\resources`, saying each
/// step in `step` and the download's progress in `progress`. The player must be signed in.
/// Blocking: run it on a worker. Why it stopped, for the player.
pub fn run(state: &Path, progress: &mojang::Progress, step: &dyn Fn(&str)) -> Result<(), String> {
    let target = state.join("resources");
    // Before anything is downloaded: files there would stop the rename at the very end.
    free(&target)?;
    let staging = staging(state);
    fs::create_dir_all(&staging).map_err(|e| format!("LocalState\\prepare\\resources: {e}"))?;
    probe::make_files(state, Some(&staging), progress, step, PREFIX)?;
    println!("{PREFIX}: Checking the game files…");
    step("Checking the game files…");
    let root = state.join("prepare").join("root");
    put_in_place(&staging, &target, &|| horizon_prepare::check(&root, &staging))?;
    println!("{PREFIX}: The game files are in LocalState\\resources.");
    Ok(())
}

/// `target` (`LocalState\resources`) can take the made files: it is missing or empty (the host
/// makes it empty). One that holds files but no manifest is left alone: why, for the player.
pub fn free(target: &Path) -> Result<(), String> {
    if !target.is_dir() {
        return Ok(());
    }
    let holds_files =
        fs::read_dir(target).map_err(|e| format!("LocalState\\resources: {e}"))?.next().is_some();
    if holds_files {
        return Err("LocalState\\resources holds files but no horizon-resources.json. \
                    Remove that folder, then try again."
            .into());
    }
    Ok(())
}

/// Renames `staging` to `target` once `check` (horizon-prepare's) finds nothing lacking and
/// `target` is [`free`].
pub(crate) fn put_in_place(
    staging: &Path,
    target: &Path,
    check: &dyn Fn() -> Result<Vec<String>, String>,
) -> Result<(), String> {
    let lacking = check()?;
    if !lacking.is_empty() {
        // horizon-prepare's lines name its commands and full paths: output.txt only.
        for line in &lacking {
            println!("{PREFIX}: check: {line}");
        }
        return Err("Some game files are missing. Try again, then send output.txt.".into());
    }
    // Checked again here: something may have been put there while the files were made.
    free(target)?;
    if target.is_dir() {
        fs::remove_dir(target)
            .map_err(|e| format!("Couldn't replace the empty LocalState\\resources: {e}"))?;
    }
    fs::rename(staging, target)
        .map_err(|e| format!("Couldn't move the game files into LocalState\\resources: {e}"))
}

/// START FRESH TEST (Java test builds): moves the game files the host uses to
/// `LocalState\set-aside\resources-<n>`, two levels down where the host doesn't look, so the next
/// start is a first start. Nothing is deleted. Where they went, or why not, for the player.
pub fn set_aside(state: &Path) -> Result<PathBuf, String> {
    let Some(files) = probe::prepared_resources(state) else {
        return Err("There are no game files to move.".into());
    };
    let kept = state.join("set-aside");
    fs::create_dir_all(&kept).map_err(|e| format!("LocalState\\set-aside: {e}"))?;
    let target = (1..)
        .map(|n| kept.join(format!("resources-{n}")))
        .find(|p| !p.exists())
        .expect("a free name");
    fs::rename(&files, &target).map_err(|e| format!("Couldn't move the game files: {e}"))?;
    println!(
        "{PREFIX}: moved the game files to LocalState\\set-aside\\{}",
        target.file_name().unwrap_or_default().to_string_lossy()
    );
    Ok(target)
}
