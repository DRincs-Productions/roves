//! Host API of the CEF players: same-origin routes `/__roves/<module>/<cmd>` on the game's
//! loopback server (`server.rs`), called by `@drincs/roves-api` when the page sees
//! `window.__ROVES__.transport === "http"`. It replaces the Servo shell's `roves:` and
//! `saves:` custom schemes: welding owns `CefApp` and the render-process handler, so the
//! players register no custom scheme. Platform-neutral; each player compiles this file
//! through `#[path]` and supplies its own [`HostConfig`].
//!
//! Request guard ([`check_request`]), modelled on Chromium's DevTools HTTP handler
//! (`content/browser/devtools/devtools_http_handler.cc` at f2700724f59f:
//! `RequestIsSafeToServe` refuses a `Host` that is not an IP literal or localhost, the
//! DNS-rebinding defence; `OnWebSocketRequest` refuses an `Origin` other than the server's
//! own). Stricter here, because only the game document is a legitimate caller:
//! - `Host` must be exactly `127.0.0.1:<port>` (a rebound DNS name never matches);
//! - the custom header `X-Roves-Api: 1` is required, so a cross-origin page needs a CORS
//!   preflight, and preflights (`OPTIONS`) are always refused without any CORS header;
//! - an `Origin` header, when present, must be the server's own origin, and
//!   `Sec-Fetch-Site`, when present, must be `same-origin`.
//!
//! No response carries CORS headers; every response is `Cache-Control: no-store`.
//! Commands that change state require `POST`. Modules are a name -> [`Module`] map: `core`,
//! `saves`, `steam` and `mods` (`server::mods`) (Steamworks only through a player-supplied [`SteamApi`]; this file never
//! links Steamworks, so every player builds it).

use std::{
    collections::HashMap,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, UNIX_EPOCH},
};

use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::Response,
    routing::any,
};
use base64::Engine as _;
use serde_json::{Value, json};

/// Path prefix of every host API route; never served from the game directory.
pub const PREFIX: &str = "/__roves/";
/// Required request header (value `1`).
pub const API_HEADER: &str = "x-roves-api";
/// Largest accepted request body (a save may hold a screenshot).
pub const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
/// Longest save key, in UTF-8 bytes (the Servo `saves:` limit).
pub const MAX_KEY_BYTES: usize = 200;
/// File suffix of a save; `list` reports only these.
const SAVE_SUFFIX: &str = ".save";
/// Suffix of in-flight temporary files (never a save).
const TEMP_SUFFIX: &str = ".tmp";
/// Copies of the saves, next to the saves directory and not inside it: a sync of `saves/`
/// (Steam Auto-Cloud) must not carry them to another computer.
const BACKUP_DIR: &str = "saves-backup";
/// First bytes of a copy; then the CRC-32 of the rest, the save's modification time
/// (nanoseconds since 1970) and the save's bytes, numbers in little endian.
const BACKUP_MAGIC: &[u8; 4] = b"RSB1";

/// What a player hands to the host API.
pub struct HostConfig {
    /// `<persistent profile root>/saves`; `None` without a persistent profile (isolated or
    /// development runs), where `saves` answers "unavailable".
    pub saves_dir: Option<PathBuf>,
    /// `system_info`'s `engine_version`.
    pub engine_version: String,
    /// Asks the player's main loop to close the window through its ordinary close path.
    /// Called from the server thread with the command name; must not block.
    pub request_exit: Arc<dyn Fn(&'static str) + Send + Sync>,
    /// The player's Steamworks client (Windows player `steam` feature); `None`, or a handle
    /// already shut down, makes every `steam` command answer the legacy "unavailable" result.
    pub steam: Option<Arc<SteamHandle>>,
    /// The `mods` module (`server::mods::Mods`, README "Mods and DLC"); `None` answers "not
    /// supported" with an empty list.
    pub mods: Option<Arc<dyn Module>>,
    /// Startup preparation (README "Startup preparation"); `None` answers "not
    /// needed".
    pub prepare: Option<Arc<Prepare>>,
    /// Custom startup screen (README "Custom startup screen"); `None`: no splash declared.
    pub splash: Option<Arc<Splash>>,
}

/// What the page's custom startup screen asks of the player's native screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeRequest {
    /// Let the page (the overlay) replace the native screen.
    Release,
    /// Show a native screen again: the Roves one (`roves`) or the configured one.
    Show { roves: bool, bar: bool },
}

/// One message of the page's startup screen, drained by the player's main loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplashEvent {
    /// The overlay painted its first content (`core/splash_attached`).
    Attached,
    Native(NativeRequest),
    /// The overlay is gone (`core/splash_finished`): `done`, `error` or `cap`.
    Finished {
        reason: String,
        elapsed_ms: u64,
    },
}

/// Custom startup screen (`roves-game.json` `splash`): `core/splash_state` tells the page's
/// runtime (`@drincs/roves-api/splash`) the game and the native mode; the page's messages
/// queue here until the main loop drains them ([`Splash::drain`]).
#[derive(Debug)]
pub struct Splash {
    state: Value,
    events: Mutex<Vec<SplashEvent>>,
}

impl Splash {
    /// `state`: the `core/splash_state` answer (`game`, `mode`, `hold`, `prepare`).
    pub fn new(state: Value) -> Self {
        Self {
            state,
            events: Mutex::default(),
        }
    }

    /// The page's messages since the last call, in order.
    pub fn drain(&self) -> Vec<SplashEvent> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn push(&self, event: SplashEvent) {
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        // A page cannot grow the queue without bound between two loop turns.
        if events.len() < 64 {
            events.push(event);
        }
    }

    fn call(&self, cmd: &str, call: &Call<'_>) -> Reply {
        if cmd == "splash_state" {
            return Reply::Json(self.state.clone());
        }
        if !call.post() {
            return Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only");
        }
        match cmd {
            "splash_attached" => self.push(SplashEvent::Attached),
            "splash_native" => {
                let request = match call.arg("action") {
                    Some("release" | "hide") => NativeRequest::Release,
                    Some("show") => NativeRequest::Show {
                        roves: call.arg("screen") == Some("roves"),
                        bar: call.arg("bar") != Some("false"),
                    },
                    _ => return Reply::Error(StatusCode::BAD_REQUEST, "action: release or show"),
                };
                self.push(SplashEvent::Native(request));
            },
            "splash_finished" => {
                let reason = call
                    .arg("reason")
                    .filter(|r| {
                        !r.is_empty() && r.len() <= 16 && r.bytes().all(|b| b.is_ascii_lowercase())
                    })
                    .unwrap_or("done");
                let elapsed_ms = call
                    .arg("elapsed_ms")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                self.push(SplashEvent::Finished {
                    reason: reason.to_owned(),
                    elapsed_ms,
                });
            },
            _ => return Reply::Error(StatusCode::NOT_FOUND, "unknown command"),
        }
        Reply::Json(Value::Bool(true))
    }
}

/// Startup preparation: at every launch, a game that declares `"prepare": true` in
/// `roves-game.json` does its own startup work (downloading assets, loading data) under the
/// startup screen. `core/prepare_needed` tells the page whether to do it; `core/prepared`
/// ends it.
#[derive(Debug, Default)]
pub struct Prepare {
    needed: bool,
    done: std::sync::atomic::AtomicBool,
}

impl Prepare {
    pub fn new(needed: bool) -> Self {
        Self {
            needed,
            done: Default::default(),
        }
    }

    /// This launch prepares (declared by the game).
    pub fn needed(&self) -> bool {
        self.needed
    }

