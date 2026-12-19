//! PREPARE TEST (builds 56–58, unofficial Xbox port): the console makes its own game files, each
//! step said in `output.txt`. Sign-in confirms ownership with Microsoft now; the pinned files and
//! assets come from Mojang into LocalState (`mojang`); then horizon-prepare runs whole, as on a
//! PC, except that its Java runs in Sunset's own process (`java_vm`, `xbox/prepare-java`) instead
//! of separate Java processes, which a UWP app can't start. The files it makes are compared with
//! the ones the PC made, when LocalState has those.
//!
//! Everything stays in `LocalState\minecraft` and `LocalState\prepare`: never in the package,
//! never sent anywhere, and never the folder the game plays from. First start (`first_start`)
//! makes its files with the same steps ([`make_files`]), into a folder of its own.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::account::{self, Endpoints};
use crate::mojang::{self, Layout, Pins, RESEARCH_LOCK};

/// The file at the top of a prepared game data folder.
pub(crate) const MANIFEST: &str = "horizon-resources.json";

/// Where horizon-prepare's exporter sources are, under its version folder and the package's
/// `java\horizon`.
const PARITY: &str = "mods/horizon/src/test/java/dev/horizonlab/parity";

/// The prepared game files in LocalState (`state`), as the host finds them: `resources`, or the
/// one other folder holding the manifest.
pub fn prepared_resources(state: &Path) -> Option<PathBuf> {
    let named = state.join("resources");
    if named.join(MANIFEST).is_file() {
        return Some(named);
    }
    let found: Vec<PathBuf> = fs::read_dir(state)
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

/// This build has the Java runtime, Sunset's jar and the exporter sources (`java=true` CI
/// builds; never a release).
pub fn available() -> bool {
    java().is_some()
}

/// The package's `java` folder, when it has the runtime, `sunset-prepare.jar` and the sources.
fn java() -> Option<PathBuf> {
    #[cfg(target_vendor = "uwp")]
    {
        crate::java_vm::java_folder().filter(|j| {
            j.join("sunset-prepare.jar").is_file() && j.join("horizon").join(PARITY).is_dir()
        })
    }
    #[cfg(not(target_vendor = "uwp"))]
    {
        None
    }
}

/// Runs the test for LocalState `state`, saying each step in `step` and the download's progress
/// in `progress`. Blocking: run it on a worker. The line for the player, or why it stopped.
pub fn run(
    state: &Path,
    progress: &mojang::Progress,
    step: &dyn Fn(&str),
) -> Result<String, String> {
    let started = std::time::Instant::now();
    let made = make_files(state, None, progress, step, TEST)?;
    let compared = match prepared_resources(state) {
        Some(pc) => {
            println!("{TEST}: Comparing every file with the PC's…");
            step("Comparing every file with the PC's…");
            let report = compare(&made, &pc)?;
            for line in report.lines() {
                println!("{TEST}: {line}");
            }
            report.summary()
        }
        None => "no PC-made files in LocalState to compare with".to_owned(),
    };
    Ok(format!(
        "Prepare test finished in {} s; {compared}. Send output.txt.",
        started.elapsed().as_secs()
    ))
}

/// PREPARE TEST's prefix for `output.txt`'s lines.
pub const TEST: &str = "Prepare test";

/// Makes the game files for LocalState `state`: confirms ownership, downloads the pinned files
/// and assets from Mojang, copies the exporter sources, starts Java and runs horizon-prepare
/// whole, then copies the sounds. The files go to `output`, or with None to horizon-prepare's own
/// `prepare\root\.local\horizon-client\<version>`; their folder is returned. Each step is said in
/// `step` and in `output.txt` after `prefix`, the download's progress in `progress`. Blocking: run
/// it on a worker.
pub fn make_files(
    state: &Path,
    output: Option<&Path>,
    progress: &mojang::Progress,
    step: &dyn Fn(&str),
    prefix: &str,
) -> Result<PathBuf, String> {
    let say = |line: &str| {
        println!("{prefix}: {line}");
        step(line);
    };
    // Before anything is downloaded: without Java the files can't be made.
    let java = java().ok_or("This build has no Java runtime.")?;
    say("Checking with Microsoft that this account owns Java Edition…");
    let owner = account::confirm_ownership(&Endpoints::live(), state)?;
    say("Ownership confirmed. Downloading the game's jars and libraries from Mojang…");

    let layout = Layout { minecraft: state.join("minecraft") };
    mojang::download(&owner, &layout, progress)?;
    say(&format!("Downloaded ({}).", progress.line()));
    say("Downloading the sounds, fonts, languages, title panorama and built-in packs from Mojang…");
    let assets = mojang::download_assets(&owner, &layout, progress)?;
    say(&format!(
        "Assets downloaded: {} files ({} already here), {} MB fetched in {} s.",
        assets.files,
        assets.kept,
        assets.bytes / 1_000_000,
        assets.seconds
    ));

    // horizon-prepare's version folder: the pins and the exporter sources from the package,
    // its scratch files (`.local`) beside them.
    let pins = Pins::read()?;
    let root = state.join("prepare").join("root");
    fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    fs::write(root.join("research-lock.json"), RESEARCH_LOCK)
        .map_err(|e| format!("research-lock.json: {e}"))?;
    let sources = root.join(PARITY);
    let _ = fs::remove_dir_all(&sources);
    let copied = copy_tree(&java.join("horizon").join(PARITY), &sources)?;
    say(&format!("Exporter sources: {copied} files."));

    say("Starting Java…");
    start_java(&java, state)?;

    say("Preparing the game files with horizon-prepare…");
    let preparing = std::time::Instant::now();
    let done = Mutex::new(0f32);
    let last = Mutex::new(String::new());
    let show = |line: Option<&str>| {
        let pct = (*done.lock().unwrap_or_else(|e| e.into_inner()) * 100.0) as u32;
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(line) = line {
            *last = line.to_owned();
        }
        step(&format!("Preparing the game files: {pct}% ({last})"));
    };
    let log = |line: &str| {
        println!("{prefix}: horizon-prepare: {line}");
        show(Some(line));
    };
    let fraction = |f: f32| {
        *done.lock().unwrap_or_else(|e| e.into_inner()) = f;
        show(None);
    };
    let options = horizon_prepare::Options {
        root: root.clone(),
        import: true,
        minecraft_dir: Some(layout.minecraft.clone()),
        server_jar: Some(layout.server_jar(&pins.version)),
        java_home: None,
        inputs: horizon_prepare::artifacts::Inputs::default(),
        output: output.map(Path::to_path_buf),
    };
    let made = horizon_prepare::prepare_with_progress(&options, &log, &fraction)?;
    // The PC's launcher copies the sounds after a preparation (`horizon-prepare sounds`).
    horizon_prepare::add_assets(
        "sounds",
        &root,
        output,
        Some(&layout.minecraft),
        &horizon_prepare::artifacts::Inputs::default(),
        &log,
    )?;
    say(&format!("Prepared in {} s: {}", preparing.elapsed().as_secs(), made.display()));
    Ok(made)
}

/// Copies every file under `from` into `to`; how many.
fn copy_tree(from: &Path, to: &Path) -> Result<usize, String> {
    let mut count = 0;
    fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let target = to.join(path.file_name().unwrap_or_default());
        if path.is_dir() {
            count += copy_tree(&path, &target)?;
        } else {
            fs::copy(&path, &target).map_err(|e| format!("{}: {e}", target.display()))?;
            count += 1;
        }
    }
    Ok(count)
}

