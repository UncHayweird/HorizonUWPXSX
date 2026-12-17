//! Microsoft sign-in on the console, so the game plays as the player's own Java Edition account:
//! online-mode servers, signed chat, their skin.
//!
//! The player signs in on a phone or PC (the device-code flow): the launcher page shows
//! microsoft.com/link and a code, and Sunset stays in front meanwhile (the console ends a
//! suspended Sunset, which would stop the wait). Then the same steps as Horizon's PC launcher
//! (`horizon/launcher/src/account.rs`, LGPL-3.0-or-later, whose requests, order and messages
//! these follow): Xbox Live, XSTS, the Minecraft token (`launcher/login`, else
//! `login_with_xbox`), ownership, the profile. An account that doesn't own the game is not kept.
//!
//! What is kept, in `LocalState\account`: `account.json` with the profile's name and UUID (public,
//! for the page), and `sign-in.bin`, the refresh and Minecraft tokens sealed for this console's
//! user by Windows' data protection (`LOCAL=user`), so a copy of LocalState taken off the console
//! (through Device Portal, say) can't use them; code run as the console's user still could. Where
//! sealing fails, the sign-in lasts until the app restarts into the game.
//!
//! PLAY hands the game run its session as Horizon's launcher does, a read-once file
//! (`LocalState\session.json`, which the host passes as `--session-file` to the game run only and
//! deletes in launcher runs; the game refuses it after two minutes and deletes it on reading).
//! The Minecraft token is renewed first when it has less than an hour left: the game can't renew
//! it, and it lasts a day.
//!
//! Nothing here returns or logs a token, a code the player types, or a service's own text: the
//! messages are fixed, with status codes at most.
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Sunset's own Azure app ("Unofficial Xbox Java port (personal)"), approved by Mojang. A public
/// client ID, not a secret. It is a constant on purpose: `environment.txt` can set any variable,
/// and no other app's ID may be used (docs/xbox/AZURE-SETUP.md).
pub const CLIENT_ID: &str = "0f97f63e-7782-4a3c-9eff-f1faa62803af";
const SCOPE: &str = "XboxLive.signin offline_access";
/// The Minecraft token is renewed at PLAY when it has less than this left.
const RENEW_BEFORE: u64 = 3600;

const DOES_NOT_OWN: &str = "This account doesn't own Minecraft: Java Edition.";
const NO_PROFILE: &str =
    "This account has no Minecraft profile yet. Create one at minecraft.net, then sign in again.";
const OTHER_PROFILE: &str =
    "The Microsoft account now has another Minecraft profile. Sign in again.";
pub const SIGN_IN_AGAIN: &str = "Your Microsoft sign-in expired. Sign in again.";
/// How a cancelled sign-in ends ([`Event::Done`]), which the page needn't repeat.
pub const CANCELLED: &str = "Sign-in cancelled.";
/// The step while the player types the code ([`Event::Step`]), when the page shows it.
pub const WAITING: &str = "Waiting for you to sign in…";

/// The file the host passes to the game run as `--session-file` (xbox/uwp-host keeps the same
/// name).
pub const SESSION_FILE: &str = "session.json";
const FOLDER: &str = "account";
const PUBLIC: &str = "account.json";
const SEALED: &str = "sign-in.bin";

/// The services' addresses; tests point them at a local server.
#[derive(Clone, Debug)]
pub struct Endpoints {
    pub microsoft: String,
    pub xbox_user: String,
    pub xsts: String,
    pub minecraft: String,
    /// Live addresses are https only; a test's local server isn't.
    https_only: bool,
}

impl Endpoints {
    pub fn live() -> Self {
        Self {
            microsoft: "https://login.microsoftonline.com/consumers/oauth2/v2.0".into(),
            xbox_user: "https://user.auth.xboxlive.com/user/authenticate".into(),
            xsts: "https://xsts.auth.xboxlive.com/xsts/authorize".into(),
            minecraft: "https://api.minecraftservices.com".into(),
            https_only: true,
        }
    }

