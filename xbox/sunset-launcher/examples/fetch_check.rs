//! `cargo run --example fetch_check -- <game dir> <id>`: downloads registry mod `id` with curl and
//! runs the install's checks (the author's key, the SHA-256, no code) on it.
fn main() {
    let game = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let id = std::env::args().nth(2).unwrap();
    let text = horizon_mod_package::index::record::read(&game, None).unwrap();
    let index = horizon_mod_package::index::Index::parse(&text).unwrap();
    let p = index.project(&id).unwrap();
    let v = index.installable(p, "26.3").unwrap();
    let out = std::process::Command::new("curl").args(["-sSfL", &v.file.url]).output().unwrap();
    let path = game.join(format!("{id}.hmod.part"));
    std::fs::write(&path, &out.stdout).unwrap();
    println!("{} bytes from {}", out.stdout.len(), v.file.url);
    println!("trust: {:?}", horizon_mod_package::index::check_file(&index, p, v, &path));
    let pkg = horizon_mod_package::Package::read(&path).unwrap();
    println!("native {:?} wasm {:?}", pkg.manifest.native.is_some(), pkg.manifest.wasm.is_some());
}