    /// The startup screen waits for `core/prepared` (bounded by the player).
    pub fn holding(&self) -> bool {
        self.needed && !self.done.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn finish(&self) {
        self.done.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Set by `core/relaunch`; the player's entry point starts the game again after the browser
/// shut down and the profile lock was released ([`relaunch_if_requested`]).
static RELAUNCH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Called by each player's entry point after its run returned: when the page asked for
/// `core/relaunch`, starts the same executable with the same arguments (a new process, so
/// mods and DLC enabled or disabled since the launch load from the start).
pub fn relaunch_if_requested() {
    if !RELAUNCH.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    let started = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .args(std::env::args_os().skip(1))
            .spawn()
    });
    if let Err(error) = started {
        eprintln!("roves: relaunch failed: {error}");
    }
}

/// Answer of one command.
#[derive(Debug, PartialEq)]
pub enum Reply {
    Json(Value),
    Error(StatusCode, &'static str),
}

/// One call, after the request guard.
pub struct Call<'a> {
    pub method: &'a Method,
    /// Decoded query pairs.
    pub query: &'a [(String, String)],
    /// `POST` body (empty for other methods).
    pub body: &'a [u8],
}

impl Call<'_> {
    pub fn arg(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub fn post(&self) -> bool {
        self.method == Method::POST
    }
}

/// A host API module (`core`, `saves`, `steam`). Runs on a blocking thread.
pub trait Module: Send + Sync {
    fn call(&self, cmd: &str, call: &Call<'_>) -> Reply;
}

/// The modules of one player.
#[derive(Clone)]
pub struct HostApi {
    modules: Arc<HashMap<&'static str, Arc<dyn Module>>>,
}

impl HostApi {
    /// `core`, `saves` and `steam`. Also returns the saves location status for the player's log:
    /// the directory, or why saves are unavailable.
    pub fn new(config: HostConfig) -> (Self, Result<PathBuf, String>) {
        let saves = Saves::open(config.saves_dir);
        let status = saves.status();
        let mut modules: HashMap<&'static str, Arc<dyn Module>> = HashMap::new();
        modules.insert(
            "core",
            Arc::new(Core {
                engine_version: config.engine_version,
                request_exit: config.request_exit,
                prepare: config.prepare,
                splash: config.splash,
            }),
        );
        modules.insert("saves", Arc::new(saves));
        modules.insert(
            "steam",
            Arc::new(Steam {
                handle: config.steam,
            }),
        );
        modules.insert("mods", config.mods.unwrap_or_else(|| Arc::new(NoMods)));
        (
            Self {
                modules: Arc::new(modules),
            },
            status,
        )
    }

    /// Routes under [`PREFIX`] for the server at `origin` (`http://127.0.0.1:<port>`).
    pub fn router(self, origin: &str) -> Router {
        let origin = Arc::<str>::from(origin);
        Router::new().route(
            "/__roves/{*path}",
            any(move |req: Request| {
                let api = self.clone();
                let origin = origin.clone();
                async move { api.handle(&origin, req).await }
            }),
        )
    }

    async fn handle(&self, origin: &str, req: Request) -> Response {
        if let Err(reason) = check_request(req.headers(), req.method(), origin) {
            return refused(StatusCode::FORBIDDEN, reason);
        }
        let Some((module, cmd)) = req
            .uri()
            .path()
            .strip_prefix(PREFIX)
            .and_then(|rest| rest.split_once('/'))
            .filter(|(m, c)| !m.is_empty() && !c.is_empty() && !c.contains('/'))
            .map(|(m, c)| (m.to_owned(), c.to_owned()))
        else {
            return refused(StatusCode::NOT_FOUND, "unknown command");
        };
        let Some(handler) = self.modules.get(module.as_str()).cloned() else {
            return refused(StatusCode::NOT_FOUND, "unknown module");
        };
        let method = req.method().clone();
        if method != Method::GET && method != Method::POST {
            return refused(StatusCode::METHOD_NOT_ALLOWED, "GET or POST only");
        }
        let query: Vec<(String, String)> = req
            .uri()
            .query()
            .map(|q| form_urlencoded::parse(q.as_bytes()).into_owned().collect())
            .unwrap_or_default();
        let body = if method == Method::POST {
            match axum::body::to_bytes(req.into_body(), MAX_BODY_BYTES).await {
                Ok(bytes) => bytes,
                Err(_) => return refused(StatusCode::PAYLOAD_TOO_LARGE, "body too large"),
            }
        } else {
            Default::default()
        };
        // File I/O and fsync off the server thread, so game files keep being served.
        let reply = tokio::task::spawn_blocking(move || {
            handler.call(
                &cmd,
                &Call {
                    method: &method,
                    query: &query,
                    body: &body,
                },
            )
        })
        .await
        .unwrap_or(Reply::Error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "handler failed",
        ));
        match reply {
            Reply::Json(value) => {
                let mut response = Response::new(Body::from(value.to_string()));
                let headers = response.headers_mut();
                headers.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                );
                no_store(headers);
                response
            },
            Reply::Error(status, reason) => refused(status, reason),
        }
    }
}

/// The request guard (module docs). `origin` is the server's `http://127.0.0.1:<port>`.
pub fn check_request(
    headers: &HeaderMap,
    method: &Method,
    origin: &str,
) -> Result<(), &'static str> {
    if method == Method::OPTIONS {
        return Err("preflight refused");
    }
    let host = origin.strip_prefix("http://").unwrap_or_default();
    let header = |name: &str| headers.get(name).map(HeaderValue::as_bytes);
    if host.is_empty() || headers.get_all(header::HOST).iter().count() != 1 {
        return Err("host refused");
    }
    if header(header::HOST.as_str()) != Some(host.as_bytes()) {
        return Err("host refused");
    }
    if header(API_HEADER) != Some(b"1".as_slice()) {
        return Err("missing X-Roves-Api header");
    }
    if headers.contains_key(header::ORIGIN)
        && header(header::ORIGIN.as_str()) != Some(origin.as_bytes())
    {
        return Err("origin refused");
    }
    if let Some(site) = header("sec-fetch-site")
        && site != b"same-origin"
    {
        return Err("cross-site request refused");
    }
    Ok(())
}

fn no_store(headers: &mut HeaderMap) {
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
}

fn refused(status: StatusCode, reason: &'static str) -> Response {
    let mut response = Response::new(Body::from(reason));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    no_store(headers);
    response
}