    #[cfg(test)]
    pub(crate) fn local(base: &str) -> Self {
        Self {
            microsoft: format!("{base}/ms"),
            xbox_user: format!("{base}/xbl"),
            xsts: format!("{base}/xsts"),
            minecraft: format!("{base}/mc"),
            https_only: false,
        }
    }
}

/// A Minecraft profile, as the page shows it (no secrets).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// The profile's UUID, 32 hex digits without dashes.
    pub uuid: String,
    pub name: String,
}

/// What is sealed: the tokens. The Minecraft one is what the game gets.
#[derive(Clone, PartialEq, Eq)]
struct Secrets {
    refresh_token: String,
    minecraft_token: String,
    minecraft_expires_at: u64,
    xuid: Option<String>,
}

impl std::fmt::Debug for Secrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secrets(<hidden>)")
    }
}

/// The Microsoft tokens; the access token only lasts for the Xbox step.
struct MsTokens {
    access: String,
    refresh: String,
}

/// What the sign-in worker tells the page, in order: the code to type, each step, the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Type `user_code` at `uri` (shown without `https://www.`) before `expires_at` (Unix
    /// seconds).
    Code { user_code: String, uri: String, expires_at: u64 },
    /// What it is doing now, for the player.
    Step(&'static str),
    /// Signed in (and kept, unless `kept` says why not), or why not.
    Done(Result<(Account, Option<String>), String>),
}

/// Signs in with a code the player types on another device, checks the account owns the game
/// and keeps it in `state` (LocalState). Blocking: run it on a worker; `cancel` stops it within a
/// tenth of a second while it waits for the player.
pub fn sign_in(ep: &Endpoints, state: &Path, cancel: &AtomicBool, send: &dyn Fn(Event)) {
    let done = (|| {
        send(Event::Step("Asking Microsoft for a code…"));
        let code = device_code(ep)?;
        send(Event::Code {
            user_code: code.user_code.clone(),
            uri: code.verification_uri.clone(),
            expires_at: code.expires_at,
        });
        send(Event::Step(WAITING));
        let ms = wait_for_sign_in(ep, &code, cancel)?;
        let (account, secrets) = finish_sign_in(ep, ms, &|step| send(Event::Step(step)))?;
        // Cancelled once the code was approved (the wrong account, say): nothing is kept.
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCELLED.into());
        }
        send(Event::Step("Saving the sign-in…"));
        let kept = keep(state, &account, &secrets).err();
        Ok((account, kept))
    })();
    send(Event::Done(done));
}

/// The signed-in account: this run's, or the one kept in `state`.
pub fn signed_in(state: &Path) -> Option<Account> {
    let memory = lock_memory().clone();
    if let Some((account, _)) = memory {
        return Some(account);
    }
    let dir = state.join(FOLDER);
    if !dir.join(SEALED).is_file() {
        return None;
    }
    let text = std::fs::read_to_string(dir.join(PUBLIC)).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(Account { uuid: str_field(&v, "uuid")?, name: str_field(&v, "name")? })
}

/// PLAY: the session file for the game run, with the Minecraft token renewed first when it has
/// less than an hour left. `Ok(None)` when no one is signed in (the game plays offline). A sign-in
/// Microsoft no longer accepts is forgotten, and the error says to sign in again. Blocking.
pub fn prepare_play(ep: &Endpoints, state: &Path) -> Result<Option<Account>, String> {
    discard_session(state);
    let Some(account) = signed_in(state) else {
        return Ok(None);
    };
    // Copied out first: reading the kept secrets and forgetting them take the lock again.
    let memory = lock_memory().clone();
    let (mut account, mut secrets) = match memory {
        Some(kept) => kept,
        None => (account, read_secrets(state).map_err(|e| forget(state, e))?),
    };
    if secrets.minecraft_expires_at <= now() + RENEW_BEFORE {
        let renewed = renew(ep, &account, &mut secrets);
        // The profile as it is now: its name may have changed.
        if let Ok(current) = &renewed {
            account = current.clone();
        }
        // Microsoft may have rotated the refresh token even if a later step failed.
        let kept = store(state, &account, &secrets);
        match renewed {
            Ok(_) => {}
            Err(e) if is_final(&e) => return Err(forget(state, e)),
            // No answer (no network, a busy service): the token still works for a while, so
            // the game gets it, as Horizon's launcher lets the last answer stand.
            Err(_) if secrets.minecraft_expires_at > now() + 300 => {}
            Err(e) => return Err(e),
        }
        if let Err(e) = kept {
            return Err(format!("The renewed sign-in couldn't be saved: {e}"));
        }
    }
    write_session(state, &account, &secrets)?;
    Ok(Some(account))
}