/// Every file under `dir`, by its path from `dir` with `/` between folders.
fn files(dir: &Path) -> Result<Vec<String>, String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) -> Result<(), String> {
        for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
            if entry.path().is_dir() {
                walk(&entry.path(), &relative, out)?;
            } else {
                out.push(relative);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, "", &mut out)?;
    out.sort();
    Ok(out)
}

/// How the console's files compare with the PC's.
#[derive(Debug, Default)]
pub struct Comparison {
    pub same: usize,
    pub same_bytes: u64,
    /// Files in both that differ, with where (from [`difference`]).
    pub different: Vec<(String, String)>,
    pub only_console: Vec<String>,
    pub only_pc: Vec<String>,
    /// Logs and locks, which say when and where they were written: not compared.
    pub skipped: usize,
}

/// How many of a list the report names.
const NAMED: usize = 40;

impl Comparison {
    pub fn summary(&self) -> String {
        format!(
            "{} files the same, {} different, {} only on the console, {} only on the PC",
            self.same,
            self.different.len(),
            self.only_console.len(),
            self.only_pc.len()
        )
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "compared: {} ({} MB the same; {} logs not compared)",
            self.summary(),
            self.same_bytes / 1_000_000,
            self.skipped
        )];
        // Every difference counted by folder, and the named ones taken from the smallest
        // folders first, so a few odd files aren't hidden behind a folder that all changed.
        let folder = |name: &str| name.rsplit_once('/').map_or("(top)", |(dir, _)| dir).to_owned();
        let mut folders = std::collections::BTreeMap::<String, usize>::new();
        for (name, _) in &self.different {
            *folders.entry(folder(name)).or_default() += 1;
        }
        if !folders.is_empty() {
            let mut counts: Vec<(&String, &usize)> = folders.iter().collect();
            counts.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            let counts: Vec<String> = counts.iter().map(|(dir, n)| format!("{dir} {n}")).collect();
            lines.push(format!("different, by folder: {}", counts.join(", ")));
        }
        let mut named: Vec<&(String, String)> = self.different.iter().collect();
        named.sort_by_key(|(name, _)| (folders[&folder(name)], name.clone()));
        for (name, how) in named.into_iter().take(NAMED) {
            lines.push(format!("DIFFERENT {name}: {how}"));
        }
        for (what, list) in
            [("ONLY ON THE CONSOLE", &self.only_console), ("ONLY ON THE PC", &self.only_pc)]
        {
            for name in list.iter().take(NAMED) {
                lines.push(format!("{what} {name}"));
            }
        }
        let more = |n: usize| n.saturating_sub(NAMED);
        let hidden =
            more(self.different.len()) + more(self.only_console.len()) + more(self.only_pc.len());
        if hidden > 0 {
            lines.push(format!("…and {hidden} more not named"));
        }
        lines
    }
}

