//! `cargo run --example pack_check -- <game dir> <id>`: installs registry pack `id` into
//! `<game dir>` (after `examples/sync`), downloading with curl.
fn curl(url: &str, max: u64) -> Result<Vec<u8>, String> {
    let out = std::process::Command::new("curl")
        .args(["-sSfL", "--max-filesize", &max.to_string(), url])
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(out.stdout)
}

fn main() {
    let game = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let id = std::env::args().nth(2).unwrap();
    let text = horizon_mod_package::index::record::read(&game, None).unwrap();
    let index = horizon_mod_package::index::Index::parse(&text).unwrap();
    println!("{:?}", sunset_launcher::packs::install(&index, &game, &id, &curl));
    for folder in [sunset_launcher::packs::Folder::Resource, sunset_launcher::packs::Folder::Shader]
    {
        println!("{:?}: {:?}", folder, sunset_launcher::packs::installed(&game, folder));
    }
    for p in &index.projects {
        if let Some(v) = sunset_launcher::packs::installable(&index, p) {
            println!("{:?} {} {}", p.kind, p.id, v.version);
        }
    }
}