/// Proof that Microsoft said, during this run, that the signed-in account owns Minecraft: Java
/// Edition. Only [`confirm_ownership`] makes one, and none is kept: each app start asks again.
/// The Mojang downloads (`mojang`) take one, so game files are fetched only for an owner.
#[derive(Debug)]
pub struct Owned {
    _private: (),
}

/// Asks Microsoft and the Minecraft services, now, whether the signed-in account owns
/// Minecraft: Java Edition, renewing its tokens on the way (as PLAY does, but always). Blocking.
pub fn confirm_ownership(ep: &Endpoints, state: &Path) -> Result<Owned, String> {
    let Some(account) = signed_in(state) else {
        return Err("Sign in first: the game files come from Mojang only for an owner.".into());
    };
    let memory = lock_memory().clone();
    let (account, mut secrets) = match memory {
        Some(kept) => kept,
        None => (account, read_secrets(state).map_err(|e| forget(state, e))?),
    };
    let renewed = renew(ep, &account, &mut secrets);
    let current = renewed.as_ref().map_or(account, Clone::clone);
    // Microsoft may have rotated the refresh token even if a later step failed.
    let kept = store(state, &current, &secrets);
    match renewed {
        Ok(_) => {
            if let Err(e) = kept {
                return Err(format!("The renewed sign-in couldn't be saved: {e}"));
            }
            Ok(Owned { _private: () })
        }
        Err(e) if is_final(&e) => Err(forget(state, e)),
        Err(e) => Err(e),
    }
}