/// A log or lock: when and where it was written, not what was made.
fn skipped(name: &str) -> bool {
    name.ends_with(".log") || name.ends_with(horizon_prepare::LOCK)
}

/// Compares every file under `console` with the one at the same place under `pc`.
pub fn compare(console: &Path, pc: &Path) -> Result<Comparison, String> {
    let ours = files(console)?;
    let theirs = files(pc)?;
    let mut result = Comparison::default();
    let theirs_set: std::collections::BTreeSet<&String> = theirs.iter().collect();
    let ours_set: std::collections::BTreeSet<&String> = ours.iter().collect();
    for name in &ours {
        if skipped(name) {
            result.skipped += 1;
        } else if !theirs_set.contains(name) {
            result.only_console.push(name.clone());
        } else {
            let (a, b) = (console.join(name), pc.join(name));
            match difference(&a, &b)? {
                None => {
                    result.same += 1;
                    result.same_bytes += fs::metadata(&a).map(|m| m.len()).unwrap_or(0);
                }
                Some(how) => result.different.push((name.clone(), how)),
            }
        }
    }
    for name in &theirs {
        if !skipped(name) && !ours_set.contains(name) {
            result.only_pc.push(name.clone());
        }
    }
    Ok(result)
}

/// None when the two files hold the same bytes, else their sizes, where they first differ and a
/// little of each from there.
fn difference(a: &Path, b: &Path) -> Result<Option<String>, String> {
    let open = |p: &Path| fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()));
    let (mut fa, mut fb) = (open(a)?, open(b)?);
    let (la, lb) = (
        fa.metadata().map_err(|e| e.to_string())?.len(),
        fb.metadata().map_err(|e| e.to_string())?.len(),
    );
    let mut offset: u64 = 0;
    let (mut ba, mut bb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let na = read_full(&mut fa, &mut ba)?;
        let nb = read_full(&mut fb, &mut bb)?;
        let n = na.min(nb);
        if let Some(i) = (0..n).find(|&i| ba[i] != bb[i]) {
            let at = offset + i as u64;
            return Ok(Some(format!(
                "console {la} bytes, PC {lb}; first difference at byte {at}: console \"{}\", PC \"{}\"",
                excerpt(&ba[..na], i),
                excerpt(&bb[..nb], i)
            )));
        }
        if na != nb {
            return Ok(Some(format!(
                "console {la} bytes, PC {lb}; the same up to byte {}",
                offset + n as u64
            )));
        }
        if na == 0 {
            return Ok(None);
        }
        offset += n as u64;
    }
}

