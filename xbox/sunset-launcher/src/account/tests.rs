use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;

/// One request the fake services saw.
#[derive(Clone, Debug)]
struct Seen {
    path: String,
    body: String,
    auth: Option<String>,
}

/// A local stand-in for Microsoft, Xbox Live and the Minecraft services: `route` answers each
/// request, told how many times its path was asked before.
struct Services {
    endpoints: Endpoints,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Services {
    fn new(route: impl Fn(&Seen, usize) -> (u16, Value) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::<Seen>::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap().to_owned();
                let (mut length, mut auth) = (0, None);
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let header = header.trim_end();
                    if header.is_empty() {
                        break;
                    }
                    let (name, value) = header.split_once(':').unwrap();
                    match name.to_ascii_lowercase().as_str() {
                        "content-length" => length = value.trim().parse().unwrap(),
                        "authorization" => auth = Some(value.trim().to_owned()),
                        _ => {}
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let request = Seen { path, body: String::from_utf8(body).unwrap(), auth };
                let before = {
                    let mut log = log.lock().unwrap();
                    let before = log.iter().filter(|s| s.path == request.path).count();
                    log.push(request.clone());
                    before
                };
                let (status, answer) = route(&request, before);
                let answer = answer.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
        Self { endpoints: Endpoints::local(&base), seen }
    }

    fn seen(&self, path: &str) -> Vec<Seen> {
        self.seen.lock().unwrap().iter().filter(|s| s.path == path).cloned().collect()
    }
}

const UUID: &str = "0123456789abcdef0123456789abcdef";

/// The services as they answer an account that owns the game, from the Xbox step on.
fn owner(request: &Seen) -> (u16, Value) {
    match request.path.as_str() {
        "/xbl" => {
            (200, json!({ "Token": "xbl-token", "DisplayClaims": { "xui": [{ "uhs": "uhs-1" }] } }))
        }
        "/xsts" => (
            200,
            json!({ "Token": "xsts-token", "DisplayClaims": { "xui": [{ "uhs": "uhs-1", "xid": "2535400000000001" }] } }),
        ),
        "/mc/launcher/login" => (200, json!({ "access_token": "mc-token-1", "expires_in": 86400 })),
        "/mc/entitlements/mcstore" => (
            200,
            json!({ "items": [{ "name": "product_minecraft" }, { "name": "game_minecraft" }] }),
        ),
        "/mc/minecraft/profile" => (
            200,
            json!({ "id": "01234567-89ab-cdef-0123-456789ABCDEF", "name": "Steve", "skins": [] }),
        ),
        other => panic!("unexpected request to {other}"),
    }
}

/// Microsoft's device-code answers: a code, then one "pending" poll, then the tokens.
fn microsoft(request: &Seen, before: usize) -> Option<(u16, Value)> {
    match request.path.as_str() {
        "/ms/devicecode" => Some((
            200,
            json!({ "user_code": "ABCD-EFGH", "device_code": "device-secret", "verification_uri": "https://www.microsoft.com/link", "expires_in": 900, "interval": 1 }),
        )),
        "/ms/token" if before == 0 => Some((400, json!({ "error": "authorization_pending" }))),
        "/ms/token" => {
            Some((200, json!({ "access_token": "ms-access", "refresh_token": "refresh-1" })))
        }
        _ => None,
    }
}

fn run_sign_in(services: &Services, state: &Path, cancel: &AtomicBool) -> Vec<Event> {
    let events = Mutex::new(Vec::new());
    sign_in(&services.endpoints, state, cancel, &|e| events.lock().unwrap().push(e));
    events.into_inner().unwrap()
}

fn session(state: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(state.join(SESSION_FILE)).unwrap()).unwrap()
}

fn steve() -> Account {
    Account { uuid: UUID.into(), name: "Steve".into() }
}

#[test]
fn signing_in_keeps_the_owner_and_play_hands_the_game_its_session() {
    let services = Services::new(|r, before| microsoft(r, before).unwrap_or_else(|| owner(r)));
    let state = tempfile::tempdir().unwrap();
    let events = run_sign_in(&services, state.path(), &AtomicBool::new(false));

    let code = events.iter().find_map(|e| match e {
        Event::Code { user_code, uri, .. } => Some((user_code.as_str(), uri.as_str())),
        _ => None,
    });
    assert_eq!(code, Some(("ABCD-EFGH", "https://www.microsoft.com/link")));
    assert_eq!(events.last(), Some(&Event::Done(Ok((steve(), None)))));
    // Sunset's own app, the scope Horizon asks for, and the device code traded only at /token.
    let asked = &services.seen("/ms/devicecode")[0].body;
    assert!(asked.contains("client_id=0f97f63e-7782-4a3c-9eff-f1faa62803af"), "{asked}");
    assert!(asked.contains("scope=XboxLive.signin+offline_access"), "{asked}");
    assert_eq!(services.seen("/ms/token").len(), 2);
    assert!(services.seen("/xbl")[0].body.contains("\"RpsTicket\":\"d=ms-access\""));
    assert!(services.seen("/mc/launcher/login")[0].body.contains("XBL3.0 x=uhs-1;xsts-token"));
    assert_eq!(
        services.seen("/mc/entitlements/mcstore")[0].auth.as_deref(),
        Some("Bearer mc-token-1")
    );

    assert_eq!(signed_in(state.path()), Some(steve()));
    let kept = std::fs::read(state.path().join("account").join("sign-in.bin")).unwrap();
    assert!(kept.starts_with(b"test-seal:"), "the tokens are kept sealed");

    // A token with a day left goes to the game as it is, without asking the services again.
    let asked_before = services.seen.lock().unwrap().len();
    assert_eq!(prepare_play(&services.endpoints, state.path()), Ok(Some(steve())));
    assert_eq!(services.seen.lock().unwrap().len(), asked_before);
    assert_eq!(
        session(state.path()),
        json!({ "name": "Steve", "uuid": UUID, "access_token": "mc-token-1", "user_type": "msa", "xuid": "2535400000000001" })
    );
}

#[test]
fn an_account_that_does_not_own_the_game_is_not_kept() {
    let services = Services::new(|r, before| {
        microsoft(r, before).unwrap_or_else(|| match r.path.as_str() {
            "/mc/entitlements/mcstore" => (200, json!({ "items": [] })),
            _ => owner(r),
        })
    });
    let state = tempfile::tempdir().unwrap();
    let events = run_sign_in(&services, state.path(), &AtomicBool::new(false));
    assert_eq!(events.last(), Some(&Event::Done(Err(DOES_NOT_OWN.into()))));
    assert_eq!(signed_in(state.path()), None);
    assert_eq!(prepare_play(&services.endpoints, state.path()), Ok(None));
    assert!(!state.path().join(SESSION_FILE).exists());
}

#[test]
fn xbox_refusals_say_what_the_player_can_do() {
    let services = Services::new(|r, before| {
        microsoft(r, before).unwrap_or_else(|| match r.path.as_str() {
            "/xsts" => (401, json!({ "XErr": 2148916233u64 })),
            _ => owner(r),
        })
    });
    let state = tempfile::tempdir().unwrap();
    let events = run_sign_in(&services, state.path(), &AtomicBool::new(false));
    assert_eq!(
        events.last(),
        Some(&Event::Done(Err("This Microsoft account has no Xbox profile yet. Sign in once at xbox.com to create one, then try again.".into())))
    );
    assert_eq!(signed_in(state.path()), None);
}

#[test]
fn the_minecraft_token_falls_back_to_login_with_xbox() {
    let services = Services::new(|r, before| {
        microsoft(r, before).unwrap_or_else(|| match r.path.as_str() {
            "/mc/launcher/login" => (403, Value::Null),
            "/mc/authentication/login_with_xbox" => {
                (200, json!({ "access_token": "mc-token-x", "expires_in": 86400 }))
            }
            _ => owner(r),
        })
    });
    let state = tempfile::tempdir().unwrap();
    let events = run_sign_in(&services, state.path(), &AtomicBool::new(false));
    assert_eq!(events.last(), Some(&Event::Done(Ok((steve(), None)))));
    let fallback = &services.seen("/mc/authentication/login_with_xbox")[0].body;
    assert!(fallback.contains("\"identityToken\":\"XBL3.0 x=uhs-1;xsts-token\""), "{fallback}");
    prepare_play(&services.endpoints, state.path()).unwrap();
    assert_eq!(session(state.path())["access_token"], "mc-token-x");
}

#[test]
fn cancelling_stops_the_wait_for_the_player() {
    let services = Services::new(|r, _| match r.path.as_str() {
        "/ms/devicecode" => (
            200,
            json!({ "user_code": "ABCD-EFGH", "device_code": "d", "expires_in": 900, "interval": 1 }),
        ),
        _ => (400, json!({ "error": "authorization_pending" })),
    });
    let state = tempfile::tempdir().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        stop.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    let events = run_sign_in(&services, state.path(), &cancel);
    assert_eq!(events.last(), Some(&Event::Done(Err(CANCELLED.into()))));
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(signed_in(state.path()), None);
}

#[test]
fn cancelling_after_the_code_is_approved_keeps_nothing() {
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let services = Services::new(move |r, before| {
        // The player presses CANCEL as the console reaches Xbox Live.
        if r.path == "/xbl" {
            stop.store(true, Ordering::Relaxed);
        }
        microsoft(r, before).unwrap_or_else(|| owner(r))
    });
    let state = tempfile::tempdir().unwrap();
    let events = run_sign_in(&services, state.path(), &cancel);
    assert_eq!(events.last(), Some(&Event::Done(Err(CANCELLED.into()))));
    assert_eq!(signed_in(state.path()), None);
    assert!(!state.path().join("account").exists());
}

/// A kept sign-in whose Minecraft token has `left` seconds to go.
fn kept_sign_in(state: &Path, left: u64) {
    let secrets = Secrets {
        refresh_token: "refresh-1".into(),
        minecraft_token: "mc-token-old".into(),
        minecraft_expires_at: now() + left,
        xuid: Some("2535400000000001".into()),
    };
    store(state, &steve(), &secrets).unwrap();
}

#[test]
fn play_renews_a_token_with_less_than_an_hour_left() {
    let services = Services::new(|r, _| match r.path.as_str() {
        "/ms/token" => {
            (200, json!({ "access_token": "ms-access-2", "refresh_token": "refresh-2" }))
        }
        "/mc/launcher/login" => (200, json!({ "access_token": "mc-token-2", "expires_in": 86400 })),
        // The player renamed the profile since signing in.
        "/mc/minecraft/profile" => (200, json!({ "id": UUID, "name": "Alex" })),
        _ => owner(r),
    });
    let state = tempfile::tempdir().unwrap();
    kept_sign_in(state.path(), 600);
    let alex = Account { uuid: UUID.into(), name: "Alex".into() };
    assert_eq!(prepare_play(&services.endpoints, state.path()), Ok(Some(alex.clone())));
    assert_eq!(signed_in(state.path()), Some(alex), "the new name is kept for the next PLAY");
    assert_eq!(session(state.path())["name"], "Alex");
    let renewal = &services.seen("/ms/token")[0].body;
    assert!(renewal.contains("grant_type=refresh_token"), "{renewal}");
    assert!(renewal.contains("refresh_token=refresh-1"), "{renewal}");
    assert_eq!(session(state.path())["access_token"], "mc-token-2");
    // Microsoft rotated the refresh token: the new one is what is kept.
    let secrets = read_secrets(state.path()).unwrap();
    assert_eq!(secrets.refresh_token, "refresh-2");
    assert!(secrets.minecraft_expires_at > now() + 86000);
}

#[test]
fn a_sign_in_microsoft_no_longer_accepts_is_forgotten() {
    let services = Services::new(|r, _| match r.path.as_str() {
        "/ms/token" => (400, json!({ "error": "invalid_grant" })),
        other => panic!("unexpected request to {other}"),
    });
    let state = tempfile::tempdir().unwrap();
    kept_sign_in(state.path(), 600);
    assert_eq!(prepare_play(&services.endpoints, state.path()), Err(SIGN_IN_AGAIN.into()));
    assert_eq!(signed_in(state.path()), None);
    assert!(!state.path().join("account").join("sign-in.bin").exists());
    assert!(!state.path().join(SESSION_FILE).exists());
}

#[test]
fn a_busy_service_still_lets_a_working_token_play() {
    let services = Services::new(|_, _| (503, Value::Null));
    let state = tempfile::tempdir().unwrap();
    kept_sign_in(state.path(), 1800);
    assert_eq!(prepare_play(&services.endpoints, state.path()), Ok(Some(steve())));
    assert_eq!(session(state.path())["access_token"], "mc-token-old");
    assert_eq!(signed_in(state.path()), Some(steve()), "the sign-in is kept");

    // An expired token can't be handed over: the player is told, and stays signed in.
    let state = tempfile::tempdir().unwrap();
    kept_sign_in(state.path(), 0);
    assert_eq!(
        prepare_play(&services.endpoints, state.path()),
        Err("Microsoft sign-in failed (503).".into())
    );
    assert!(!state.path().join(SESSION_FILE).exists());
    assert_eq!(signed_in(state.path()), Some(steve()));
}

#[test]
fn signing_out_forgets_the_account_and_any_unread_session() {
    let state = tempfile::tempdir().unwrap();
    kept_sign_in(state.path(), 86400);
    let services = Services::new(|r, _| panic!("unexpected request to {}", r.path));
    prepare_play(&services.endpoints, state.path()).unwrap();
    sign_out(state.path()).unwrap();
    assert_eq!(signed_in(state.path()), None);
    assert!(!state.path().join(SESSION_FILE).exists());
    assert!(!state.path().join("account").join("account.json").exists());
}