/// Forgets the sign-in on this console. Microsoft still lists the app under the account's
/// consents (account.live.com/consent/Manage) until the player removes it there.
pub fn sign_out(state: &Path) -> Result<(), String> {
    *lock_memory() = None;
    discard_session(state);
    let dir = state.join(FOLDER);
    for name in [SEALED, PUBLIC] {
        match std::fs::remove_file(dir.join(name)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("{name}: {e}"));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Removes a session file the game never read (a refused restart).
pub fn discard_session(state: &Path) {
    let _ = std::fs::remove_file(state.join(SESSION_FILE));
}

// ----- The services ------------------------------------------------------------------------------

/// How the console names itself to the sign-in services.
const AGENT: &str =
    concat!("sunset-xbox-port/", env!("CARGO_PKG_VERSION"), " (unofficial Horizon port)");

enum Body<'a> {
    Form(&'a [(&'a str, &'a str)]),
    Json(Value),
}

/// Sends a request and reads the answer as JSON (`Null` when it isn't), whatever its status: the
/// services answer refusals with a body that says why. `Err` only when no answer came.
fn send(
    ep: &Endpoints,
    method: &str,
    url: &str,
    bearer: Option<&str>,
    body: Option<Body>,
    service: &str,
) -> Result<(u16, Value), String> {
    let agent = ureq::AgentBuilder::new()
        .user_agent(AGENT)
        .https_only(ep.https_only)
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build();
    let mut request = agent.request(method, url).set("Accept", "application/json");
    if let Some(token) = bearer {
        request = request.set("Authorization", &format!("Bearer {token}"));
    }
    let sent = match body {
        None => request.call(),
        Some(Body::Form(pairs)) => request.send_form(pairs),
        Some(Body::Json(v)) => {
            request.set("Content-Type", "application/json").send_string(&v.to_string())
        }
    };
    let response = match sent {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(t)) => {
            return Err(format!("No connection to {service} ({}).", t.kind()));
        }
    };
    let status = response.status();
    let mut text = String::new();
    response
        .into_reader()
        .take(1 << 20)
        .read_to_string(&mut text)
        .map_err(|_| format!("{service} stopped answering."))?;
    Ok((status, serde_json::from_str(&text).unwrap_or(Value::Null)))
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What the player types, and what the poll trades for tokens once they have.
struct DeviceCode {
    user_code: String,
    verification_uri: String,
    interval: u64,
    expires_at: u64,
    device_code: String,
}

fn device_code(ep: &Endpoints) -> Result<DeviceCode, String> {
    let (status, v) = send(
        ep,
        "POST",
        &format!("{}/devicecode", ep.microsoft),
        None,
        Some(Body::Form(&[("client_id", CLIENT_ID), ("scope", SCOPE)])),
        "Microsoft",
    )?;
    match (status, str_field(&v, "user_code"), str_field(&v, "device_code")) {
        (200, Some(user_code), Some(device_code)) => Ok(DeviceCode {
            user_code,
            verification_uri: str_field(&v, "verification_uri")
                .unwrap_or_else(|| "https://www.microsoft.com/link".into()),
            interval: v.get("interval").and_then(Value::as_u64).unwrap_or(5).clamp(1, 60),
            // Bounded: a huge number would overflow the waits.
            expires_at: now().saturating_add(
                v.get("expires_in").and_then(Value::as_u64).unwrap_or(900).min(3600),
            ),
            device_code,
        }),
        _ => Err(oauth_error(status, &v)),
    }
}

/// The OAuth error codes as messages for the player; any other is not the server's text.
fn oauth_error(status: u16, v: &Value) -> String {
    match v.get("error").and_then(Value::as_str) {
        Some("authorization_declined") => "Sign-in was declined in the browser.".into(),
        Some("expired_token") => "The sign-in code expired. Start again.".into(),
        Some("bad_verification_code") => "The sign-in code was not recognised. Start again.".into(),
        Some("invalid_grant") => SIGN_IN_AGAIN.into(),
        Some("invalid_client" | "unauthorized_client") => {
            "Microsoft refused Sunset's app registration (client ID).".into()
        }
        Some(_) | None => format!("Microsoft sign-in failed ({status})."),
    }
}

enum Poll {
    Pending,
    /// The server asked to poll less often.
    SlowDown,
    /// No answer: the player may still be signing in, so the wait goes on, less often.
    Unreachable(String),
    /// Busy (429, 5xx): wait longer.
    Busy,
    Done(MsTokens),
}

fn poll(ep: &Endpoints, code: &DeviceCode) -> Result<Poll, String> {
    let sent = send(
        ep,
        "POST",
        &format!("{}/token", ep.microsoft),
        None,
        Some(Body::Form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", CLIENT_ID),
            ("device_code", &code.device_code),
        ])),
        "Microsoft",
    );
    let (status, v) = match sent {
        Ok(answer) => answer,
        Err(unreachable) => return Ok(Poll::Unreachable(unreachable)),
    };
    match v.get("error").and_then(Value::as_str) {
        Some("authorization_pending") => return Ok(Poll::Pending),
        Some("slow_down") => return Ok(Poll::SlowDown),
        _ if status == 429 || status >= 500 => return Ok(Poll::Busy),
        _ => {}
    }
    ms_tokens(status, &v).map(Poll::Done)
}

fn ms_tokens(status: u16, v: &Value) -> Result<MsTokens, String> {
    match (status, str_field(v, "access_token"), str_field(v, "refresh_token")) {
        (200, Some(access), Some(refresh)) => Ok(MsTokens { access, refresh }),
        _ => Err(oauth_error(status, v)),
    }
}