fn read_full(file: &mut fs::File, buffer: &mut [u8]) -> Result<usize, String> {
    let mut filled = 0;
    while filled < buffer.len() {
        match file.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(filled)
}

/// About 60 bytes of `text` from a little before `at`, with line breaks shown.
fn excerpt(text: &[u8], at: usize) -> String {
    let (from, to) = (at.saturating_sub(20), (at + 40).min(text.len()));
    String::from_utf8_lossy(&text[from..to]).replace('\r', "\\r").replace('\n', "\\n")
}

/// Starts Java in Sunset's process (once per app start; a later test uses the one running) and
/// hands horizon-prepare to it.
#[cfg(target_vendor = "uwp")]
fn start_java(java: &Path, state: &Path) -> Result<(), String> {
    let home = state.join("home");
    let temporary = home.join("java-temp");
    fs::create_dir_all(&temporary).map_err(|e| format!("{}: {e}", temporary.display()))?;
    let options = vec![
        format!("-Djava.class.path={}", java.join("sunset-prepare.jar").display()),
        // horizon-prepare gives each worker process 2 GB; here they share one heap, and the
        // launcher beside it takes about 1.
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
    crate::java_vm::start(options)?;
    horizon_prepare::java::set_host(Box::new(host::ConsoleJava));
    Ok(())
}

#[cfg(not(target_vendor = "uwp"))]
fn start_java(_: &Path, _: &Path) -> Result<(), String> {
    Err("The in-process Java runs only on the console.".into())
}

/// horizon-prepare's Java, through `sunset.prepare.Host` in the app's own Java.
pub mod host {
    #[cfg(target_vendor = "uwp")]
    use std::path::Path;

    /// One request for `Host.call`: the operation, `key=value` lines, then an `arg=` line per
    /// argument. None if a value holds a line break, which the request can't carry.
    pub fn request(op: &str, values: &[(&str, &str)], args: &[String]) -> Option<String> {
        let mut text = op.to_owned();
        for (key, value) in values {
            if value.contains(['\n', '\r']) {
                return None;
            }
            text += &format!("\n{key}={value}");
        }
        for arg in args {
            if arg.contains(['\n', '\r']) {
                return None;
            }
            text += &format!("\narg={arg}");
        }
        Some(text)
    }

    /// `Host.call`'s answer: "ok:" and a value, or "error:" and why.
    pub fn answer(text: &str) -> Result<String, String> {
        if let Some(value) = text.strip_prefix("ok:") {
            Ok(value.to_owned())
        } else if let Some(why) = text.strip_prefix("error:") {
            Err(why.to_owned())
        } else {
            Err(format!("Java's host answered something else: {text}"))
        }
    }

    #[cfg(target_vendor = "uwp")]
    fn call(op: &str, values: &[(&str, &str)], args: &[String]) -> Result<String, String> {
        let text = request(op, values, args).ok_or("a line break in a Java argument")?;
        answer(&crate::java_vm::request("sunset.prepare.Host", "call", &text)?)
    }

    #[cfg(target_vendor = "uwp")]
    fn shown(path: &Path) -> String {
        path.display().to_string()
    }

    #[cfg(target_vendor = "uwp")]
    pub struct ConsoleJava;

    #[cfg(target_vendor = "uwp")]
    impl horizon_prepare::java::JavaHost for ConsoleJava {
        fn javac(&self, args: &[String], log: &Path) -> Result<(), String> {
            call("javac", &[("log", &shown(log))], args).map(drop)
        }

        fn main(
            &self,
            classpath: &str,
            main: &str,
            args: &[String],
            log: &Path,
        ) -> Result<(), String> {
            let values = [("classpath", classpath), ("class", main), ("log", &shown(log))];
            call("main", &values, args).map(drop)
        }

        fn worker(
            &self,
            classpath: &str,
            log: &Path,
        ) -> Result<Box<dyn horizon_prepare::java::HostedWorker>, String> {
            let id = call("worker", &[("classpath", classpath), ("log", &shown(log))], &[])?;
            Ok(Box::new(ConsoleWorker { id }))
        }
    }

    /// A worker `Host` keeps; dropped, it closes there.
    #[cfg(target_vendor = "uwp")]
    struct ConsoleWorker {
        id: String,
    }

    #[cfg(target_vendor = "uwp")]
    impl horizon_prepare::java::HostedWorker for ConsoleWorker {
        fn run(&mut self, main: &str, args: &[String], log: &Path) -> Result<(), String> {
            let values = [("id", self.id.as_str()), ("class", main), ("log", &shown(log))];
            call("run", &values, args).map(drop)
        }
    }

    #[cfg(target_vendor = "uwp")]
    impl Drop for ConsoleWorker {
        fn drop(&mut self) {
            let _ = call("close", &[("id", &self.id)], &[]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_carries_its_values_and_arguments_in_order_and_refuses_line_breaks() {
        let args = vec!["-d".to_owned(), "C:/out dir".to_owned()];
        assert_eq!(
            host::request("javac", &[("log", "C:/a=b.log")], &args).unwrap(),
            "javac\nlog=C:/a=b.log\narg=-d\narg=C:/out dir"
        );
        assert_eq!(host::request("close", &[("id", "w1")], &[]).unwrap(), "close\nid=w1");
        assert!(host::request("main", &[("class", "a\nb")], &[]).is_none());
        assert!(host::request("main", &[], &["x\r".to_owned()]).is_none());
        assert_eq!(host::answer("ok:w2"), Ok("w2".to_owned()));
        assert_eq!(host::answer("ok:"), Ok(String::new()));
        assert_eq!(host::answer("error:java.lang.Oops: no"), Err("java.lang.Oops: no".to_owned()));
        assert!(host::answer("w2").is_err());
    }

    #[test]
    fn the_comparison_finds_same_different_and_missing_files_and_skips_logs() {
        let dir = tempfile::tempdir().unwrap();
        let (console, pc) = (dir.path().join("console"), dir.path().join("pc"));
        for (root, files) in [
            (
                &console,
                &[
                    ("a.json", "same"),
                    ("sub/b.json", "{\"x\": 1}"),
                    ("c.nbt", "only"),
                    ("x.log", "1"),
                ][..],
            ),
            (
                &pc,
                &[
                    ("a.json", "same"),
                    ("sub/b.json", "{\"x\": 2}"),
                    ("d.nbt", "pc"),
                    ("x.log", "2"),
                ][..],
            ),
        ] {
            for (name, text) in files {
                let path = root.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
        }
        fs::write(console.join("long.json"), "abcdef").unwrap();
        fs::write(pc.join("long.json"), "abc").unwrap();
        let result = compare(&console, &pc).unwrap();
        assert_eq!(result.same, 1);
        assert_eq!(result.same_bytes, 4);
        assert_eq!(result.skipped, 1);
        assert_eq!(result.only_console, vec!["c.nbt".to_owned()]);
        assert_eq!(result.only_pc, vec!["d.nbt".to_owned()]);
        let different: Vec<&str> = result.different.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(different, vec!["long.json", "sub/b.json"]);
        let lines = result.lines();
        assert_eq!(lines[1], "different, by folder: (top) 1, sub 1");
        assert!(lines[2].starts_with("DIFFERENT long.json: "));
        assert_eq!(result.different[0].1, "console 6 bytes, PC 3; the same up to byte 3");
        assert!(
            result.different[1].1.contains("first difference at byte 6"),
            "{}",
            result.different[1].1
        );
        assert_eq!(
            result.summary(),
            "1 files the same, 2 different, 1 only on the console, 1 only on the PC"
        );
    }
}
