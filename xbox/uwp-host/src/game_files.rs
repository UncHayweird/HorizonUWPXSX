//! Game files the player uploads with Device Portal: a zip of the prepared folder (the one with
//! `horizon-resources.json`, made by Horizon's launcher or `horizon-prepare` on their PC), put in
//! LocalState. At the next start it's unpacked into `LocalState\resources`, replacing what was
//! there, and deleted. Device Portal's file explorer uploads files one at a time, so one zip is
//! the practical way to move a folder of thousands of files.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::Folders;

const MANIFEST: &str = "horizon-resources.json";

/// Unpacks an uploaded zip, if there is one. `pump` runs on the calling thread while the work
/// goes on in another, so the window keeps answering the system.
pub(crate) fn unpack_uploaded(folders: &Folders, pump: impl Fn()) {
    let Some(zip) = uploaded_zip(&folders.local_state) else {
        return;
    };
    let size = fs::metadata(&zip).map_or(0, |m| m.len());
    println!(
        "Game files: found {} ({} MB); unpacking it into {}. This can take a few minutes.",
        zip.display(),
        size / 1_000_000,
        folders.resources().display()
    );
    let done = Arc::new(AtomicBool::new(false));
    let worker = {
        let (zip, folders, done) = (zip.clone(), folders.clone(), done.clone());
        std::thread::Builder::new().name("unpack-game-files".into()).spawn(move || {
            let result = unpack(&zip, &folders);
            done.store(true, Ordering::Release);
            result
        })
    };
    let Ok(worker) = worker else {
        println!("Game files: couldn't start unpacking; the zip is left as it is.");
        return;
    };
    while !done.load(Ordering::Acquire) {
        pump();
        std::thread::sleep(Duration::from_millis(50));
    }
    match worker.join() {
        Ok(Ok(files)) => {
            let _ = fs::remove_file(&zip);
            println!("Game files: unpacked {files} files; the zip is deleted.");
        }
        Ok(Err(error)) => println!(
            "Game files: unpacking {} failed: {error}. It is left as it is; the old game files \
             (if any) are unchanged.",
            zip.display()
        ),
        Err(_) => println!("Game files: unpacking stopped with a panic; its message is above."),
    }
}

/// The first `.zip` in LocalState, by name.
fn uploaded_zip(local_state: &Path) -> Option<PathBuf> {
    let mut zips: Vec<PathBuf> = fs::read_dir(local_state)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        })
        .collect();
    zips.sort();
    zips.into_iter().next()
}

/// Unpacks `zip` beside `resources`, then puts it in place. Returns how many files it held.
fn unpack(zip: &Path, folders: &Folders) -> io::Result<usize> {
    let staging = folders.local_state.join("resources.unpacking");
    let old = folders.local_state.join("resources.old");
    for leftover in [&staging, &old] {
        if leftover.exists() {
            fs::remove_dir_all(leftover)?;
        }
    }
    fs::create_dir_all(&staging)?;
    let result = extract(zip, &staging).and_then(|files| {
        let root = prepared_root(&staging).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("the zip has no {MANIFEST}: zip the folder that holds it"),
            )
        })?;
        let resources = folders.resources();
        if resources.exists() {
            fs::rename(&resources, &old)?;
        }
        if let Err(error) = fs::rename(&root, &resources) {
            // Put the old files back, so a failed swap leaves things as they were.
            let _ = fs::rename(&old, &resources);
            return Err(error);
        }
        Ok(files)
    });
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_dir_all(&old);
    result
}

fn extract(zip: &Path, into: &Path) -> io::Result<usize> {
    let mut archive = zip::ZipArchive::new(BufReader::new(File::open(zip)?))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let total: u64 = (0..archive.len())
        .filter_map(|i| archive.by_index_raw(i).ok().map(|entry| entry.size()))
        .sum();
    let (mut written, mut files, mut reported) = (0u64, 0usize, 0u64);
    for i in 0..archive.len() {
        let mut entry =
            archive.by_index(i).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        // `enclosed_name` refuses names that climb out of the folder (`..`, absolute paths).
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let path = into.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = BufWriter::new(File::create(&path)?);
        written += io::copy(&mut entry, &mut out)?;
        files += 1;
        // A line each tenth of the way.
        let tenth = if total == 0 { 0 } else { written * 10 / total };
        if tenth > reported {
            reported = tenth;
            println!("Game files: {}% unpacked", tenth * 10);
        }
    }
    Ok(files)
}

/// The folder in `staging` that holds the manifest: `staging` itself (the folder's contents
/// were zipped) or one or two levels down (the folder itself was zipped, perhaps inside another).
fn prepared_root(staging: &Path) -> Option<PathBuf> {
    if staging.join(MANIFEST).is_file() {
        return Some(staging.to_path_buf());
    }
    let children = |dir: &Path| -> Vec<PathBuf> {
        fs::read_dir(dir)
            .map(|entries| entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
            .unwrap_or_default()
    };
    for child in children(staging) {
        if child.join(MANIFEST).is_file() {
            return Some(child);
        }
        for grandchild in children(&child) {
            if grandchild.join(MANIFEST).is_file() {
                return Some(grandchild);
            }
        }
    }
    None
}