/// Waits for the player to finish on the other device, polling as Microsoft asks, until the code
/// expires or `cancel` is set.
fn wait_for_sign_in(
    ep: &Endpoints,
    code: &DeviceCode,
    cancel: &AtomicBool,
) -> Result<MsTokens, String> {
    let mut base = code.interval;
    let mut interval = base;
    let mut failed = None;
    loop {
        // Never past the code's end, so its expiry is said when it comes.
        let wait = interval.min(code.expires_at.saturating_sub(now()) + 1);
        let until = Instant::now() + Duration::from_secs(wait);
        while Instant::now() < until {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if now() > code.expires_at {
            return Err(failed.unwrap_or_else(|| "The sign-in code expired. Start again.".into()));
        }
        match poll(ep, code)? {
            Poll::Pending => {
                failed = None;
                interval = base;
            }
            Poll::SlowDown => {
                failed = None;
                base = (base + 5).min(60);
                interval = base;
            }
            Poll::Unreachable(why) => {
                failed = Some(why);
                interval = (interval * 2).min(60);
            }
            Poll::Busy => {
                failed = None;
                interval = (interval * 2).min(60);
            }
            Poll::Done(tokens) => return Ok(tokens),
        }
    }
}

fn refresh_ms(ep: &Endpoints, refresh: &str) -> Result<MsTokens, String> {
    let (status, v) = send(
        ep,
        "POST",
        &format!("{}/token", ep.microsoft),
        None,
        Some(Body::Form(&[
            ("grant_type", "refresh_token"),
            ("client_id", CLIENT_ID),
            ("refresh_token", refresh),
            ("scope", SCOPE),
        ])),
        "Microsoft",
    )?;
    ms_tokens(status, &v)
}

/// The XSTS `XErr` codes, as the official launcher explains them.
fn xsts_error(code: u64) -> String {
    match code {
        2148916233 => "This Microsoft account has no Xbox profile yet. Sign in once at xbox.com to create one, then try again.".into(),
        2148916235 => "Xbox Live is not available in your country or region.".into(),
        2148916236 | 2148916237 => "This account needs adult verification on xbox.com before it can play.".into(),
        2148916238 => "This is a child account: an adult has to add it to a Microsoft family first.".into(),
        other => format!("Xbox Live refused the sign-in (error {other})."),
    }
}

/// The Minecraft token, its expiry and the Xbox user id, from the Microsoft access token through
/// Xbox Live and XSTS.
fn minecraft_login(
    ep: &Endpoints,
    ms_access: &str,
    step: &dyn Fn(&'static str),
) -> Result<(String, u64, Option<String>), String> {
    step("Signing in to Xbox Live…");
    let (status, xbl) = send(
        ep,
        "POST",
        &ep.xbox_user,
        None,
        Some(Body::Json(json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={ms_access}"),
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        }))),
        "Xbox Live",
    )?;
    let xbl_token = str_field(&xbl, "Token")
        .filter(|_| status == 200)
        .ok_or_else(|| format!("Xbox Live refused the sign-in ({status})."))?;
    let (status, xsts) = send(
        ep,
        "POST",
        &ep.xsts,
        None,
        Some(Body::Json(json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT",
        }))),
        "Xbox Live",
    )?;
    if let Some(code) = xsts.get("XErr").and_then(Value::as_u64) {
        return Err(xsts_error(code));
    }
    let claims = xsts.pointer("/DisplayClaims/xui/0");
    let (Some(xsts_token), Some(uhs)) = (
        str_field(&xsts, "Token").filter(|_| status == 200),
        claims.and_then(|c| str_field(c, "uhs")),
    ) else {
        return Err(format!("Xbox Live refused the sign-in ({status})."));
    };
    let xuid = claims.and_then(|c| str_field(c, "xid"));
    step("Getting the Minecraft session…");
    let (token, expires_in) = minecraft_token(ep, &format!("XBL3.0 x={uhs};{xsts_token}"))?;
    Ok((token, now().saturating_add(expires_in.min(7 * 86_400)), xuid))
}