/// `core`: the Servo shell's `roves:` commands that make sense in the CEF players.
struct Core {
    engine_version: String,
    request_exit: Arc<dyn Fn(&'static str) + Send + Sync>,
    prepare: Option<Arc<Prepare>>,
    splash: Option<Arc<Splash>>,
}

impl Module for Core {
    fn call(&self, cmd: &str, call: &Call<'_>) -> Reply {
        match cmd {
            "splash_state" | "splash_attached" | "splash_native" | "splash_finished" => {
                match self.splash.as_deref() {
                    Some(splash) => splash.call(cmd, call),
                    None if cmd == "splash_state" => Reply::Json(Value::Null),
                    None => Reply::Error(StatusCode::NOT_FOUND, "no splash declared"),
                }
            },
            "is_available" => Reply::Json(Value::Bool(true)),
            "prepare_needed" => Reply::Json(Value::Bool(
                self.prepare.as_deref().is_some_and(Prepare::holding),
            )),
            "prepared" if call.post() => {
                if let Some(prepare) = self.prepare.as_deref() {
                    prepare.finish();
                }
                Reply::Json(Value::Bool(true))
            },
            "prepared" => Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only"),
            "system_info" => Reply::Json(system_info(&self.engine_version)),
            // `clear_content_cache`: the CEF players serve the game straight from the package
            // (no extraction cache exists) and every loopback response is revalidated
            // (`server.rs` cache policy), so there is nothing stale to clear; the documented
            // contract "the game closes" is kept.
            "exit" | "close_window" | "clear_content_cache" if call.post() => {
                let cmd = match cmd {
                    "clear_content_cache" => "clear_content_cache",
                    _ => "exit",
                };
                (self.request_exit)(cmd);
                Reply::Json(Value::Bool(true))
            },
            // Closes through the ordinary path; the entry point then starts the game again.
            "relaunch" if call.post() => {
                RELAUNCH.store(true, std::sync::atomic::Ordering::SeqCst);
                (self.request_exit)("exit");
                Reply::Json(Value::Bool(true))
            },
            "exit" | "close_window" | "clear_content_cache" | "relaunch" => {
                Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only")
            },
            _ => Reply::Error(StatusCode::NOT_FOUND, "unknown command"),
        }
    }
}

/// `mods` without mod support (no `server::mods::Mods` given).
struct NoMods;

impl Module for NoMods {
    fn call(&self, cmd: &str, _: &Call<'_>) -> Reply {
        match cmd {
            "is_supported" | "restart_required" => Reply::Json(Value::Bool(false)),
            "list" => Reply::Json(Value::Array(Vec::new())),
            "set_enabled" | "set_order" => {
                Reply::Error(StatusCode::SERVICE_UNAVAILABLE, "mods unavailable")
            },
            _ => Reply::Error(StatusCode::NOT_FOUND, "unknown command"),
        }
    }
}

/// The Servo shell's `system_info` shape (`os_type`, `os_version`, `bitness`, `architecture`,
/// `engine_version`). `os_type` is `windows`/`macos`, or the Linux distribution id from
/// `/etc/os-release` (the source the old `sysinfo::System::distribution_id` read);
/// `os_version` is the distribution's `VERSION_ID` on Linux, `ProductVersion` from
/// `SystemVersion.plist` on macOS, and `null` on Windows (no OS-version crate in the graph).
pub fn system_info(engine_version: &str) -> Value {
    let (os_type, os_version) = os_identity();
    json!({
        "os_type": os_type,
        "os_version": os_version,
        "bitness": if cfg!(target_pointer_width = "64") { "64-bit" } else { "32-bit" },
        "architecture": std::env::consts::ARCH,
        "engine_version": engine_version,
    })
}

#[cfg(target_os = "linux")]
fn os_identity() -> (String, Option<String>) {
    let text = fs::read_to_string("/etc/os-release")
        .or_else(|_| fs::read_to_string("/usr/lib/os-release"))
        .unwrap_or_default();
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"').to_owned())
            .filter(|v| !v.is_empty())
    };
    (
        field("ID").unwrap_or_else(|| "linux".into()),
        field("VERSION_ID"),
    )
}

#[cfg(target_os = "macos")]
fn os_identity() -> (String, Option<String>) {
    let plist =
        fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").unwrap_or_default();
    let version = plist
        .split_once("<key>ProductVersion</key>")
        .and_then(|(_, rest)| rest.split_once("<string>"))
        .and_then(|(_, rest)| rest.split_once("</string>"))
        .map(|(v, _)| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    ("macos".into(), version)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn os_identity() -> (String, Option<String>) {
    (std::env::consts::OS.into(), None)
}

/// Validates a save key and returns its file name. Kept from the Servo `saves:` protocol:
/// non-empty, at most [`MAX_KEY_BYTES`], not `.`/`..`, no `/`, `\`, `:` or NUL. Added for
/// portable file names: no other control character, none of `<>"|?*`, no trailing dot or
/// space, and no Windows device name (`CON`, `NUL`, `COM1`, ...) before the first dot.
pub fn save_file_name(key: &str) -> Option<String> {
    const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];
    if key.is_empty()
        || key.len() > MAX_KEY_BYTES
        || key == "."
        || key == ".."
        || key.ends_with(['.', ' '])
        || key.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
        })
    {
        return None;
    }
    let stem = key.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    let numbered = upper.len() == 4
        && (upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper.as_bytes()[3].is_ascii_digit();
    if DEVICES.contains(&upper.as_str()) || numbered {
        return None;
    }
    Some(format!("{key}{SAVE_SUFFIX}"))
}

/// `saves`: one file per key under the profile's `saves/` directory, plus a checked copy of
/// each in [`BACKUP_DIR`] that replaces a damaged file on the next read.
pub struct Saves {
    dir: Result<PathBuf, String>,
    /// One command at a time: a read compares a save with its copy, a write replaces both.
    lock: Mutex<()>,
}

impl Saves {
    /// Creates the directory and removes temporary files left by an interrupted write.
    pub fn open(dir: Option<PathBuf>) -> Self {
        let dir = match dir {
            None => Err("no persistent profile".to_owned()),
            Some(dir) => match fs::create_dir_all(&dir) {
                Ok(()) => {
                    for dir in [&dir, &Self::backup_dir(&dir)] {
                        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                            let name = entry.file_name();
                            let name = name.to_string_lossy();
                            if name.starts_with('.') && name.ends_with(TEMP_SUFFIX) {
                                let _ = fs::remove_file(entry.path());
                            }
                        }
                    }
                    Ok(dir)
                },
                Err(error) => Err(format!("{}: {error}", dir.display())),
            },
        };
        Self {
            dir,
            lock: Mutex::default(),
        }
    }

    fn backup_dir(dir: &Path) -> PathBuf {
        dir.with_file_name(BACKUP_DIR)
    }

    /// Modification time of a save, in the unit kept in its copy.
    fn modified_ns(path: &Path) -> Option<u64> {
        let modified = fs::metadata(path).ok()?.modified().ok()?;
        u64::try_from(modified.duration_since(UNIX_EPOCH).ok()?.as_nanos()).ok()
    }

    /// Copies the save just written or read. Best effort: without a copy the save is only
    /// unprotected. Not flushed: a copy lost with the power fails its CRC and is ignored,
    /// while the save itself was flushed.
    fn back_up(dir: &Path, name: &str, data: &[u8]) {
        let Some(modified) = Self::modified_ns(&dir.join(name)) else {
            return;
        };
        let backups = Self::backup_dir(dir);
        let mut crc = crc32fast::Hasher::new();
        crc.update(&modified.to_le_bytes());
        crc.update(data);
        let mut copy = Vec::with_capacity(16 + data.len());
        copy.extend_from_slice(BACKUP_MAGIC);
        copy.extend_from_slice(&crc.finalize().to_le_bytes());
        copy.extend_from_slice(&modified.to_le_bytes());
        copy.extend_from_slice(data);
        let _ = fs::create_dir_all(&backups).and_then(|()| replace(&backups, name, &copy, false));
    }

    /// The copy of a save, when intact: the save's modification time and bytes.
    fn backup(dir: &Path, name: &str) -> Option<(u64, Vec<u8>)> {
        let mut copy = fs::read(Self::backup_dir(dir).join(name)).ok()?;
        let header = copy.get(..16)?;
        let crc = u32::from_le_bytes(header[4..8].try_into().ok()?);
        let modified = u64::from_le_bytes(header[8..].try_into().ok()?);
        if &header[..4] != BACKUP_MAGIC || crc32fast::hash(&copy[8..]) != crc {
            return None;
        }
        copy.drain(..16);
        Some((modified, copy))
    }

    /// Reads a save, and repairs it from its copy when it is damaged: unreadable or different
    /// from the copy although nobody wrote it since (same modification time), or left empty or
    /// full of zeros. A file somebody replaced (an edit, a cloud sync, another player version)
    /// has another time and wins over the copy. A missing file is a deleted save.
    fn read(dir: &Path, name: &str) -> Option<Vec<u8>> {
        let path = dir.join(name);
        let modified = Self::modified_ns(&path)?;
        let save = fs::read(&path).ok();
        let blank = save.as_ref().is_some_and(|s| s.iter().all(|b| *b == 0));
        match Self::backup(dir, name) {
            Some((_, copy)) if save.as_ref() == Some(&copy) => save,
            Some((written, copy)) if written == modified || blank => {
                // The old time too: `most_recent` must not promote a repaired save.
                let repaired = write_atomic(dir, name, &copy).and_then(|()| {
                    let time = UNIX_EPOCH + Duration::from_nanos(written);
                    fs::File::options()
                        .write(true)
                        .open(&path)?
                        .set_modified(time)
                });
                eprintln!("roves saves: {name} was damaged, copy used, repaired={repaired:?}");
                Some(copy)
            },
            _ => {
                if let Some(save) = save.as_ref().filter(|_| !blank) {
                    Self::back_up(dir, name, save);
                }
                save
            },
        }
    }

    /// Deletes a save, then its copy.
    fn remove(dir: &Path, name: &str) -> bool {
        let gone = match fs::remove_file(dir.join(name)) {
            Ok(()) => true,
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        };
        if gone {
            let _ = fs::remove_file(Self::backup_dir(dir).join(name));
        }
        gone
    }

    pub fn status(&self) -> Result<PathBuf, String> {
        self.dir.clone()
    }

    fn keys(dir: &Path) -> Vec<(String, fs::Metadata)> {
        let mut keys: Vec<(String, fs::Metadata)> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let key = name.strip_suffix(SAVE_SUFFIX)?;
                save_file_name(key)?;
                let meta = entry.metadata().ok().filter(fs::Metadata::is_file)?;
                Some((key.to_owned(), meta))
            })
            .collect();
        keys.sort_by(|a, b| a.0.cmp(&b.0));
        keys
    }
}

