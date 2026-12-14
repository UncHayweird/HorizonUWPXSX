//! `cargo run --example sync -- <dist dir> <game dir>`: the registry sync against the live hosts,
//! downloading with curl (a test machine's proxy may use its own certificates).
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
    let dist = std::path::PathBuf::from(std::env::args().nth(1).unwrap());
    let game = std::path::PathBuf::from(std::env::args().nth(2).unwrap());
    println!("{:?}", sunset_launcher::registry::sync_with(&dist, &game, &curl));
    let text = horizon_mod_package::index::record::read(&game, None).unwrap();
    let index = horizon_mod_package::index::Index::parse(&text).unwrap();
    for p in &index.projects {
        let v = index.installable(p, "26.3");
        println!(
            "{:?} {} | {} | dl={} | {:?}",
            p.kind,
            p.id,
            p.name,
            p.downloads,
            v.map(|v| (&v.version, v.capabilities.known(), v.file.size))
        );
    }
    println!("{} projects", index.projects.len());
}