/// `launcher/login` first: a new account's token from `login_with_xbox` names no profile, so an
/// online-mode server answers "Profile not found" (Horizon's finding). `login_with_xbox` is the
/// fallback.
fn minecraft_token(ep: &Endpoints, xtoken: &str) -> Result<(String, u64), String> {
    let lifetime = |v: &Value| v.get("expires_in").and_then(Value::as_u64).unwrap_or(86400);
    let launcher = send(
        ep,
        "POST",
        &format!("{}/launcher/login", ep.minecraft),
        None,
        Some(Body::Json(json!({ "xtoken": xtoken, "platform": "PC_LAUNCHER" }))),
        "the Minecraft services",
    );
    if let Ok((200, v)) = &launcher
        && let Some(token) = str_field(v, "access_token")
    {
        return Ok((token, lifetime(v)));
    }
    let (status, mc) = send(
        ep,
        "POST",
        &format!("{}/authentication/login_with_xbox", ep.minecraft),
        None,
        Some(Body::Json(json!({ "identityToken": xtoken }))),
        "the Minecraft services",
    )?;
    match (status, str_field(&mc, "access_token")) {
        (200, Some(token)) => Ok((token, lifetime(&mc))),
        (403, _) => Err("The Minecraft services refused Sunset's app: it isn't approved.".into()),
        (429, _) => Err("Too many sign-ins in a short time. Wait a minute and try again.".into()),
        _ => Err(format!("The Minecraft services refused the sign-in ({status}).")),
    }
}

/// Whether the account owns Minecraft: Java Edition (Game Pass included).
fn owns_game(ep: &Endpoints, token: &str) -> Result<bool, String> {
    let (status, v) = send(
        ep,
        "GET",
        &format!("{}/entitlements/mcstore", ep.minecraft),
        Some(token),
        None,
        "the Minecraft services",
    )?;
    if status != 200 {
        return Err(format!("Could not check which games this account owns ({status})."));
    }
    Ok(v.get("items").and_then(Value::as_array).is_some_and(|items| {
        items.iter().any(|i| {
            matches!(
                i.get("name").and_then(Value::as_str),
                Some("game_minecraft" | "product_minecraft")
            )
        })
    }))
}

/// The profile; none when the account has none.
fn profile(ep: &Endpoints, token: &str) -> Result<Option<Account>, String> {
    let (status, v) = send(
        ep,
        "GET",
        &format!("{}/minecraft/profile", ep.minecraft),
        Some(token),
        None,
        "the Minecraft services",
    )?;
    if status == 404 {
        return Ok(None);
    }
    match (status, str_field(&v, "id"), str_field(&v, "name")) {
        (200, Some(uuid), Some(name)) => {
            let uuid = uuid.replace('-', "").to_lowercase();
            let valid = uuid.len() == 32 && uuid.bytes().all(|b| b.is_ascii_hexdigit());
            let named = !name.is_empty() && name.chars().count() <= 16;
            match valid && named {
                true => Ok(Some(Account { uuid, name })),
                false => Err("Could not read the Minecraft profile.".into()),
            }
        }
        _ => Err(format!("Could not read the Minecraft profile ({status}).")),
    }
}