/// Writes `data` to `dir/name` through `tempfile`'s `NamedTempFile` in the same directory
/// (unique name, removed on any failure), flushed to disk, then persisted (renamed) over the
/// target, an atomic replace on NTFS, APFS and ext4: a crash leaves the old save or the new
/// one, never a truncated file.
pub fn write_atomic(dir: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    replace(dir, name, data, true)
}

/// [`write_atomic`], with the flush to disk optional. On Windows another program (often an
/// antivirus) may hold the new or the old file for a moment: retry as Chromium's
/// `ImportantFileWriter` does (`base/files/important_file_writer.cc`, 5 times, 100 ms apart).
fn replace(dir: &Path, name: &str, data: &[u8], flush: bool) -> io::Result<()> {
    let mut file = tempfile::Builder::new()
        .prefix(".roves-save-")
        .suffix(TEMP_SUFFIX)
        .tempfile_in(dir)?;
    file.write_all(data)?;
    if flush {
        file.as_file().sync_all()?;
    }
    // Closed before the rename, as Chromium does.
    let mut file = file.into_temp_path();
    let mut retries = if cfg!(windows) { 5 } else { 0 };
    loop {
        match file.persist(dir.join(name)) {
            Ok(()) => return Ok(()),
            Err(error) if retries == 0 => return Err(error.error),
            Err(error) => {
                file = error.path;
                retries -= 1;
                std::thread::sleep(Duration::from_millis(100));
            },
        }
    }
}

impl Module for Saves {
    fn call(&self, cmd: &str, call: &Call<'_>) -> Reply {
        let mutating = matches!(cmd, "write" | "delete" | "clear");
        let known = mutating || matches!(cmd, "is_available" | "list" | "read" | "most_recent");
        if !known {
            return Reply::Error(StatusCode::NOT_FOUND, "unknown command");
        }
        if mutating && !call.post() {
            return Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only");
        }
        let dir = match &self.dir {
            Ok(dir) => dir,
            // The Servo shell's "unavailable" answers.
            Err(_) => {
                return Reply::Json(match cmd {
                    "is_available" | "write" | "delete" | "clear" => Value::Bool(false),
                    "list" => Value::Array(Vec::new()),
                    _ => Value::Null,
                });
            },
        };
        let key = || {
            call.arg("key")
                .and_then(save_file_name)
                .ok_or(Reply::Error(StatusCode::BAD_REQUEST, "invalid key"))
        };
        let _one_at_a_time = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let value = match cmd {
            "is_available" => Value::Bool(true),
            "list" => Value::Array(
                Saves::keys(dir)
                    .into_iter()
                    .map(|(key, _)| Value::String(key))
                    .collect(),
            ),
            "read" => match key() {
                Ok(name) => Saves::read(dir, &name).map_or(Value::Null, |bytes| {
                    Value::String(base64::engine::general_purpose::STANDARD.encode(bytes))
                }),
                Err(reply) => return reply,
            },
            "most_recent" => Saves::keys(dir)
                .into_iter()
                .filter_map(|(key, meta)| {
                    let ms = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
                    Some((key, i64::try_from(ms.as_millis()).unwrap_or(i64::MAX)))
                })
                .max_by_key(|(_, ms)| *ms)
                .map_or(
                    Value::Null,
                    |(key, ms)| json!({ "key": key, "modifiedMs": ms }),
                ),
            "write" => match key() {
                Ok(name) => {
                    let written = write_atomic(dir, &name, call.body).is_ok();
                    if written {
                        Saves::back_up(dir, &name, call.body);
                    }
                    Value::Bool(written)
                },
                Err(reply) => return reply,
            },
            "delete" => match key() {
                Ok(name) => Value::Bool(Saves::remove(dir, &name)),
                Err(reply) => return reply,
            },
            // "clear"
            _ => Value::Bool(
                Saves::keys(dir)
                    .into_iter()
                    .map(|(key, _)| Saves::remove(dir, &format!("{key}{SAVE_SUFFIX}")))
                    .fold(true, |ok, gone| ok & gone),
            ),
        };
        Reply::Json(value)
    }
}

/// The Steamworks calls behind the `steam` module, implemented by the player over
/// `steamworks::Client` (the legacy Servo `steam:` protocol's calls, one method each).
pub trait SteamApi: Send {
    fn player_name(&self) -> String;
    fn app_id(&self) -> u32;
    /// `SetAchievement` then `StoreStats`.
    fn unlock_achievement(&self, id: &str) -> bool;
    fn is_achievement_unlocked(&self, id: &str) -> bool;
    /// `ClearAchievement` then `StoreStats`.
    fn clear_achievement(&self, id: &str) -> bool;
    fn set_stat_int(&self, name: &str, value: i32) -> bool;
    fn get_stat_int(&self, name: &str) -> i32;
    fn set_stat_float(&self, name: &str, value: f32) -> bool;
    fn get_stat_float(&self, name: &str) -> f32;
    fn store_stats(&self) -> bool;
    fn is_dlc_installed(&self, app_id: u32) -> bool;
    fn open_overlay(&self, dialog: &str);
    /// `None`: the running app's own store page.
    fn open_store(&self, app_id: Option<u32>);
    /// Dispatches pending Steam callbacks; called from the Windows player's main loop.
    #[allow(dead_code)]
    fn run_callbacks(&self);
}

/// The player's one Steamworks client, shared by its main loop (callbacks) and the `steam`
/// module (server threads). Calls are serialized; [`SteamHandle::shutdown`] drops the client
/// (the player calls it before CEF shuts down), after which every command answers
/// "unavailable".
pub struct SteamHandle(Mutex<Option<Box<dyn SteamApi>>>);

// Driven by the Windows player only (`new` with its `steam` feature); the macOS/Linux gates
// compile this file without a Steamworks client.
#[allow(dead_code)]
impl SteamHandle {
    pub fn new(api: Box<dyn SteamApi>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Some(api))))
    }

    /// Runs `f` on the client, or returns `None` after shutdown.
    pub fn with<R>(&self, f: impl FnOnce(&dyn SteamApi) -> R) -> Option<R> {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        guard.as_deref().map(f)
    }

    /// Drops the client; `true` when it was still there.
    pub fn shutdown(&self) -> bool {
        let api = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        api.is_some()
    }
}

/// Answer to a missing or malformed `steam` argument (the legacy protocol failed the fetch).
const BAD_ARGUMENT: &str = "missing or invalid argument";

/// `steam`: the legacy Servo `steam:` protocol (git 27ca0811d6d,
/// `ports/servoshell/desktop/protocols/steam.rs`): same commands, query names and JSON.
/// Commands that change state or open the overlay require `POST`.
struct Steam {
    handle: Option<Arc<SteamHandle>>,
}

