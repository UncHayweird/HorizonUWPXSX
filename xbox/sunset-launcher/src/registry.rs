//! Horizon's mod registry on the console. On a PC, Horizon's launcher fetches the signed registry
//! list, checks it against the keys built into Horizon, fetches the index it pins and keeps a copy
//! in each game folder (`mod-browser/v2`), where the game's own browser reads it
//! (`horizon_client::mod_registry`). The console has no such launcher, so [`sync`] does the same
//! steps with the same code (`horizon_release_sign::dist_store`, `index::record`): nothing is
//! trusted that the signed list doesn't pin.
use horizon_mod_package::index::record::{self, Pin, Record};
use horizon_release_sign::{
    dist::{self, Body, Kind},
    dist_store::{self, Anchor},
};
use std::io::Read;
use std::path::Path;

/// How the console names itself to the registry's hosts.
const AGENT: &str =
    concat!("sunset-xbox-port/", env!("CARGO_PKG_VERSION"), " (unofficial Horizon port)");

/// Refreshes the signed lists kept in `dist_dir` from Horizon's hosts, then makes `game_dir`'s
/// copy of the registry index the one the verified list pins (fetched by its SHA-256 when it
/// isn't there). Blocks: run it on a worker. Returns the index's size in bytes.
pub fn sync(dist_dir: &Path, game_dir: &Path) -> Result<u64, String> {
    sync_with(dist_dir, game_dir, &get)
}

/// Downloads a URL, at most so many bytes.
pub type Get<'a> = &'a dyn Fn(&str, u64) -> Result<Vec<u8>, String>;

/// [`sync`], downloading with `get` (`url`, at most so many bytes).
pub fn sync_with(dist_dir: &Path, game_dir: &Path, get: Get) -> Result<u64, String> {
    let anchor = Anchor::built_in();
    dist_store::private_dir(dist_dir, &anchor)?;
    let bases: Vec<String> =
        horizon_addresses::DIST_BASES.iter().map(|b| (*b).to_owned()).collect();
    // Offline or refused, the list verified before stays usable.
    let refreshed = dist_store::refresh(dist_dir, &anchor, &bases, |url, cap| {
        let got = get(url, cap as u64 + 1);
        if let Err(why) = &got {
            eprintln!("Sunset launcher: {url}: {why}");
        }
        got
    });
    let snapshot = match refreshed {
        Ok(r) => r.snapshot,
        Err(why) => {
            eprintln!("Sunset launcher: the registry list wasn't refreshed: {why}");
            dist_store::snapshot(dist_dir, &anchor)?
        }
    };
    let list = snapshot.list(Kind::Registry)?;
    let Body::Registry(registry) = &list.body else {
        return Err("Horizon's registry list isn't a registry list.".into());
    };
    let pin = Pin { sha256: registry.index.sha256.clone(), size: registry.index.size };
    if pin.size > record::MAX_INDEX {
        return Err(format!("The registry index is larger than {} bytes.", record::MAX_INDEX));
    }
    let record = Record { epoch: list.epoch, seq: list.seq, index: pin.clone() };
    if record::stored(game_dir).ok().flatten().as_ref() == Some(&record)
        && record::read(game_dir, Some(&pin)).is_ok()
    {
        return Ok(pin.size);
    }
    let mut why = String::from("the registry list names no host");
    let bytes = registry.bases.iter().find_map(|base| {
        match get(&dist::fill(base, "objects", &pin.sha256), pin.size) {
            Ok(b)
                if b.len() as u64 == pin.size
                    && horizon_release_sign::sha256_hex(&b) == pin.sha256 =>
            {
                Some(b)
            }
            Ok(_) => {
                why = format!("{base} serves another file");
                None
            }
            Err(e) => {
                why = e;
                None
            }
        }
    });
    let bytes = bytes.ok_or_else(|| format!("The registry index can't be fetched: {why}"))?;
    let _lock = horizon_mod_package::install_lock::lock_home(game_dir)
        .map_err(|e| format!("{}: {e}", game_dir.display()))?;
    record::store(game_dir, &record, &bytes)?;
    Ok(pin.size)
}

/// The https client: redirects stay on https, and a stalled host gives up.
fn agent() -> ureq::Agent {
    // One agent for the app: its connections are kept and reused (the asset download makes
    // thousands of requests to one host).
    static AGENT_POOL: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT_POOL
        .get_or_init(|| {
            ureq::AgentBuilder::new()
                .user_agent(AGENT)
                .https_only(true)
                // Kept for each of the asset download's workers (`mojang`'s AT_ONCE).
                .max_idle_connections_per_host(8)
                .timeout_connect(std::time::Duration::from_secs(15))
                .timeout_read(std::time::Duration::from_secs(30))
                .build()
        })
        .clone()
}

/// The answer to a request, or why there is none.
fn answer(url: &str, sent: Result<ureq::Response, ureq::Error>) -> Result<ureq::Response, String> {
    match sent {
        Ok(r) => Ok(r),
        Err(ureq::Error::Status(code, _)) => Err(format!("{url} answered {code}")),
        Err(ureq::Error::Transport(t)) => Err(format!("No connection: {t}")),
    }
}

/// Starts reading `url`'s body over https, with its length when the host gives it.
pub fn open(url: &str) -> Result<(impl Read + Send + use<>, Option<u64>), String> {
    if !url.starts_with("https://") {
        return Err(format!("{url} is not an https address"));
    }
    let response = answer(url, agent().get(url).call())?;
    let size = response
        .header("Content-Length")
        .and_then(|n| n.trim().parse().ok());
    Ok((response.into_reader(), size))
}

/// Sends the JSON `body` to `url` over https and gives back the answer (at most 4 MiB).
pub fn post_json(url: &str, body: &str) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err(format!("{url} is not an https address"));
    }
    let response = answer(
        url,
        agent()
            .post(url)
            .set("Content-Type", "application/json")
            .send_string(body),
    )?;
    let mut text = String::new();
    response
        .into_reader()
        .take(4 << 20)
        .read_to_string(&mut text)
        .map_err(|e| format!("{url}: {e}"))?;
    Ok(text)
}

/// `url`'s body over https, at most `max` bytes.
pub fn get(url: &str, max: u64) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err(format!("{url} is not an https address"));
    }
    let response = answer(url, agent().get(url).call())?;
    let mut body = Vec::new();
    response
        .into_reader()
        .take(max + 1)
        .read_to_end(&mut body)
        .map_err(|e| format!("Download interrupted: {e}"))?;
    if body.len() as u64 > max {
        return Err(format!("{url} is larger than expected"));
    }
    Ok(body)
}