/// From Microsoft tokens to a checked account: Xbox, XSTS, Minecraft, ownership, profile.
fn finish_sign_in(
    ep: &Endpoints,
    ms: MsTokens,
    step: &dyn Fn(&'static str),
) -> Result<(Account, Secrets), String> {
    let (minecraft_token, minecraft_expires_at, xuid) = minecraft_login(ep, &ms.access, step)?;
    let account = checked_profile(ep, &minecraft_token, step)?;
    Ok((
        account,
        Secrets { refresh_token: ms.refresh, minecraft_token, minecraft_expires_at, xuid },
    ))
}

fn checked_profile(
    ep: &Endpoints,
    token: &str,
    step: &dyn Fn(&'static str),
) -> Result<Account, String> {
    step("Checking Minecraft ownership…");
    if !owns_game(ep, token)? {
        return Err(DOES_NOT_OWN.into());
    }
    step("Loading the Minecraft profile…");
    profile(ep, token)?.ok_or_else(|| NO_PROFILE.into())
}

/// A new Minecraft token through the refresh token, ownership and the profile checked again (the
/// name may have changed). `secrets` keeps a rotated refresh token whatever happens after.
fn renew(ep: &Endpoints, account: &Account, secrets: &mut Secrets) -> Result<Account, String> {
    let ms = refresh_ms(ep, &secrets.refresh_token)?;
    secrets.refresh_token = ms.refresh;
    let (token, expires_at, xuid) = minecraft_login(ep, &ms.access, &|_| {})?;
    let current = checked_profile(ep, &token, &|_| {})?;
    if current.uuid != account.uuid {
        return Err(OTHER_PROFILE.into());
    }
    secrets.minecraft_token = token;
    secrets.minecraft_expires_at = expires_at;
    secrets.xuid = xuid.or(secrets.xuid.take());
    Ok(current)
}

// ----- What is kept ------------------------------------------------------------------------------

/// This run's sign-in when it couldn't be sealed: it lasts until the restart into the game.
static MEMORY: Mutex<Option<(Account, Secrets)>> = Mutex::new(None);

fn lock_memory() -> std::sync::MutexGuard<'static, Option<(Account, Secrets)>> {
    MEMORY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps a new sign-in: sealed in `state`, else in memory for this run (the error says why).
fn keep(state: &Path, account: &Account, secrets: &Secrets) -> Result<(), String> {
    let _ = sign_out(state);
    let kept = store(state, account, secrets);
    if kept.is_err() {
        *lock_memory() = Some((account.clone(), secrets.clone()));
    }
    kept
}

/// Seals `secrets` into `sign-in.bin` and writes `account.json`, or updates this run's copy when
/// that is where the sign-in lives.
fn store(state: &Path, account: &Account, secrets: &Secrets) -> Result<(), String> {
    {
        let mut memory = lock_memory();
        if memory.is_some() {
            *memory = Some((account.clone(), secrets.clone()));
            return Ok(());
        }
    }
    let plain = json!({
        "refresh_token": secrets.refresh_token,
        "minecraft_token": secrets.minecraft_token,
        "minecraft_expires_at": secrets.minecraft_expires_at,
        "xuid": secrets.xuid,
        "uuid": account.uuid,
    })
    .to_string();
    let sealed = seal::seal(plain.as_bytes())?;
    let dir = state.join(FOLDER);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    write_replacing(&dir.join(SEALED), &sealed)?;
    let public = json!({ "uuid": account.uuid, "name": account.name }).to_string();
    write_replacing(&dir.join(PUBLIC), public.as_bytes())
}

/// Writes through a temporary file and a rename, so a cut-off write leaves the old file.
fn write_replacing(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("new");
    std::fs::write(&temporary, bytes).and_then(|()| std::fs::rename(&temporary, path)).map_err(
        |e| {
            let _ = std::fs::remove_file(&temporary);
            format!("{}: {e}", path.display())
        },
    )
}

fn read_secrets(state: &Path) -> Result<Secrets, String> {
    let dir = state.join(FOLDER);
    let sealed = std::fs::read(dir.join(SEALED)).map_err(|e| format!("{SEALED}: {e}"))?;
    let plain = seal::unseal(&sealed)?;
    let v: Value = serde_json::from_slice(&plain).map_err(|_| "the saved sign-in is damaged")?;
    let public = signed_in(state).ok_or("the saved account is damaged")?;
    match (
        str_field(&v, "refresh_token"),
        str_field(&v, "minecraft_token"),
        v.get("minecraft_expires_at").and_then(Value::as_u64),
        str_field(&v, "uuid"),
    ) {
        (Some(refresh_token), Some(minecraft_token), Some(minecraft_expires_at), Some(uuid))
            if uuid == public.uuid =>
        {
            Ok(Secrets {
                refresh_token,
                minecraft_token,
                minecraft_expires_at,
                xuid: str_field(&v, "xuid"),
            })
        }
        _ => Err("the saved sign-in is damaged".into()),
    }
}

/// Whether `why` means the kept sign-in can't be used again: Microsoft refused it, or the
/// account changed.
fn is_final(why: &str) -> bool {
    [SIGN_IN_AGAIN, OTHER_PROFILE, DOES_NOT_OWN, NO_PROFILE].contains(&why)
}

/// Forgets a sign-in that can't be used any more, and says to sign in again.
fn forget(state: &Path, why: String) -> String {
    let _ = sign_out(state);
    match is_final(&why) {
        true => why,
        false => format!("The saved sign-in can't be read ({why}). Sign in again."),
    }
}

/// The session file the game run reads once (`AuthSession::parse`'s format).
fn write_session(state: &Path, account: &Account, secrets: &Secrets) -> Result<PathBuf, String> {
    let path = state.join(SESSION_FILE);
    let body = json!({
        "name": account.name,
        "uuid": account.uuid,
        "access_token": secrets.minecraft_token,
        "user_type": "msa",
        "xuid": secrets.xuid,
    });
    let _ = std::fs::remove_file(&path);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    let mut file = options.open(&path).map_err(|e| format!("{SESSION_FILE}: {e}"))?;
    std::io::Write::write_all(&mut file, body.to_string().as_bytes()).map_err(|e| {
        let _ = std::fs::remove_file(&path);
        format!("{SESSION_FILE}: {e}")
    })?;
    Ok(path)
}

/// Sealing for this console's user (Windows' data protection, `LOCAL=user`).
mod seal {
    #[cfg(target_vendor = "uwp")]
    pub fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
        use windows::Security::Cryptography::DataProtection::DataProtectionProvider;
        let provider = DataProtectionProvider::CreateOverloadExplicit(
            &windows::core::HSTRING::from("LOCAL=user"),
        )
        .map_err(|e| why("protect", &e))?;
        let sealed = provider
            .ProtectAsync(&buffer(plain)?)
            .and_then(|op| op.join())
            .map_err(|e| why("protect", &e))?;
        bytes(&sealed)
    }

    #[cfg(target_vendor = "uwp")]
    pub fn unseal(sealed: &[u8]) -> Result<Vec<u8>, String> {
        use windows::Security::Cryptography::DataProtection::DataProtectionProvider;
        let provider = DataProtectionProvider::new().map_err(|e| why("unprotect", &e))?;
        let plain = provider
            .UnprotectAsync(&buffer(sealed)?)
            .and_then(|op| op.join())
            .map_err(|e| why("unprotect", &e))?;
        bytes(&plain)
    }

    #[cfg(target_vendor = "uwp")]
    fn why(what: &str, e: &windows::core::Error) -> String {
        format!("data protection refused to {what} ({:#010x})", e.code().0)
    }

    #[cfg(target_vendor = "uwp")]
    fn buffer(data: &[u8]) -> Result<windows::Storage::Streams::IBuffer, String> {
        windows::Security::Cryptography::CryptographicBuffer::CreateFromByteArray(data)
            .map_err(|e| why("read", &e))
    }

    #[cfg(target_vendor = "uwp")]
    fn bytes(buffer: &windows::Storage::Streams::IBuffer) -> Result<Vec<u8>, String> {
        let mut out = windows::core::Array::<u8>::new();
        windows::Security::Cryptography::CryptographicBuffer::CopyToByteArray(buffer, &mut out)
            .map_err(|e| why("read", &e))?;
        Ok(out.to_vec())
    }

    /// Tests: a marked copy, so they can check what was kept.
    #[cfg(all(test, not(target_vendor = "uwp")))]
    pub fn seal(plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok([b"test-seal:".as_slice(), plain].concat())
    }

    #[cfg(all(test, not(target_vendor = "uwp")))]
    pub fn unseal(sealed: &[u8]) -> Result<Vec<u8>, String> {
        sealed
            .strip_prefix(b"test-seal:".as_slice())
            .map(<[u8]>::to_vec)
            .ok_or_else(|| "not sealed".into())
    }

    /// Elsewhere (the game on a PC with the launcher page forced on) nothing is sealed: a
    /// sign-in lasts until the restart.
    #[cfg(all(not(test), not(target_vendor = "uwp")))]
    pub fn seal(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("this system can't seal it".into())
    }

    #[cfg(all(not(test), not(target_vendor = "uwp")))]
    pub fn unseal(_: &[u8]) -> Result<Vec<u8>, String> {
        Err("this system can't unseal it".into())
    }
}

#[cfg(test)]
mod tests;