impl Module for Steam {
    fn call(&self, cmd: &str, call: &Call<'_>) -> Reply {
        let mutating = matches!(
            cmd,
            "unlock_achievement"
                | "clear_achievement"
                | "set_stat_int"
                | "set_stat_float"
                | "store_stats"
                | "open_overlay"
                | "open_store"
        );
        let known = mutating
            || matches!(
                cmd,
                "is_available"
                    | "get_player_name"
                    | "get_app_id"
                    | "is_achievement_unlocked"
                    | "get_stat_int"
                    | "get_stat_float"
                    | "is_dlc_installed"
            );
        if !known {
            return Reply::Error(StatusCode::NOT_FOUND, "unknown command");
        }
        if mutating && !call.post() {
            return Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only");
        }
        let answer = self
            .handle
            .as_ref()
            .and_then(|handle| handle.with(|api| steam_command(api, cmd, call)));
        match answer {
            Some(Ok(value)) => Reply::Json(value),
            Some(Err(reason)) => Reply::Error(StatusCode::BAD_REQUEST, reason),
            // The legacy "unavailable" answers.
            None => Reply::Json(match cmd {
                "is_available"
                | "is_achievement_unlocked"
                | "is_dlc_installed"
                | "open_overlay"
                | "open_store" => Value::Bool(false),
                "get_stat_int" => Value::from(0i32),
                "get_stat_float" => Value::from(0f32),
                _ => Value::Null,
            }),
        }
    }
}

/// One `steam` command on a live client.
fn steam_command(api: &dyn SteamApi, cmd: &str, call: &Call<'_>) -> Result<Value, &'static str> {
    let text = |name: &str| call.arg(name).ok_or(BAD_ARGUMENT);
    let id = || text("achievement_id");
    let name = || text("name");
    Ok(match cmd {
        "is_available" => Value::Bool(true),
        "get_player_name" => Value::String(api.player_name()),
        "get_app_id" => Value::from(api.app_id()),
        "unlock_achievement" => Value::Bool(api.unlock_achievement(id()?)),
        "is_achievement_unlocked" => Value::Bool(api.is_achievement_unlocked(id()?)),
        "clear_achievement" => Value::Bool(api.clear_achievement(id()?)),
        "set_stat_int" => {
            let value = text("value")?.parse().map_err(|_| BAD_ARGUMENT)?;
            Value::Bool(api.set_stat_int(name()?, value))
        },
        "get_stat_int" => Value::from(api.get_stat_int(name()?)),
        "set_stat_float" => {
            let value = text("value")?.parse().map_err(|_| BAD_ARGUMENT)?;
            Value::Bool(api.set_stat_float(name()?, value))
        },
        "get_stat_float" => Value::from(api.get_stat_float(name()?)),
        "store_stats" => Value::Bool(api.store_stats()),
        "is_dlc_installed" => {
            let app = text("app_id")?.parse().map_err(|_| BAD_ARGUMENT)?;
            Value::Bool(api.is_dlc_installed(app))
        },
        "open_overlay" => {
            api.open_overlay(text("dialog")?);
            Value::Bool(true)
        },
        // "open_store": an absent or malformed `app_id` opens the running app's page (legacy).
        _ => {
            api.open_store(call.arg("app_id").and_then(|v| v.parse().ok()));
            Value::Bool(true)
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    const ORIGIN: &str = "http://127.0.0.1:49152";

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (n, v) in pairs {
            map.append(
                header::HeaderName::from_bytes(n.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        map
    }

    #[test]
    fn guard_accepts_the_game_document() {
        let ok = [("host", "127.0.0.1:49152"), ("x-roves-api", "1")];
        assert_eq!(check_request(&headers(&ok), &Method::GET, ORIGIN), Ok(()));
        let post = [
            ("host", "127.0.0.1:49152"),
            ("x-roves-api", "1"),
            ("origin", ORIGIN),
            ("sec-fetch-site", "same-origin"),
        ];
        assert_eq!(
            check_request(&headers(&post), &Method::POST, ORIGIN),
            Ok(())
        );
    }

    #[test]
    fn guard_refusals() {
        let cases: &[(&[(&str, &str)], Method)] = &[
            // DNS rebinding: a name resolving to 127.0.0.1, or localhost.
            (
                &[("host", "evil.example:49152"), ("x-roves-api", "1")],
                Method::GET,
            ),
            (
                &[("host", "localhost:49152"), ("x-roves-api", "1")],
                Method::GET,
            ),
            (
                &[("host", "127.0.0.1:49153"), ("x-roves-api", "1")],
                Method::GET,
            ),
            (&[("host", "127.0.0.1"), ("x-roves-api", "1")], Method::GET),
            (&[("x-roves-api", "1")], Method::GET),
            (
                &[
                    ("host", "127.0.0.1:49152"),
                    ("host", "127.0.0.1:49152"),
                    ("x-roves-api", "1"),
                ],
                Method::GET,
            ),
            // Missing or wrong custom header (a simple cross-origin request has none).
            (&[("host", "127.0.0.1:49152")], Method::GET),
            (
                &[("host", "127.0.0.1:49152"), ("x-roves-api", "true")],
                Method::POST,
            ),
            // Foreign or opaque origin.
            (
                &[
                    ("host", "127.0.0.1:49152"),
                    ("x-roves-api", "1"),
                    ("origin", "http://evil.example"),
                ],
                Method::POST,
            ),
            (
                &[
                    ("host", "127.0.0.1:49152"),
                    ("x-roves-api", "1"),
                    ("origin", "null"),
                ],
                Method::POST,
            ),
            (
                &[
                    ("host", "127.0.0.1:49152"),
                    ("x-roves-api", "1"),
                    ("sec-fetch-site", "cross-site"),
                ],
                Method::GET,
            ),
            // Preflight, even fully formed.
            (
                &[
                    ("host", "127.0.0.1:49152"),
                    ("x-roves-api", "1"),
                    ("origin", ORIGIN),
                ],
                Method::OPTIONS,
            ),
        ];
        for (pairs, method) in cases {
            assert!(
                check_request(&headers(pairs), method, ORIGIN).is_err(),
                "{pairs:?} {method}"
            );
        }
    }

    #[test]
    fn save_keys() {
        for good in [
            "slot-1",
            "autosave",
            "1",
            "Slot 2",
            "sav\u{e8}",
            ".hidden",
            "a.b",
            "x".repeat(200).as_str(),
        ] {
            assert_eq!(
                save_file_name(good),
                Some(format!("{good}.save")),
                "{good:?}"
            );
        }
        for bad in [
            "",
            ".",
            "..",
            "../x",
            "a/b",
            "a\\b",
            "C:x",
            "a\0b",
            "a\nb",
            "a?",
            "a*",
            "a|b",
            "a<b",
            "a\"b",
            "trail.",
            "trail ",
            "CON",
            "con.txt",
            "nul",
            "COM1",
            "lpt9.x",
            "x".repeat(201).as_str(),
        ] {
            assert_eq!(save_file_name(bad), None, "{bad:?}");
        }
        assert!(save_file_name("COM").is_some());
        assert!(save_file_name("console").is_some());
    }

    struct TempDir(PathBuf, #[allow(dead_code)] tempfile::TempDir);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = tempfile::Builder::new()
                .prefix(&format!("roves-host-api-{tag}-"))
                .tempdir()
                .unwrap();
            Self(dir.path().to_path_buf(), dir)
        }
    }

    fn call(
        module: &dyn Module,
        method: Method,
        cmd: &str,
        key: Option<&str>,
        body: &[u8],
    ) -> Reply {
        let query: Vec<(String, String)> = key
            .map(|k| vec![("key".to_owned(), k.to_owned())])
            .unwrap_or_default();
        module.call(
            cmd,
            &Call {
                method: &method,
                query: &query,
                body,
            },
        )
    }

    #[test]
    fn saves_round_trip() {
        let tmp = TempDir::new("saves");
        let dir = tmp.0.join("saves");
        // A temporary file left by an interrupted write is removed on open.
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(".roves-save-AbC123.tmp"), b"partial").unwrap();
        let saves = Saves::open(Some(dir.clone()));
        assert_eq!(saves.status().unwrap(), dir);
        assert!(!dir.join(".roves-save-AbC123.tmp").exists());
        let json = |r: Reply| match r {
            Reply::Json(v) => v,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            json(call(&saves, Method::GET, "is_available", None, b"")),
            json!(true)
        );
        assert_eq!(
            json(call(&saves, Method::GET, "list", None, b"")),
            json!([])
        );
        assert_eq!(
            json(call(&saves, Method::GET, "read", Some("b"), b"")),
            Value::Null
        );
        assert_eq!(
            json(call(&saves, Method::GET, "most_recent", None, b"")),
            Value::Null
        );
        assert_eq!(
            json(call(&saves, Method::POST, "write", Some("b"), b"{\"n\":1}")),
            json!(true)
        );
        assert_eq!(
            json(call(&saves, Method::POST, "write", Some("a"), b"\x00\xff")),
            json!(true)
        );
        // Overwrite through the temporary file: no temporary file stays behind.
        assert_eq!(
            json(call(&saves, Method::POST, "write", Some("b"), b"{\"n\":2}")),
            json!(true)
        );
        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        fs::write(dir.join("junk.txt"), b"x").unwrap();
        assert_eq!(
            json(call(&saves, Method::GET, "list", None, b"")),
            json!(["a", "b"])
        );
        assert_eq!(
            json(call(&saves, Method::GET, "read", Some("b"), b"")),
            json!(base64::engine::general_purpose::STANDARD.encode(b"{\"n\":2}"))
        );
        assert_eq!(
            json(call(&saves, Method::GET, "read", Some("a"), b"")),
            json!("AP8=")
        );
        let recent = json(call(&saves, Method::GET, "most_recent", None, b""));
        assert!(recent["modifiedMs"].as_i64().unwrap() > 0);
        // Mutations need POST; invalid keys are refused.
        assert_eq!(
            call(&saves, Method::GET, "write", Some("a"), b"x"),
            Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only")
        );
        assert_eq!(
            call(&saves, Method::POST, "write", Some("../escape"), b"x"),
            Reply::Error(StatusCode::BAD_REQUEST, "invalid key")
        );
        assert_eq!(
            call(&saves, Method::GET, "read", None, b""),
            Reply::Error(StatusCode::BAD_REQUEST, "invalid key")
        );
        assert!(!tmp.0.join("escape.save").exists());
        assert_eq!(
            json(call(&saves, Method::POST, "delete", Some("a"), b"")),
            json!(true)
        );
        assert_eq!(
            json(call(&saves, Method::POST, "delete", Some("a"), b"")),
            json!(true)
        );
        assert_eq!(
            json(call(&saves, Method::GET, "list", None, b"")),
            json!(["b"])
        );
        assert_eq!(
            json(call(&saves, Method::POST, "clear", None, b"")),
            json!(true)
        );
        assert_eq!(
            json(call(&saves, Method::GET, "list", None, b"")),
            json!([])
        );
        assert!(dir.join("junk.txt").exists());
        assert_eq!(
            call(&saves, Method::GET, "nope", None, b""),
            Reply::Error(StatusCode::NOT_FOUND, "unknown command")
        );
    }

    #[test]
    fn damaged_saves_come_back_from_the_copy() {
        let tmp = TempDir::new("backup");
        let dir = tmp.0.join("saves");
        let saves = Saves::open(Some(dir.clone()));
        let file = dir.join("slot.save");
        let copy = tmp.0.join("saves-backup").join("slot.save");
        let write = |data: &[u8]| {
            let reply = call(&saves, Method::POST, "write", Some("slot"), data);
            assert_eq!(reply, Reply::Json(json!(true)));
        };
        let read = || match call(&saves, Method::GET, "read", Some("slot"), b"") {
            Reply::Json(Value::String(s)) => {
                base64::engine::general_purpose::STANDARD.decode(s).unwrap()
            },
            Reply::Json(Value::Null) => b"<null>".to_vec(),
            other => panic!("{other:?}"),
        };
        let time = |path: &Path| fs::metadata(path).unwrap().modified().unwrap();
        let set_time = |t| {
            let f = fs::File::options().write(true).open(&file).unwrap();
            f.set_modified(t).unwrap();
        };
        let later = || UNIX_EPOCH + Duration::from_secs(4_000_000_000);

        // Damaged with its time unchanged (disk error, lost pages): the last save comes back,
        // on disk too, with its own time.
        write(b"first");
        write(b"progress");
        let written = time(&file);
        for damage in [&b"prog"[..], b"progr\0ss", b"", b"\0\0\0\0\0\0\0\0"] {
            fs::write(&file, damage).unwrap();
            set_time(written);
            assert_eq!(read(), b"progress", "{damage:?}");
            assert_eq!(fs::read(&file).unwrap(), b"progress");
            assert_eq!(time(&file), written);
        }
        // Emptied or zeroed, whatever its time.
        for damage in [&b""[..], b"\0\0\0\0"] {
            fs::write(&file, damage).unwrap();
            set_time(later());
            assert_eq!(read(), b"progress", "{damage:?}");
        }
        // Replaced by somebody (an edit, a cloud sync): the new file wins and is copied.
        fs::write(&file, b"from another computer").unwrap();
        set_time(later());
        assert_eq!(read(), b"from another computer");
        fs::write(&file, b"from").unwrap();
        set_time(later());
        assert_eq!(read(), b"from another computer");
        // A damaged or missing copy never replaces a good save, and is made again.
        write(b"progress");
        let mut bytes = fs::read(&copy).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        for bad in [&bytes[..], b"RSB1", b""] {
            fs::write(&copy, bad).unwrap();
            assert_eq!(read(), b"progress");
            assert!(fs::read(&copy).unwrap().ends_with(b"progress"));
        }
        fs::remove_file(&copy).unwrap();
        assert_eq!(read(), b"progress");
        assert!(copy.exists());
        // A save the game wrote empty stays empty.
        write(b"");
        assert_eq!(read(), b"");
        // Deleted saves stay deleted, by the game or by hand.
        write(b"progress");
        fs::remove_file(&file).unwrap();
        assert_eq!(read(), b"<null>");
        write(b"progress");
        let reply = call(&saves, Method::POST, "delete", Some("slot"), b"");
        assert_eq!(reply, Reply::Json(json!(true)));
        assert!(!file.exists() && !copy.exists());
        write(b"progress");
        let reply = call(&saves, Method::POST, "clear", None, b"");
        assert_eq!(reply, Reply::Json(json!(true)));
        assert!(!file.exists() && !copy.exists());
        assert_eq!(read(), b"<null>");
    }

    /// Another program holding the save for a moment does not make the write fail.
    #[cfg(windows)]
    #[test]
    fn write_waits_for_a_locked_save() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let tmp = TempDir::new("locked");
        write_atomic(&tmp.0, "slot.save", b"old").unwrap();
        // FILE_SHARE_READ only: no rename over it while open.
        let held = fs::File::options()
            .read(true)
            .share_mode(1)
            .open(tmp.0.join("slot.save"))
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            drop(held);
        });
        write_atomic(&tmp.0, "slot.save", b"new").unwrap();
        release.join().unwrap();
        assert_eq!(fs::read(tmp.0.join("slot.save")).unwrap(), b"new");
    }

    #[test]
    fn saves_unavailable_without_profile() {
        let saves = Saves::open(None);
        assert!(saves.status().is_err());
        for (method, cmd, expected) in [
            (Method::GET, "is_available", json!(false)),
            (Method::GET, "list", json!([])),
            (Method::GET, "read", Value::Null),
            (Method::GET, "most_recent", Value::Null),
            (Method::POST, "write", json!(false)),
            (Method::POST, "delete", json!(false)),
            (Method::POST, "clear", json!(false)),
        ] {
            assert_eq!(
                call(&saves, method, cmd, Some("k"), b"x"),
                Reply::Json(expected),
                "{cmd}"
            );
        }
    }

    #[test]
    fn core_commands() {
        let asked = Arc::new(AtomicBool::new(false));
        let flag = asked.clone();
        let core = Core {
            engine_version: "test-engine".into(),
            request_exit: Arc::new(move |_| flag.store(true, Ordering::SeqCst)),
            prepare: None,
            splash: None,
        };
        let Reply::Json(info) = call(&core, Method::GET, "system_info", None, b"") else {
            panic!("system_info");
        };
        assert_eq!(info["engine_version"], "test-engine");
        assert_eq!(info["architecture"], std::env::consts::ARCH);
        assert!(info["os_type"].is_string());
        assert_eq!(
            call(&core, Method::GET, "exit", None, b""),
            Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only")
        );
        assert!(!asked.load(Ordering::SeqCst));
        assert_eq!(
            call(&core, Method::POST, "exit", None, b""),
            Reply::Json(json!(true))
        );
        assert!(asked.load(Ordering::SeqCst));
    }

    #[test]
    fn prepare_commands() {
        let core = |prepare: Option<Arc<Prepare>>| Core {
            engine_version: "test-engine".into(),
            request_exit: Arc::new(|_| {}),
            prepare,
            splash: None,
        };
        // No preparation (other players, warm cache, or a game that does not declare it).
        for prepare in [None, Some(Arc::new(Prepare::new(false)))] {
            let core = core(prepare);
            assert_eq!(
                call(&core, Method::POST, "prepare_needed", None, b""),
                Reply::Json(json!(false))
            );
            assert_eq!(
                call(&core, Method::POST, "prepared", None, b""),
                Reply::Json(json!(true))
            );
        }
        let prepare = Arc::new(Prepare::new(true));
        let core = core(Some(prepare.clone()));
        assert_eq!(
            call(&core, Method::POST, "prepare_needed", None, b""),
            Reply::Json(json!(true))
        );
        assert_eq!(
            call(&core, Method::GET, "prepared", None, b""),
            Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only")
        );
        assert!(prepare.holding());
        assert_eq!(
            call(&core, Method::POST, "prepared", None, b""),
            Reply::Json(json!(true))
        );
        assert!(!prepare.holding());
        assert_eq!(
            call(&core, Method::POST, "prepare_needed", None, b""),
            Reply::Json(json!(false))
        );
    }

    #[test]
    fn splash_commands() {
        let core = |splash: Option<Arc<Splash>>| Core {
            engine_version: "test-engine".into(),
            request_exit: Arc::new(|_| {}),
            prepare: None,
            splash,
        };
        let ask = |core: &Core, method: Method, cmd: &str, query: &[(&str, &str)]| {
            let query: Vec<(String, String)> = query
                .iter()
                .map(|(k, v)| ((*k).into(), (*v).into()))
                .collect();
            core.call(
                cmd,
                &Call {
                    method: &method,
                    query: &query,
                    body: b"",
                },
            )
        };
        // No splash declared.
        let none = core(None);
        assert_eq!(
            ask(&none, Method::GET, "splash_state", &[]),
            Reply::Json(Value::Null)
        );
        assert_eq!(
            ask(&none, Method::POST, "splash_attached", &[]),
            Reply::Error(StatusCode::NOT_FOUND, "no splash declared")
        );
        let state = json!({ "mode": "roves", "hold": true });
        let splash = Arc::new(Splash::new(state.clone()));
        let core = core(Some(splash.clone()));
        assert_eq!(
            ask(&core, Method::GET, "splash_state", &[]),
            Reply::Json(state)
        );
        assert_eq!(
            ask(&core, Method::GET, "splash_attached", &[]),
            Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only")
        );
        assert_eq!(
            ask(&core, Method::POST, "splash_native", &[("action", "spin")]),
            Reply::Error(StatusCode::BAD_REQUEST, "action: release or show")
        );
        for (cmd, query) in [
            ("splash_attached", &[][..]),
            (
                "splash_native",
                &[("action", "show"), ("screen", "roves"), ("bar", "false")][..],
            ),
            ("splash_native", &[("action", "release")][..]),
            (
                "splash_finished",
                &[("reason", "cap"), ("elapsed_ms", "1234")][..],
            ),
            ("splash_finished", &[("reason", "<script>")][..]),
        ] {
            assert_eq!(
                ask(&core, Method::POST, cmd, query),
                Reply::Json(json!(true))
            );
        }
        assert_eq!(
            splash.drain(),
            [
                SplashEvent::Attached,
                SplashEvent::Native(NativeRequest::Show {
                    roves: true,
                    bar: false
                }),
                SplashEvent::Native(NativeRequest::Release),
                SplashEvent::Finished {
                    reason: "cap".into(),
                    elapsed_ms: 1234
                },
                SplashEvent::Finished {
                    reason: "done".into(),
                    elapsed_ms: 0
                },
            ]
        );
        assert!(splash.drain().is_empty());
        for _ in 0..100 {
            ask(&core, Method::POST, "splash_attached", &[]);
        }
        assert_eq!(splash.drain().len(), 64);
    }

    /// A recording stand-in for the player's Steamworks client.
    #[derive(Default)]
    struct FakeSteam(Arc<Mutex<Vec<String>>>);

    impl FakeSteam {
        fn log(&self, line: String) -> bool {
            self.0.lock().unwrap().push(line);
            true
        }
    }

    impl SteamApi for FakeSteam {
        fn player_name(&self) -> String {
            "player".into()
        }
        fn app_id(&self) -> u32 {
            480
        }
        fn unlock_achievement(&self, id: &str) -> bool {
            self.log(format!("unlock {id}"))
        }
        fn is_achievement_unlocked(&self, id: &str) -> bool {
            id == "ACH_DONE"
        }
        fn clear_achievement(&self, id: &str) -> bool {
            self.log(format!("clear {id}"))
        }
        fn set_stat_int(&self, name: &str, value: i32) -> bool {
            self.log(format!("int {name}={value}"))
        }
        fn get_stat_int(&self, _: &str) -> i32 {
            7
        }
        fn set_stat_float(&self, name: &str, value: f32) -> bool {
            self.log(format!("float {name}={value}"))
        }
        fn get_stat_float(&self, _: &str) -> f32 {
            1.5
        }
        fn store_stats(&self) -> bool {
            self.log("store".into())
        }
        fn is_dlc_installed(&self, app_id: u32) -> bool {
            app_id == 10
        }
        fn open_overlay(&self, dialog: &str) {
            self.log(format!("overlay {dialog}"));
        }
        fn open_store(&self, app_id: Option<u32>) {
            self.log(format!("store page {app_id:?}"));
        }
        fn run_callbacks(&self) {
            self.log("callbacks".into());
        }
    }

    fn steam_call(module: &dyn Module, method: Method, cmd: &str, query: &[(&str, &str)]) -> Reply {
        let query: Vec<(String, String)> = query
            .iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect();
        module.call(
            cmd,
            &Call {
                method: &method,
                query: &query,
                body: b"",
            },
        )
    }

    #[test]
    fn steam_commands_on_a_client() {
        let fake = FakeSteam::default();
        let calls = fake.0.clone();
        let handle = SteamHandle::new(Box::new(fake));
        let steam = Steam {
            handle: Some(handle.clone()),
        };
        let get = |cmd: &str, query: &[(&str, &str)]| steam_call(&steam, Method::GET, cmd, query);
        let post = |cmd: &str, query: &[(&str, &str)]| steam_call(&steam, Method::POST, cmd, query);
        let json = |v: Value| Reply::Json(v);
        assert_eq!(get("is_available", &[]), json(json!(true)));
        assert_eq!(get("get_player_name", &[]), json(json!("player")));
        assert_eq!(get("get_app_id", &[]), json(json!(480)));
        let ach = [("achievement_id", "ACH_DONE")];
        assert_eq!(get("is_achievement_unlocked", &ach), json(json!(true)));
        assert_eq!(get("get_stat_int", &[("name", "wins")]), json(json!(7)));
        assert_eq!(get("get_stat_float", &[("name", "t")]), json(json!(1.5)));
        assert_eq!(
            get("is_dlc_installed", &[("app_id", "10")]),
            json(json!(true))
        );
        assert_eq!(post("unlock_achievement", &ach), json(json!(true)));
        assert_eq!(post("clear_achievement", &ach), json(json!(true)));
        let int = [("name", "wins"), ("value", "-3")];
        assert_eq!(post("set_stat_int", &int), json(json!(true)));
        let float = [("name", "t"), ("value", "2.25")];
        assert_eq!(post("set_stat_float", &float), json(json!(true)));
        assert_eq!(post("store_stats", &[]), json(json!(true)));
        assert_eq!(
            post("open_overlay", &[("dialog", "achievements")]),
            json(json!(true))
        );
        assert_eq!(post("open_store", &[]), json(json!(true)));
        assert_eq!(post("open_store", &[("app_id", "20")]), json(json!(true)));
        assert_eq!(handle.with(|api| api.run_callbacks()), Some(()));
        assert_eq!(
            *calls.lock().unwrap(),
            [
                "unlock ACH_DONE",
                "clear ACH_DONE",
                "int wins=-3",
                "float t=2.25",
                "store",
                "overlay achievements",
                "store page None",
                "store page Some(20)",
                "callbacks",
            ]
        );
        // Mutations need POST; missing or malformed arguments are refused before Steamworks.
        assert_eq!(
            get("unlock_achievement", &ach),
            Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only")
        );
        for (cmd, query) in [
            ("unlock_achievement", &[][..]),
            ("set_stat_int", &[("name", "wins"), ("value", "1.5")][..]),
            ("set_stat_float", &[("value", "1")][..]),
            ("open_overlay", &[][..]),
        ] {
            assert_eq!(
                post(cmd, query),
                Reply::Error(StatusCode::BAD_REQUEST, BAD_ARGUMENT),
                "{cmd}"
            );
        }
        assert_eq!(
            get("is_dlc_installed", &[("app_id", "x")]),
            Reply::Error(StatusCode::BAD_REQUEST, BAD_ARGUMENT)
        );
        assert_eq!(
            get("nope", &[]),
            Reply::Error(StatusCode::NOT_FOUND, "unknown command")
        );
        assert_eq!(calls.lock().unwrap().len(), 9);
        // After the player's shutdown: the "unavailable" answers, nothing reaches the client.
        assert!(handle.shutdown());
        assert!(!handle.shutdown());
        assert_eq!(get("is_available", &[]), json(json!(false)));
        assert_eq!(handle.with(|api| api.run_callbacks()), None);
    }

    #[test]
    fn steam_unavailable_answers() {
        let steam = Steam { handle: None };
        for (method, cmd, expected) in [
            (Method::GET, "is_available", json!(false)),
            (Method::GET, "get_player_name", Value::Null),
            (Method::GET, "get_app_id", Value::Null),
            (Method::GET, "is_achievement_unlocked", json!(false)),
            (Method::GET, "get_stat_int", json!(0)),
            (Method::GET, "get_stat_float", json!(0.0)),
            (Method::GET, "is_dlc_installed", json!(false)),
            (Method::POST, "unlock_achievement", Value::Null),
            (Method::POST, "clear_achievement", Value::Null),
            (Method::POST, "set_stat_int", Value::Null),
            (Method::POST, "set_stat_float", Value::Null),
            (Method::POST, "store_stats", Value::Null),
            (Method::POST, "open_overlay", json!(false)),
            (Method::POST, "open_store", json!(false)),
        ] {
            assert_eq!(
                steam_call(&steam, method, cmd, &[]),
                Reply::Json(expected),
                "{cmd}"
            );
        }
        assert_eq!(
            steam_call(&steam, Method::GET, "store_stats", &[]),
            Reply::Error(StatusCode::METHOD_NOT_ALLOWED, "POST only")
        );
        assert_eq!(Value::from(0f32).to_string(), "0.0");
    }

    #[test]
    fn routes_over_http() {
        use tower::ServiceExt as _;
        let tmp = TempDir::new("routes");
        let exits = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let counter = exits.clone();
        let (api, status) = HostApi::new(HostConfig {
            saves_dir: Some(tmp.0.join("saves")),
            engine_version: "test-engine".into(),
            request_exit: Arc::new(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
            }),
            steam: None,
            mods: None,
            prepare: None,
            splash: None,
        });
        assert!(status.is_ok());
        let router = api.router(ORIGIN);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let send = |method: Method, uri: &str, pairs: &[(&str, &str)], body: &'static [u8]| {
            let mut req = axum::http::Request::builder().method(method).uri(uri);
            for (n, v) in pairs {
                req = req.header(*n, *v);
            }
            let req = req.body(Body::from(body)).unwrap();
            runtime.block_on(async {
                let response = router.clone().oneshot(req).await.unwrap();
                let (parts, body) = response.into_parts();
                let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
                (parts, String::from_utf8(bytes.to_vec()).unwrap())
            })
        };
        let ok: &[(&str, &str)] = &[("host", "127.0.0.1:49152"), ("x-roves-api", "1")];
        let (parts, body) = send(
            Method::POST,
            "/__roves/saves/write?key=slot%201",
            ok,
            b"hello",
        );
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(body, "true");
        assert_eq!(parts.headers["cache-control"], "no-store");
        assert_eq!(parts.headers["content-type"], "application/json");
        assert!(tmp.0.join("saves").join("slot 1.save").is_file());
        let (parts, body) = send(Method::GET, "/__roves/saves/read?key=slot%201", ok, b"");
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(body, "\"aGVsbG8=\"");
        let (_, body) = send(Method::GET, "/__roves/saves/list", ok, b"");
        assert_eq!(body, "[\"slot 1\"]");
        let (parts, _) = send(Method::GET, "/__roves/core/system_info", ok, b"");
        assert_eq!(parts.status, StatusCode::OK);
        // Refusals: no CORS header ever, no-store everywhere.
        for (method, pairs) in [
            (
                Method::GET,
                &[("host", "evil.example:49152"), ("x-roves-api", "1")][..],
            ),
            (Method::GET, &[("host", "127.0.0.1:49152")][..]),
            (
                Method::OPTIONS,
                &[
                    ("host", "127.0.0.1:49152"),
                    ("origin", "http://evil.example"),
                    ("access-control-request-method", "POST"),
                    ("access-control-request-headers", "x-roves-api"),
                ][..],
            ),
        ] {
            let (parts, _) = send(method.clone(), "/__roves/saves/list", pairs, b"");
            assert_eq!(parts.status, StatusCode::FORBIDDEN, "{method} {pairs:?}");
            assert_eq!(parts.headers["cache-control"], "no-store");
            assert!(
                !parts
                    .headers
                    .keys()
                    .any(|n| n.as_str().starts_with("access-control-")),
                "{method}"
            );
        }
        let (parts, _) = send(Method::GET, "/__roves/steam/x", ok, b"");
        assert_eq!(parts.status, StatusCode::NOT_FOUND);
        let (parts, body) = send(Method::GET, "/__roves/steam/is_available", ok, b"");
        assert_eq!((parts.status, body.as_str()), (StatusCode::OK, "false"));
        let (parts, _) = send(Method::GET, "/__roves/nope/x", ok, b"");
        assert_eq!(parts.status, StatusCode::NOT_FOUND);
        let (parts, _) = send(Method::GET, "/__roves/saves/a/b", ok, b"");
        assert_eq!(parts.status, StatusCode::NOT_FOUND);
        let (parts, _) = send(Method::PUT, "/__roves/saves/list", ok, b"");
        assert_eq!(parts.status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(exits.load(Ordering::SeqCst), 0);
        let (parts, body) = send(Method::POST, "/__roves/core/exit", ok, b"");
        assert_eq!((parts.status, body.as_str()), (StatusCode::OK, "true"));
        assert_eq!(exits.load(Ordering::SeqCst), 1);
    }
}
