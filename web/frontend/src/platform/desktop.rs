//! Owns the native implementation of [`crate::platform`], for the wry webview: `WebView2` on
//! Windows, `WebKitGTK` on Linux.
//!
//! Two things have no browser equivalent and are decided here.
//!
//! **There is no served origin.** The web SPA is delivered by the API it talks to, so
//! `location.origin` is the answer; a desktop binary is delivered by nobody and has to be told.
//! [`server_origin`] holds what the reader entered at first run, and an empty answer is what
//! makes [`crate::views::connect`] render instead of the router.
//!
//! **The document root is not reachable from Rust.** Dioxus can address the elements it renders
//! and nothing above them, and the one API that could reach `<html>` is `eval`, which this crate
//! bans (see `mod.rs`). Appearance attributes are therefore held in [`ROOT_ATTRIBUTES`] and
//! rendered onto the app's own root element by `crate::app::App`; the stylesheet already selects
//! on bare `[data-theme]`/`[data-accent]` attributes instead of `:root[…]`, so they cascade
//! from there unchanged.
//!
//! What the settings file holds is the server URL and the appearance preferences, and nothing
//! else. **The access token is not in it, and must not be**: it lives in memory for exactly as
//! long as the process does, which is the property the web build's CSP rules exist to protect.
//! Having a filesystem is not a reason to weaken it.
//!
//! The refresh credential *is* kept between runs, but never as a file: it goes to the OS
//! credential store through [`credential_get`] and friends, which is the one place on a desktop
//! that offers what the browser's cookie jar offers on the other side; encryption at rest under
//! the user's login, and access scoped to their account, not to anything that can read
//! their config directory. See `crate::api::session_store` for what is written there.

use dioxus::prelude::*;
use futures_util::StreamExt as _;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

/// Name of the settings document inside the platform's config directory.
const SETTINGS_FILE_NAME: &str = "settings.json";

/// The key [`server_origin`] is stored under. Namespaced like the appearance keys so one file
/// holds both.
const SERVER_ORIGIN_KEY: &str = "tv-server-origin";

/// Whether a push raises an OS notification. Absent means on.
const DESKTOP_NOTIFICATIONS_KEY: &str = "tv-desktop-notifications";

/// Whether closing the window leaves the app running in the tray. Absent means off.
const CLOSE_TO_TRAY_KEY: &str = "tv-close-to-tray";

// ---------------------------------------------------------------------------------------------
// Settings file
// ---------------------------------------------------------------------------------------------

/// The parsed settings document, and where it came from.
///
/// `path` is `None` when the platform exposes no config directory. Every read then answers
/// `None` and every write is dropped, which is the same contract the web side has under blocked
/// storage: the caller's default is a correct answer.
struct Settings {
    path: Option<PathBuf>,
    values: BTreeMap<String, String>,
    /// The document exists but could not be read or parsed, and nothing has replaced it since:
    /// a key missing from `values` may still be in it.
    unreadable: bool,
}

/// The one place this app's directories are named. Everything below derives from it, because
/// several things have to agree on where they are: the settings document, the single-instance
/// lock in [`super::instance`], and the log this build writes.
fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("dev", "", "TankoVault")
}

/// This app's config directory, or `None` where the platform exposes none.
///
/// Holds the settings document and the single-instance lock. Not the log: see [`log_dir`].
pub(super) fn config_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.config_dir().to_path_buf())
}

/// Where the rolling log and any crash reports go, or `None` where the platform exposes no local
/// data directory.
///
/// The *local* data directory, deliberately, instead of sitting beside `settings.json`: on a
/// domain-joined Windows machine the config directory is the roaming profile, copied over the
/// network at every sign-in and sign-out. A log is the last thing that should be carried across
/// a network, and a crash report is worth nothing on a second machine anyway.
pub(crate) fn log_dir() -> Option<PathBuf> {
    project_dirs().map(|dirs| dirs.data_local_dir().join("logs"))
}

fn settings() -> &'static RwLock<Settings> {
    static SETTINGS: OnceLock<RwLock<Settings>> = OnceLock::new();
    SETTINGS.get_or_init(|| RwLock::new(Settings::load()))
}

impl Settings {
    /// Reads the settings document once, tolerating every way it can be absent or unreadable.
    fn load() -> Self {
        let path = config_dir().map(|dir| dir.join(SETTINGS_FILE_NAME));
        let mut unreadable = false;
        let values = match path.as_ref().map(std::fs::read_to_string) {
            Some(Ok(text)) => match serde_json::from_str::<BTreeMap<String, String>>(&text) {
                Ok(values) => values,
                // A first run reads as defaults and a *corrupt* document reads as defaults too,
                // and from the reader's chair the two are one symptom: the app forgot its server.
                Err(error) => {
                    tracing::warn!(
                        ?path,
                        %error,
                        "settings document is unreadable; starting from defaults"
                    );
                    unreadable = true;
                    BTreeMap::new()
                }
            },
            Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!(?path, %error, "settings document could not be read");
                unreadable = true;
                BTreeMap::new()
            }
            _ => BTreeMap::new(),
        };
        Self {
            path,
            values,
            unreadable,
        }
    }

    /// `key`'s value, or `Err` when it may sit in a document that could not be read.
    fn read(&self, key: &str) -> Result<Option<String>, ()> {
        match self.values.get(key) {
            Some(value) => Ok(Some(value.clone())),
            None if self.unreadable => Err(()),
            None => Ok(None),
        }
    }

    /// Writes the document out through a temporary file and a rename.
    ///
    /// Not a plain truncate-and-write: a crash or a full disk partway through that leaves a
    /// half-written JSON document, which the next start silently discards; taking the reader's
    /// configured server with it and dropping them back on the first-run screen.
    fn flush(&mut self) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        let Some(dir) = path.parent() else {
            return;
        };
        if let Err(error) = std::fs::create_dir_all(dir) {
            tracing::warn!(
                ?dir,
                %error,
                "settings cannot be persisted: the config directory is unwritable"
            );
            return;
        }
        let Ok(text) = serde_json::to_string_pretty(&self.values) else {
            return;
        };
        let staged = path.with_extension("json.tmp");
        let written = std::fs::write(&staged, text).and_then(|()| std::fs::rename(&staged, path));
        match written {
            Ok(()) => self.unreadable = false,
            Err(error) => tracing::warn!(?path, %error, "settings could not be written"),
        }
    }
}

/// Where the settings document lives, shown on the connection screen so an operator can find
/// (or delete) the one *file* this app writes outside its install directory. The other thing it
/// writes is the refresh credential, which is not a file and is not here; it is an entry in the
/// OS credential store, and signing out removes it (see [`credential_delete`]).
pub(crate) fn settings_path() -> Option<PathBuf> {
    settings().read().ok()?.path.clone()
}

pub(crate) const REFRESH_CREDENTIAL_OUTLIVES_CLEAR: bool = false;

pub(crate) fn store_get(key: &str) -> Option<String> {
    settings().read().ok()?.values.get(key).cloned()
}

/// `key`'s value, or `Err` when the settings cannot be read: an unreadable document must not pass
/// for one without the key.
pub(crate) fn store_read(key: &str) -> Result<Option<String>, ()> {
    settings().read().map_err(|_| ())?.read(key)
}

pub(crate) fn store_set(key: &str, value: &str) {
    let Ok(mut settings) = settings().write() else {
        return;
    };
    settings.values.insert(key.to_owned(), value.to_owned());
    settings.flush();
}

pub(crate) fn store_remove(key: &str) {
    let Ok(mut settings) = settings().write() else {
        return;
    };
    settings.values.remove(key);
    settings.flush();
}

// ---------------------------------------------------------------------------------------------
// OS credential store
// ---------------------------------------------------------------------------------------------

/// The service name every entry is filed under: what the reader sees next to the secret in the
/// Windows Credential Manager or Seahorse, and what they delete to sign the app out from outside
/// it.
// Deliberately a literal and **not** `build_info::PRODUCT_NAME`: this is the key credentials
// were stored under, not a label. Renaming the product must not move it, or every reader signs
// in again and their old entry is orphaned in the keyring with nothing to clean it up.
const KEYRING_SERVICE: &str = "TankoVault";

/// One unit of work for the credential thread. `Get` carries its own reply channel because the
/// caller has to wait for the answer; the other two are fire-and-forget.
enum CredentialRequest {
    Get(String, std::sync::mpsc::Sender<Option<String>>),
    Set(String, String),
    Delete(String),
}

/// The one thread every credential-store call is funnelled through. **Do not inline these calls
/// at the call site.** Two separate things depend on this indirection.
///
/// **On Linux it is what stops the process aborting.** The Secret Service backend is
/// `secret-service`'s blocking API, which is `zbus::blocking`, which is
/// `tokio::runtime::Runtime::block_on`, because `notify-rust`'s `z-with-tokio` turns on zbus's
/// `tokio` feature for the whole graph. `block_on` panics when the calling thread is already
/// inside a runtime ("Cannot start a runtime from within a runtime"), and [`credential_set`] is
/// called from `reqwest`'s response path, which *is* a runtime worker. This crate builds with
/// `panic = "abort"`, so that panic is not an error anyone sees: it is the app disappearing
/// while the reader signs in. A plain OS thread carries no runtime context, so the call is legal
/// here and nowhere else.
///
/// **And it is the ordering guarantee.** One FIFO, not a thread per call: two independently
/// spawned threads could land a stale write *after* a sign-out's delete and leave a revoked
/// credential on disk. Reads go through it for the same reason, not around it.
fn credentials() -> &'static std::sync::mpsc::Sender<CredentialRequest> {
    static REQUESTS: OnceLock<std::sync::mpsc::Sender<CredentialRequest>> = OnceLock::new();
    REQUESTS.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<CredentialRequest>();
        std::thread::spawn(move || {
            while let Ok(request) = rx.recv() {
                match request {
                    CredentialRequest::Get(account, reply) => {
                        let secret = entry(&account).and_then(|e| e.get_password().ok());
                        let _ = reply.send(secret);
                    }
                    // Both are logged because a store that refuses writes is invisible until the
                    // *next* start, where it shows up as an unexplained sign-out, and the
                    // credential itself is never logged, only whether the store took it.
                    CredentialRequest::Set(account, secret) => {
                        if let Some(entry) = entry(&account) {
                            if let Err(error) = entry.set_password(&secret) {
                                tracing::warn!(
                                    account,
                                    %error,
                                    "the OS credential store refused a write; this session will                                      not survive a restart"
                                );
                            }
                        }
                    }
                    CredentialRequest::Delete(account) => {
                        if let Some(entry) = entry(&account) {
                            if let Err(error) = entry.delete_credential() {
                                tracing::warn!(
                                    account,
                                    %error,
                                    "the OS credential store refused a delete"
                                );
                            }
                        }
                    }
                }
            }
        });
        tx
    })
}

/// An entry handle, or `None` when the platform has no usable credential store: a headless
/// Linux session with no Secret Service provider is the ordinary case. Absent is a valid answer
/// here for the same reason it is for the settings file: the caller's fallback is "signed out",
/// not an error to interrupt the reader with.
fn entry(account: &str) -> Option<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, account).ok()
}

/// The secret stored under `account`, or `None` if there is none or the store is unavailable.
///
/// Blocks until the credential thread answers. Callers are boot-time only, by design: see
/// [`credentials`].
pub(crate) fn credential_get(account: &str) -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    credentials()
        .send(CredentialRequest::Get(account.to_owned(), tx))
        .ok()?;
    rx.recv().ok().flatten()
}

/// Stores `secret` under `account`, replacing whatever was there. Queued; a refusal is silent.
pub(crate) fn credential_set(account: &str, secret: &str) {
    let _ = credentials().send(CredentialRequest::Set(
        account.to_owned(),
        secret.to_owned(),
    ));
}

/// Forgets `account` entirely. Queued behind any pending write for that account, which is what
/// makes a sign-out final instead of a race.
pub(crate) fn credential_delete(account: &str) {
    let _ = credentials().send(CredentialRequest::Delete(account.to_owned()));
}

// ---------------------------------------------------------------------------------------------
// Server origin
// ---------------------------------------------------------------------------------------------

/// The server the reader connected to, or `None` before first run.
pub(crate) fn server_origin() -> Option<String> {
    store_get(SERVER_ORIGIN_KEY).filter(|origin| !origin.is_empty())
}

/// Remembers `origin` as the server to talk to. `None` forgets it, which returns the app to the
/// first-run screen on the next start.
pub(crate) fn set_server_origin(origin: Option<&str>) {
    match origin {
        Some(origin) => store_set(SERVER_ORIGIN_KEY, origin.trim_end_matches('/')),
        None => store_remove(SERVER_ORIGIN_KEY),
    }
}

pub(crate) fn origin() -> String {
    server_origin().unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------------------------

/// The OS window, or `None` outside the Dioxus runtime.
///
/// `try_consume_context`, never `dioxus::desktop::window()`: that one panics when there is no
/// desktop context, and a panic aborts the process (`panic = "abort"`); over a title bar button.
pub(crate) fn window() -> Option<dioxus::desktop::DesktopContext> {
    try_consume_context::<dioxus::desktop::DesktopContext>()
}

/// The inner size the window opens at, before [`fit_window_to_display`] replaces it.
///
/// Declared here, not left at `main`'s `WindowBuilder` because the fit below is defined
/// against it: this is a placeholder, and the contract is that no screen is ever *laid out* at it.
pub(crate) const STARTUP_INNER_SIZE: (f64, f64) = (1280.0, 860.0);

/// Of the monitor's **work area**, in both directions.
///
/// Breathing room and nothing else: the taskbar, dock or panel is subtracted by [`work_area`]
/// before this applies, so the window does not have to be shrunk on the chance that something is
/// parked along an edge. A window that still leaves a visible frame of desktop on each side reads
/// as a window instead of a botched maximise.
const PREFERRED_FRACTION: f64 = 0.9;

/// What the window carries besides the content column, and what the ceiling below is built from.
///
/// These mirror `--rail-w` and `--gutter` in `input.css` and the widest `--measure` any route
/// asks for in `crate::components::shell`. Nothing compiles a Rust constant against a stylesheet,
/// so `xtask repo-lint`'s `window-ceiling-matches-the-layout` reconciles them.
const RAIL_WIDTH: f64 = 280.0;
/// Padding either side of the content band. The `:root` value: the narrow-viewport override is
/// far below any width this ceiling is about.
const CONTENT_GUTTER: f64 = 40.0;
/// `.ik-desktop-body` scrolls instead of the window, and its scrollbar takes layout width.
const SCROLLBAR_WIDTH: f64 = 15.0;
/// The widest measured content column any route asks for.
const WIDEST_MEASURE: f64 = 1760.0;

/// The widest window the layout can still fill.
///
/// Past this, a wider window buys margin, not covers: every band inside `.ik-main` is
/// capped at `--measure`, so the extra pixels land in the gutters either side of a column that
/// has stopped growing. It also stops a window spanning an ultrawide, where that capped column
/// would sit in a narrow strip down the middle of a very wide frame.
///
/// A sum instead of a number: `1760` is the cap on the *content column*, and the window also
/// carries the rail, both gutters and the body's scrollbar. A 1760px window would leave Discover
/// a 1063px results column: five covers across, where the same layout fits seven once the window
/// is wide enough to reach the cap. A
/// ceiling stated in the units of the thing it bounds cannot drift from it that way.
fn widest_useful_window() -> f64 {
    RAIL_WIDTH + 2.0 * CONTENT_GUTTER + SCROLLBAR_WIDTH + WIDEST_MEASURE
}

/// Longest [`fit_window_to_display`] waits for the window to report its new size before letting
/// the app render anyway. A backstop, not a delay: the ordinary case resolves in a frame or two.
const FIT_TIMEOUT_MS: u32 = 600;
/// Gap between size checks while waiting.
const FIT_POLL_MS: u32 = 16;

/// A monitor's usable rectangle, in logical pixels and absolute (virtual-screen) coordinates.
///
/// Absolute because the window is centred in it: a taskbar along the bottom moves the usable
/// area's *edge*, and a window centred on the monitor instead would sit low in what is left of
/// it, or under the taskbar.
#[derive(Clone, Copy)]
struct WorkArea {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl WorkArea {
    /// Rejects a monitor that reports nothing usable (a display disconnected mid-query, a
    /// compositor still starting up), so the caller falls back instead of sizing to nothing.
    fn usable(self) -> Option<Self> {
        (self.width > 0.0 && self.height > 0.0).then_some(self)
    }
}

/// What the system leaves after its own furniture: the Windows taskbar, a GNOME panel, a dock.
///
/// `tao` reports the whole monitor and nothing else (`MonitorHandle` offers `size`, `position`
/// and `scale_factor`), so this asks the platform directly. Both implementations identify the
/// monitor by the rectangle `tao` already reports instead of by a handle borrowed across crates,
/// and both calls are safe: this crate `forbid`s unsafe, which is why `winsafe` is a dependency
/// and `windows` is not.
///
/// `None` means the platform would not say, and the caller falls back to the whole monitor. That
/// is a worse answer, not a wrong one.
#[cfg(windows)]
fn work_area(monitor: &dioxus::desktop::tao::monitor::MonitorHandle) -> Option<WorkArea> {
    let position = monitor.position();
    let size = monitor.size();
    let bounds = winsafe::RECT {
        left: position.x,
        top: position.y,
        right: position.x.checked_add(i32::try_from(size.width).ok()?)?,
        bottom: position.y.checked_add(i32::try_from(size.height).ok()?)?,
    };
    let info = winsafe::HMONITOR::MonitorFromRect(bounds, winsafe::co::MONITOR::DEFAULTTONEAREST)
        .GetMonitorInfo()
        .ok()?;
    // `rcWork` is in physical pixels on the virtual screen; this module works in logical ones.
    let scale = monitor.scale_factor();
    WorkArea {
        x: f64::from(info.rcWork.left) / scale,
        y: f64::from(info.rcWork.top) / scale,
        width: f64::from(info.rcWork.right - info.rcWork.left) / scale,
        height: f64::from(info.rcWork.bottom - info.rcWork.top) / scale,
    }
    .usable()
}

/// See the Windows twin above. GDK already answers in application pixels (the logical ones this
/// module works in), so unlike `rcWork` there is no scale factor to divide out.
#[cfg(all(unix, not(target_vendor = "apple")))]
fn work_area(monitor: &dioxus::desktop::tao::monitor::MonitorHandle) -> Option<WorkArea> {
    use dioxus::desktop::tao::platform::unix::MonitorHandleExtUnix as _;
    use gdk::prelude::MonitorExt as _;

    let area = monitor.gdk_monitor().workarea();
    WorkArea {
        x: f64::from(area.x()),
        y: f64::from(area.y()),
        width: f64::from(area.width()),
        height: f64::from(area.height()),
    }
    .usable()
}

/// macOS is not shipped (the release workflow builds Windows and Linux), so this exists to keep
/// the module compiling on a developer's Mac, not to serve anyone.
#[cfg(not(any(windows, all(unix, not(target_vendor = "apple")))))]
fn work_area(_monitor: &dioxus::desktop::tao::monitor::MonitorHandle) -> Option<WorkArea> {
    None
}

/// The inner size to open at within `available` logical pixels of usable area, or `None` when
/// nothing usable was reported.
///
/// Proportional, not fixed, in both directions. A fixed default is either cramped on a
/// large display or taller than the screen on a laptop, and this app's densest screen (the
/// watchlist) reveals two more columns at 1500px, so the space is worth taking when it exists.
///
/// Only the width is capped, by [`widest_useful_window`]. Height is not: nothing in the layout
/// caps a page's height, so a taller window is always more rows, and the display is the only
/// limit worth having. A flat 1120px cap would cost a 1440p display 60px of covers and a 4K
/// one 650px.
fn fitted_inner_size(available: (f64, f64)) -> Option<(f64, f64)> {
    let (width, height) = available;
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    Some((
        (width * PREFERRED_FRACTION).min(widest_useful_window()),
        height * PREFERRED_FRACTION,
    ))
}

/// Sizes the window to the display it opened on, centres it, and resolves once the window reports
/// the new size.
///
/// `WindowBuilder` has to pick a size before there is an event loop, so it cannot know which
/// monitor the window will land on: [`STARTUP_INNER_SIZE`] is that placeholder, and this runs
/// once from the first render, when the monitor is knowable.
///
/// **Awaiting it is load-bearing, not tidiness.** `app::AppRoot` holds the UI back until this
/// resolves, because a screen that mounts while the window is still the placeholder measures
/// the placeholder's geometry, and [`crate::components::use_grid_fit`] turns exactly that
/// measurement into a page size. Discover would fetch a 1280px window's worth of covers, the
/// resize would widen the grid under them, and the correction would never land: every page laid
/// out short, leaving a ragged row and a band of dead space at each page boundary.
///
/// `window` is passed in, not read here because this runs from a spawned task; the caller
/// takes the context during its own render, where it is reliably reachable.
pub(crate) async fn fit_window_to_display(window: Option<dioxus::desktop::DesktopContext>) {
    let Some(window) = window else {
        return;
    };
    let Some(monitor) = window.current_monitor() else {
        return;
    };

    let scale = monitor.scale_factor();
    let area = work_area(&monitor).unwrap_or_else(|| {
        let position = monitor.position().to_logical::<f64>(scale);
        let size = monitor.size().to_logical::<f64>(scale);
        WorkArea {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        }
    });
    let Some((width, height)) = fitted_inner_size((area.width, area.height)) else {
        return;
    };

    window.set_inner_size(dioxus::desktop::LogicalSize::new(width, height));
    // Centred as well: resizing moves the bottom-right corner only, so a window the OS placed
    // for the old size ends up off-centre; and, when it grew, possibly off-screen. Centred in
    // the *work area*, so a taskbar along one edge shifts the window off it instead of under it.
    window.set_outer_position(dioxus::desktop::LogicalPosition::new(
        area.x + (area.width - width) / 2.0,
        area.y + (area.height - height) / 2.0,
    ));

    for _ in 0..FIT_TIMEOUT_MS.div_ceil(FIT_POLL_MS) {
        let now = window.inner_size().to_logical::<f64>(window.scale_factor());
        // A pixel of slack: the OS answers in physical pixels, so a fractional scale factor
        // rarely round-trips to the exact logical size that was asked for.
        if (now.width - width).abs() <= 1.0 && (now.height - height).abs() <= 1.0 {
            return;
        }
        sleep_ms(FIT_POLL_MS).await;
    }
}

// ---------------------------------------------------------------------------------------------
// OS notifications
// ---------------------------------------------------------------------------------------------

/// Whether a push should raise an OS notification. Defaults to on: the app exists to tell you a
/// chapter landed, and a reader who does not want that has a switch (below), not a
/// default that hides it.
pub(crate) fn notifications_enabled() -> bool {
    store_get(DESKTOP_NOTIFICATIONS_KEY).is_none_or(|stored| stored != "0")
}

pub(crate) fn set_notifications_enabled(enabled: bool) {
    if enabled {
        store_remove(DESKTOP_NOTIFICATIONS_KEY);
    } else {
        store_set(DESKTOP_NOTIFICATIONS_KEY, "0");
    }
}

/// Raises an OS notification and returns without waiting for it.
///
/// Best-effort and silent on failure; the in-app badge is updated either way and is the source
/// of truth. See [`raise`] for what that costs and [`notify_now`] for the one caller that
/// cannot afford it.
pub(crate) fn notify(summary: &str, body: &str) {
    let _ = raise(summary, body);
}

/// Raises an OS notification and waits for it to have been handed over.
///
/// For the one caller that is about to end the process: `update::install`'s hand-off replaces
/// this app with an installer, and a notification still queued on a detached thread when
/// `exit` is called is never delivered, which is exactly the moment the reader most needs
/// telling, because the window they just opened is about to vanish for a minute.
///
/// Safe to block here and nowhere else: it runs from `main` before the event loop exists, so
/// there is no frame to stall and (the reason it is still a thread) no async runtime for
/// `notify-rust`'s blocking D-Bus call to panic inside of on Linux.
pub(crate) fn notify_now(summary: &str, body: &str) {
    let _ = raise(summary, body).join();
}

/// The notification itself, on its own thread.
///
/// `notify-rust` talks D-Bus on Linux and `WinRT` on Windows, and neither is something to block
/// a UI frame on. Best-effort and silent on failure, which is the same contract the rest of this
/// module has: a desktop with no notification daemon, a Windows install that has muted the app,
/// or a focus-assist session are all "the reader did not want this", not something to interrupt
/// them about.
fn raise(summary: &str, body: &str) -> std::thread::JoinHandle<()> {
    let (summary, body) = (summary.to_owned(), body.to_owned());
    std::thread::spawn(move || {
        let mut notification = notify_rust::Notification::new();
        notification
            .summary(&summary)
            .body(&body)
            // The name a desktop environment shows and keys its own per-app settings off.
            .appname(NOTIFICATION_APP_NAME);
        identify(&mut notification);
        if let Err(error) = notification.show() {
            tracing::debug!(%error, "the OS declined a notification");
        }
    })
}

/// The name these notifications go out under.
///
/// The compiled default, not the operator's configured name, and deliberately: it is written
/// into `HKCU\Software\Classes\AppUserModelId\<id>` as `DisplayName` by `register_app_id`
/// and into the `.desktop` entry on Linux, both of which the OS reads long after this process
/// is gone. A name that followed a server it may not have reached yet would rewrite the
/// registration on every launch and disagree with whatever the reader last silenced.
const NOTIFICATION_APP_NAME: &str = crate::build_info::PRODUCT_NAME;

/// The identity the OS files them under. The bundle identifier, which is also the `.desktop`
/// entry's basename and (on Windows) the `AppUserModelID` registered by [`identify`].
const NOTIFICATION_APP_ID: &str = "dev.tankovault.frontend";

/// Tells the OS *whose* notification this is.
///
/// **Not cosmetic on either platform.** An unidentified toast is not a `TankoVault` toast that
/// looks plain: it is one Windows files under whichever application it thinks raised it, which
/// decides the name and icon on screen, whether it lands in the notification centre, and whether
/// the reader can turn it off in Settings → System → Notifications. The in-app switch is a
/// courtesy; the OS's own switch is the one a reader expects to find, and it does not exist for
/// an app the OS has never heard of.
#[cfg(windows)]
fn identify(notification: &mut notify_rust::Notification) {
    register_app_id();
    notification.app_id(NOTIFICATION_APP_ID);
}

/// Registers the `AppUserModelID` these toasts claim, once per process.
///
/// **A toast whose `AppUserModelID` is not registered is silently dropped**, so this is a
/// precondition of [`identify`] instead of a nicety alongside it. `notify-rust`'s default is
/// `PowerShell`'s own id, which does appear, attributed to Windows `PowerShell`, with its icon
/// and its entry in the notification settings.
///
/// `HKCU\Software\Classes\AppUserModelId\<id>` is the documented registration for an app that is
/// not packaged and has no shell shortcut carrying the property, which this one cannot create,
/// since a `.lnk` is a COM object and this crate forbids unsafe.
#[cfg(windows)]
fn register_app_id() {
    static REGISTERED: OnceLock<()> = OnceLock::new();
    REGISTERED.get_or_init(|| {
        let Ok(key) = windows_registry::CURRENT_USER.create(format!(
            r"Software\Classes\AppUserModelId\{NOTIFICATION_APP_ID}"
        )) else {
            return;
        };
        let _ = key.set_string("DisplayName", NOTIFICATION_APP_NAME);
        if let Some(icon) = notification_icon() {
            let _ = key.set_string("IconUri", icon.to_string_lossy().as_ref());
        }
    });
}

/// Hands the notification daemon our `.desktop` entry, which is where it reads the application's
/// name and icon from. The autostart entry above writes one under the same basename, and the
/// `.deb` and `AppImage` both install one.
#[cfg(all(unix, not(target_vendor = "apple")))]
fn identify(notification: &mut notify_rust::Notification) {
    notification.hint(notify_rust::Hint::DesktopEntry(
        NOTIFICATION_APP_ID.to_owned(),
    ));
}

/// No third desktop platform is shipped; the notification still goes out, unadorned.
#[cfg(not(any(windows, all(unix, not(target_vendor = "apple")))))]
fn identify(_notification: &mut notify_rust::Notification) {}

/// The brand mark on disk, for the one consumer that needs a *file*: Windows' notification
/// registration takes a path, not bytes.
///
/// Written beside the settings document, not looked for next to the executable, because
/// the four ways this app is installed put the executable in four different places and a
/// portable copy has no stable one at all. Written once and reused; a failure simply leaves the
/// registration without an icon, which is a plainer toast instead of no toast.
#[cfg(windows)]
fn notification_icon() -> Option<PathBuf> {
    const ICON: &[u8] = include_bytes!("../../assets/icons/128x128.png");
    const FILE_NAME: &str = "notification-icon.png";

    let path = settings_path()?.parent()?.join(FILE_NAME);
    if path.is_file() {
        return Some(path);
    }
    std::fs::write(&path, ICON).ok()?;
    Some(path)
}

// ---------------------------------------------------------------------------------------------
// Start with the OS
// ---------------------------------------------------------------------------------------------

/// Whether this build can put the app in the reader's sign-in list at all.
///
/// False leaves the switch out of the settings sheet instead of showing one that does nothing.
///
/// What the implementations below register is the running binary's own path, never the install
/// directory the installer would have used: this app also ships as a portable archive and as an
/// `AppImage`, and both run from wherever the reader put them.
pub(crate) fn autostart_supported() -> bool {
    autostart::SUPPORTED
}

/// Whether the app is currently registered to start at sign-in.
///
/// **Read from the OS, not from the settings file.** The Windows installer offers the same choice
/// as a checkbox and writes the same registry value, so a mirror in `settings.json` would be a
/// second opinion that disagrees the moment the reader uses the other one, and the OS is the
/// copy that decides what actually happens.
pub(crate) fn autostart_enabled() -> bool {
    autostart::enabled()
}

/// Registers or deregisters the app for sign-in. Returns whether the OS accepted it.
///
/// Unlike the rest of this module a refusal is *not* silent: this one is a switch the reader
/// flipped and watched, so the caller puts the toggle back where it was and says so.
pub(crate) fn set_autostart(enabled: bool) -> bool {
    autostart::set(enabled)
}

/// `HKCU\…\Run`, the one supported way to start an app at sign-in without a shell shortcut, and
/// a shortcut is a COM object, which a crate that forbids `unsafe` cannot build.
#[cfg(windows)]
mod autostart {
    pub(super) const SUPPORTED: bool = true;

    /// The value name, and what Task Manager's Startup tab lists the entry as.
    ///
    /// **`bundle/windows/installer.nsi.hbs` writes this exact name at this exact key**, so the
    /// installer checkbox and this switch are two views of one value instead of two settings
    /// that could disagree. Renaming either side alone orphans whatever the other one wrote,
    /// leaving the app starting at sign-in with nothing in the UI admitting it.
    const VALUE: &str = "TankoVault";
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    pub(super) fn enabled() -> bool {
        windows_registry::CURRENT_USER
            .open(KEY)
            .and_then(|key| key.get_string(VALUE))
            .is_ok_and(|command| !command.trim().is_empty())
    }

    pub(super) fn set(enabled: bool) -> bool {
        // `create` instead of `open`: the Run key exists on every Windows install, but opening
        // for write is the same call either way and this one cannot fail for a missing key.
        let Ok(key) = windows_registry::CURRENT_USER.create(KEY) else {
            return false;
        };
        if enabled {
            let Ok(command) = std::env::current_exe() else {
                return false;
            };
            // Quoted, because a path with a space in it (`C:\Program Files\…` under a
            // per-machine install) is otherwise read as a program name and arguments.
            key.set_string(VALUE, format!("\"{}\"", command.display()))
                .is_ok()
        } else {
            match key.remove_value(VALUE) {
                Ok(()) => true,
                // `remove_value` reports "no such value" as an error, and a value that was never
                // there is the state being asked for. Re-read, not match on the code.
                Err(_) => key.get_string(VALUE).is_err(),
            }
        }
    }
}

/// The freedesktop autostart directory: a `.desktop` entry in `$XDG_CONFIG_HOME/autostart` is
/// what every conforming session reads at login.
#[cfg(all(unix, not(target_vendor = "apple")))]
mod autostart {
    use std::path::PathBuf;

    pub(super) const SUPPORTED: bool = true;

    /// Matches the bundle identifier, which is how a desktop environment keys the entry back to
    /// the installed application.
    const ENTRY_FILE_NAME: &str = "dev.tankovault.frontend.desktop";

    fn entry_path() -> Option<PathBuf> {
        directories::BaseDirs::new()
            .map(|dirs| dirs.config_dir().join("autostart").join(ENTRY_FILE_NAME))
    }

    pub(super) fn enabled() -> bool {
        entry_path().is_some_and(|path| path.is_file())
    }

    pub(super) fn set(enabled: bool) -> bool {
        let Some(path) = entry_path() else {
            return false;
        };
        if !enabled {
            // Same reading as the Windows side: an entry that is not there is the state asked
            // for, not a failure.
            return match std::fs::remove_file(&path) {
                Ok(()) => true,
                Err(error) => error.kind() == std::io::ErrorKind::NotFound,
            };
        }
        // `APPIMAGE` before `current_exe`, and it is not a nicety: inside an `AppImage` the
        // running binary is a file on a temporary mount that is gone by the next login, so a
        // session started from one would autostart a path that no longer exists. The runtime sets
        // this to the image itself, which is what the reader would double-click.
        let Some(command) = std::env::var_os("APPIMAGE")
            .map(PathBuf::from)
            .or_else(|| std::env::current_exe().ok())
        else {
            return false;
        };
        let Some(dir) = path.parent() else {
            return false;
        };
        if std::fs::create_dir_all(dir).is_err() {
            return false;
        }
        // `Exec` is a shell-like word list, so a path containing a space has to be quoted for the
        // same reason the registry command does.
        let entry = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=TankoVault\n\
             Exec=\"{}\"\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n",
            command.display()
        );
        std::fs::write(&path, entry).is_ok()
    }
}

/// No third desktop platform is shipped (the release workflow builds Windows and Linux), so this
/// exists to keep the module compiling on a developer's macOS, not to serve anyone. The
/// settings sheet reads [`SUPPORTED`] and leaves the switch out entirely.
#[cfg(not(any(windows, all(unix, not(target_vendor = "apple")))))]
mod autostart {
    pub(super) const SUPPORTED: bool = false;

    pub(super) fn enabled() -> bool {
        false
    }

    pub(super) fn set(_enabled: bool) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------------------------
// The tray, and closing to it
// ---------------------------------------------------------------------------------------------

/// Whether this machine can carry a tray icon.
///
/// Not a build-time answer on Linux, which is the whole reason this is a function: see
/// [`tray::available`]. Resolved once: the answer is a property of the installed system, and it
/// is read on every render of the settings sheet.
pub(crate) fn tray_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(tray::available)
}

/// Whether the close button leaves the app running in the tray instead of ending it.
///
/// Off unless the reader asked, and forced off where there is no tray to close to: a window
/// that hides with nothing left to bring it back is an app that has to be killed.
pub(crate) fn close_to_tray_enabled() -> bool {
    store_get(CLOSE_TO_TRAY_KEY).is_some_and(|stored| stored == "1") && tray_supported()
}

pub(crate) fn set_close_to_tray(enabled: bool) {
    if enabled {
        store_set(CLOSE_TO_TRAY_KEY, "1");
    } else {
        store_remove(CLOSE_TO_TRAY_KEY);
    }
}

/// What the reader asked of the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrayCommand {
    /// Bring the window back.
    Open,
    /// End the app for good.
    Quit,
}

/// A live tray icon. **Dropping it removes the icon from the tray**, which is how the settings
/// switch takes effect without a restart.
pub(crate) struct Tray {
    #[expect(
        dead_code,
        reason = "held for its Drop: the icon is in the tray for exactly as long as this lives"
    )]
    icon: tray::Handle,
    open: tray::MenuId,
    quit: tray::MenuId,
}

impl Tray {
    /// Puts an icon in the tray, labelling its two menu entries with the reader's own wording.
    ///
    /// `None` when the platform refused it, which the caller treats as "no tray", not as
    /// an error to report: the switch that asks for one is only offered where
    /// [`tray_supported`] already said yes.
    pub(crate) fn install(open: &str, quit: &str) -> Option<Self> {
        tray::install(open, quit)
    }
}

/// Calls `on_command` whenever the reader uses whichever icon `tray` currently holds.
///
/// A hook, so it is registered once by a component that outlives every icon the settings switch
/// installs: hence the signal instead of a borrowed [`Tray`]: the subscription stays put while
/// the icon under it comes and goes.
///
/// **The events are taken from the event loop, never from `MenuEvent::receiver()`.**
/// `dioxus-desktop` claims muda's and tray-icon's process-global queues with `set_event_handler`
/// while it builds the app, and both crates keep that handler in a `OnceCell` and send to it
/// *instead of* the channel: first writer wins, and it is never us. A receiver of our own is
/// therefore not a slower route to the same events, it is an empty queue for the life of the
/// process, which is how every tray menu entry came to do nothing at all. Banned in
/// `web/frontend/clippy.toml` so it cannot be reintroduced quietly.
pub(crate) fn use_tray_commands(
    tray: Signal<Option<Tray>>,
    on_command: impl FnMut(TrayCommand) + 'static,
) {
    tray::use_commands(tray, on_command);
}

/// Bring the window back from the tray: visible, un-minimised and focused.
///
/// All three, because they are three different states a window can be in when the reader asks
/// for it (hidden by a close, minimised by the taskbar, or merely behind something else), and
/// only one of them is the one the tray entry was clicked from.
pub(crate) fn show_window(window: &dioxus::desktop::DesktopContext) {
    window.set_visible(true);
    window.set_minimized(false);
    window.set_focus();
}

/// Ends the app, whatever the close-to-tray setting says.
///
/// The one exit that is not the reader pressing the window's close button: the tray's Quit, and
/// the restart that applies a staged update. Both mean *end*, so the behaviour is put back
/// before the window is closed: otherwise this would hide it and the app would live on with no
/// way to say so.
pub(crate) fn quit_app(window: &dioxus::desktop::DesktopContext) {
    window.set_close_behavior(dioxus::desktop::WindowCloseBehaviour::WindowCloses);
    window.close();
}

/// Whether the window's close button hides the window instead of ending the app.
pub(crate) fn set_window_hides_on_close(window: &dioxus::desktop::DesktopContext, hide: bool) {
    window.set_close_behavior(if hide {
        dioxus::desktop::WindowCloseBehaviour::WindowHides
    } else {
        dioxus::desktop::WindowCloseBehaviour::WindowCloses
    });
}

/// The tray icon itself, per platform.
#[cfg(any(windows, all(unix, not(target_vendor = "apple"))))]
mod tray {
    use dioxus::desktop::trayicon::menu::{Menu, MenuItem, PredefinedMenuItem};
    use dioxus::desktop::trayicon::{MouseButton, TrayIconBuilder, TrayIconEvent};
    use dioxus::desktop::{
        icon_from_memory, trayicon::DioxusTrayIcon, use_tray_icon_event_handler,
        use_tray_menu_event_handler,
    };
    use dioxus::prelude::{ReadableExt as _, Signal};
    use std::cell::RefCell;
    use std::rc::Rc;

    pub(super) use dioxus::desktop::trayicon::menu::MenuId;
    pub(super) type Handle = dioxus::desktop::trayicon::TrayIcon;

    /// The tray image. The 32px mark instead of the 128px one: a tray slot is 16–24px on both
    /// platforms, and downscaling the large mark turns its strokes to grey.
    const TRAY_ICON: &[u8] = include_bytes!("../../assets/icons/32x32.png");

    /// What the pointer reads when it rests on the icon. The product, not the window's current
    /// title: the tray entry is the *app*, and it is most useful when no window exists.
    ///
    /// The compiled default: the tray is installed at startup, on a client that may have no
    /// server configured yet, and a tooltip that changed under the pointer would be stranger
    /// than one that is simply the build's own name.
    const TOOLTIP: &str = crate::build_info::PRODUCT_NAME;

    pub(super) fn install(open: &str, quit: &str) -> Option<super::Tray> {
        let open = MenuItem::new(open, true, None);
        let quit = MenuItem::new(quit, true, None);
        let menu = Menu::new();
        // The separator is not decoration: these two entries are "show me the app" and "end it",
        // and they sit one pixel apart under a pointer that arrived from the system tray.
        menu.append_items(&[&open, &PredefinedMenuItem::separator(), &quit])
            .ok()?;

        let icon = icon_from_memory::<DioxusTrayIcon>(TRAY_ICON).ok()?;
        let handle = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            // Left-click belongs to the app (restore); the menu is the right-click, which is the
            // convention on both platforms this ships on.
            .with_menu_on_left_click(false)
            .with_tooltip(TOOLTIP)
            .with_icon(icon)
            .build()
            .ok()?;

        Some(super::Tray {
            icon: handle,
            open: open.id().clone(),
            quit: quit.id().clone(),
        })
    }

    pub(super) fn use_commands(
        tray: Signal<Option<super::Tray>>,
        on_command: impl FnMut(super::TrayCommand) + 'static,
    ) {
        // One `FnMut` behind two subscriptions. Both are called from the event loop's own
        // thread, one event at a time, so the borrows cannot overlap.
        let on_command = Rc::new(RefCell::new(on_command));

        let from_menu = Rc::clone(&on_command);
        use_tray_menu_event_handler(move |event| {
            // The queues are global to the process, so an event that belongs to no icon of ours
            // (or to the icon the settings switch has just dropped) is not ours to act on.
            let command = match tray.peek().as_ref() {
                Some(tray) if event.id == tray.open => super::TrayCommand::Open,
                Some(tray) if event.id == tray.quit => super::TrayCommand::Quit,
                _ => return,
            };
            from_menu.borrow_mut()(command);
        });

        use_tray_icon_event_handler(move |event| {
            // Windows only: the GTK backend reports no clicks at all, which is why the menu
            // carries an Open entry instead of relying on this.
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                on_command.borrow_mut()(super::TrayCommand::Open);
            }
        });
    }

    #[cfg(windows)]
    pub(super) fn available() -> bool {
        true
    }

    /// Whether the appindicator library this backend needs is actually installed.
    ///
    /// **Asked before a tray icon is ever built, because getting it wrong ends the process.**
    /// `libappindicator-sys` resolves the library with `dlopen` on first use and `panic!`s when
    /// neither soname is found; this crate is `panic = "abort"`, so an unchecked tray on a
    /// session without the library kills the app instead of degrading. Loading it here to find
    /// out is not an option either: `dlopen` is `unsafe` and this crate forbids unsafe.
    ///
    /// So the loader's search path is walked by hand. A false negative costs the reader the
    /// option; a false positive would cost them the app, which is why nothing is assumed from
    /// the desktop environment or the distribution. The `.deb` names the package in its
    /// `depends`, so that install path always answers yes; an `AppImage` on a session without it
    /// simply never offers the switch.
    #[cfg(all(unix, not(target_vendor = "apple")))]
    pub(super) fn available() -> bool {
        use std::path::PathBuf;

        const SONAMES: [&str; 2] = ["libayatana-appindicator3.so.1", "libappindicator3.so.1"];

        let arch = std::env::consts::ARCH;
        let mut dirs: Vec<PathBuf> = std::env::var_os("LD_LIBRARY_PATH")
            .map_or_default(|value| std::env::split_paths(&value).collect());
        dirs.extend(
            [
                format!("/usr/lib/{arch}-linux-gnu"),
                "/usr/lib".to_owned(),
                "/usr/lib64".to_owned(),
                "/usr/local/lib".to_owned(),
                "/lib".to_owned(),
                "/lib64".to_owned(),
            ]
            .map(PathBuf::from),
        );
        // `is_file` follows symlinks, so a soname left dangling by a half-removed package reads
        // as absent, which is the answer that keeps the app alive.
        dirs.iter()
            .any(|dir| SONAMES.iter().any(|name| dir.join(name).is_file()))
    }
}

/// No third desktop platform is shipped, so the tray is simply absent there; the settings sheet
/// reads [`tray_supported`] and leaves the switch out. Mirrors `autostart` above.
#[cfg(not(any(windows, all(unix, not(target_vendor = "apple")))))]
mod tray {
    /// Never constructed off the two shipped platforms; named so [`super::Tray`] still compiles.
    pub(super) type Handle = ();
    pub(super) type MenuId = ();

    pub(super) fn available() -> bool {
        false
    }

    pub(super) fn install(_open: &str, _quit: &str) -> Option<super::Tray> {
        None
    }

    pub(super) fn use_commands(
        _tray: dioxus::prelude::Signal<Option<super::Tray>>,
        _on_command: impl FnMut(super::TrayCommand) + 'static,
    ) {
    }
}

// ---------------------------------------------------------------------------------------------
// Appearance attributes
// ---------------------------------------------------------------------------------------------

/// The `data-*` attributes the app's root element carries. See the module contract for why they
/// cannot live on `<html>` here.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct AppearanceAttributes(BTreeMap<String, String>);

impl AppearanceAttributes {
    /// The value of `name`, or `None` so the renderer omits the attribute entirely: an empty
    /// `data-theme=""` would match none of the stylesheet's rules but is still noise in the tree.
    pub(crate) fn get(&self, name: &str) -> Option<String> {
        self.0.get(name).cloned()
    }
}

/// Reads by `crate::app::App`, which renders these onto the element every screen sits inside.
pub(crate) static ROOT_ATTRIBUTES: GlobalSignal<AppearanceAttributes> =
    Signal::global(AppearanceAttributes::default);

pub(crate) fn root_attribute(name: &str) -> Option<String> {
    ROOT_ATTRIBUTES.read().get(name)
}

pub(crate) fn set_root_attribute(name: &str, value: &str) {
    ROOT_ATTRIBUTES
        .write()
        .0
        .insert(name.to_owned(), value.to_owned());
}

pub(crate) fn remove_root_attribute(name: &str) {
    ROOT_ATTRIBUTES.write().0.remove(name);
}

pub(crate) fn set_document_language(tag: &str) {
    set_root_attribute("lang", tag);
}

/// The screen's own name, for the app-drawn title bar to render.
///
/// Deliberately *not* the window title. The OS title is decorated for the taskbar and alt-tab
/// (`"Home: TankoVault"`), and repeating the brand in a header that sits directly above the
/// rail's own wordmark says nothing twice. The bar also renders above the router, so it cannot
/// ask what the route is called: see [`crate::components::TitleBar`]. Empty until the first
/// routed screen mounts, which is the connection screen, and the bar falls back to the product
/// name there.
pub(crate) static WINDOW_HEADING: GlobalSignal<String> = Signal::global(String::new);

/// The OS window's title, which is this platform's answer to `document.title`.
///
/// `try_consume_context`, not `dioxus::desktop::window()`: that one panics when there is no
/// desktop context, and a panic here aborts the process (`panic = "abort"`) over a title.
pub(crate) fn set_document_title(title: &str) {
    if let Some(window) = try_consume_context::<dioxus::desktop::DesktopContext>() {
        window.set_title(title);
    }
}

/// Publishes the undecorated screen name for the title bar.
///
/// Guarded: `set` invalidates unconditionally, and this runs from an effect that re-fires on
/// every render of the routed screen.
pub(crate) fn set_window_heading(heading: &str) {
    if *WINDOW_HEADING.peek() != heading {
        heading.clone_into(&mut WINDOW_HEADING.write());
    }
}

/// Hands `url` to the user's own browser.
///
/// The destinations this is used for are OAuth consent screens, which belong in the browser
/// where the reader is already signed in to that provider, and which a webview would in any
/// case be refused by several of them.
pub(crate) fn navigate_to(url: &str) {
    let _ = open::that_detached(url);
}

/// Shows `path` in the reader's file manager.
///
/// The one caller is the About tab's route to [`log_dir`]: a crash report is only useful if the
/// person who hit the crash can get to it, and a path rendered as text is a path they have to
/// retype into Explorer.
pub(crate) fn reveal_path(path: &std::path::Path) {
    let _ = open::that_detached(path);
}

/// A no-op: `MountedData` has no selection API, and the only way to reach the DOM's would be
/// `eval`, which this crate bans. The field is focused either way: see the surface's contract.
pub(crate) fn select_focused_text() {}

// ---------------------------------------------------------------------------------------------
// Clock
// ---------------------------------------------------------------------------------------------

#[expect(
    clippy::cast_precision_loss,
    reason = "f64 is exact to 2^53 ms — year 287396 — and the surface is f64 because the browser \
              clock this mirrors is"
)]
pub(crate) fn now_ms() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64
}

/// The API emits RFC-3339 and nothing else, so this parses that and reports `NAN` for anything
/// it does not recognise: matching `Date.parse`, whose callers render the raw string on `NAN`.
#[expect(
    clippy::cast_precision_loss,
    reason = "see `now_ms`; the same millisecond range, the same exactness"
)]
pub(crate) fn parse_timestamp_ms(text: &str) -> f64 {
    chrono::DateTime::parse_from_rfc3339(text)
        .map_or(f64::NAN, |parsed| parsed.timestamp_millis() as f64)
}

/// Millisecond precision and a `Z` suffix, matching what `Date.prototype.toISOString` emits on
/// the other side: the API parses both, but a parameter that differs by build is a difference
/// waiting to be depended on.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the input is an epoch-millisecond value this crate computed from `now_ms`; \
              anything outside i64 is not an instant and falls out as `None` below"
)]
pub(crate) fn format_timestamp_iso(ms: f64) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

pub(crate) fn local_hour() -> u32 {
    use chrono::Timelike as _;
    chrono::Local::now().hour()
}

/// One window per instance (see `instance`), so there are no peers to share a refresh with.
pub(crate) fn tab_id() -> u64 {
    0
}

pub(crate) fn tabs_supported() -> bool {
    false
}

pub(crate) fn tabs_post(_message: &str) {}

/// One instance runs, so there is no other tab to exclude; requests within it still queue.
pub(crate) async fn exclusive<T>(name: &str, work: impl std::future::Future<Output = T>) -> T {
    super::local_lock::exclusive(name, work).await
}

/// Never constructed: [`tabs_listen`] has no channel to offer.
pub(crate) struct TabListener;

impl TabListener {
    pub(crate) async fn next(&mut self) -> String {
        std::future::pending().await
    }
}

pub(crate) fn tabs_listen() -> Option<TabListener> {
    None
}

/// Never constructed. An OS sleep pauses this build's timers, and the refresh loop sleeps in
/// short slices, so the first slice after waking already finds the token expired; there is no
/// event to wait for.
pub(crate) struct WakeEvents;

impl WakeEvents {
    pub(crate) async fn next(&mut self) {
        std::future::pending::<()>().await;
    }
}

pub(crate) fn wake_events() -> Option<WakeEvents> {
    None
}

pub(crate) async fn sleep_ms(ms: u32) {
    tokio::time::sleep(std::time::Duration::from_millis(u64::from(ms))).await;
}

pub(crate) fn preferred_language() -> Option<String> {
    sys_locale::get_locale()
}

// ---------------------------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------------------------

/// Asks for a destination and writes `contents` there.
///
/// Cancelling the dialog is reported as its own key instead of as success: the caller renders
/// "export saved" on `Ok`, and saying that about a file nobody chose a home for would be a lie.
pub(crate) async fn save_text_file(
    filename: &str,
    _mime: &str,
    contents: &str,
) -> Result<(), &'static str> {
    let Some(handle) = rfd::AsyncFileDialog::new()
        .set_file_name(filename)
        .save_file()
        .await
    else {
        return Err("common.downloadCancelled");
    };
    handle
        .write(contents.as_bytes())
        .await
        .map_err(|_| "common.downloadRefused")
}

/// The file the reader chose.
pub(crate) struct DownloadTarget(std::path::PathBuf);

/// Asks for a destination.
pub(crate) async fn choose_download(suggested_name: &str) -> Result<DownloadTarget, &'static str> {
    rfd::AsyncFileDialog::new()
        .set_file_name(suggested_name)
        .save_file()
        .await
        .map(|handle| DownloadTarget(handle.path().to_owned()))
        .ok_or("common.downloadCancelled")
}

/// Streams `url` to the chosen destination.
///
/// Written beside the destination and renamed over it once whole, so a broken connection never
/// leaves something that looks like the archive.
pub(crate) async fn download_url(url: &str, target: &DownloadTarget) -> Result<(), &'static str> {
    let (partial, file) = create_partial(&target.0).map_err(|error| {
        tracing::warn!(%error, "could not create the download");
        "common.downloadRefused"
    })?;
    let result = match stream_to(url, file).await {
        Ok(()) => std::fs::rename(&partial, &target.0).map_err(|error| {
            tracing::warn!(%error, "could not move the download into place");
            "common.downloadRefused"
        }),
        Err(key) => Err(key),
    };
    if result.is_err() {
        // Best effort, and only ever the file this call created.
        let _ = std::fs::remove_file(&partial);
    }
    result
}

/// Creates a new file beside `destination`. Never one that exists: the reader agreed to replace
/// `destination` only, and a second download to the same name must not share a file with this one.
fn create_partial(
    destination: &std::path::Path,
) -> std::io::Result<(std::path::PathBuf, std::fs::File)> {
    let mut attempt = 0_u32;
    loop {
        let mut name = destination.as_os_str().to_owned();
        name.push(format!(".{attempt}.part"));
        let path = std::path::PathBuf::from(name);
        match std::fs::File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt < 100 => {
                attempt += 1;
            }
            Err(error) => return Err(error),
        }
    }
}

/// Streams `url` into `file`. Never logs the URL: its path is the credential.
async fn stream_to(url: &str, mut file: std::fs::File) -> Result<(), &'static str> {
    use futures_util::StreamExt as _;
    use std::io::Write as _;

    let network = |error: reqwest::Error| {
        tracing::warn!(error = %error.without_url(), "download failed");
        "account.privacy.archive.expired"
    };
    let disk = |error: std::io::Error| {
        tracing::warn!(%error, "could not write the download");
        "common.downloadRefused"
    };
    let response = reqwest::Client::new()
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(network)?;
    let expected = response.content_length();

    let mut written: u64 = 0;
    let mut chunks = response.bytes_stream();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(network)?;
        file.write_all(&chunk).map_err(disk)?;
        written = written.saturating_add(chunk.len() as u64);
    }
    file.sync_all().map_err(disk)?;
    if expected.is_some_and(|expected| expected != written) {
        tracing::warn!(written, "the download ended early");
        return Err("account.privacy.archive.expired");
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Server-sent events
// ---------------------------------------------------------------------------------------------

/// A held-open `text/event-stream` response, parsed into events.
pub(crate) struct EventStream {
    events: std::pin::Pin<Box<dyn futures_util::Stream<Item = SseItem>>>,
    /// Only messages carrying one of these `event:` names are delivered, which is what the
    /// browser's per-name `EventSource` subscriptions do on the other side.
    wanted: Vec<String>,
}

type SseItem =
    Result<eventsource_stream::Event, eventsource_stream::EventStreamError<reqwest::Error>>;

impl EventStream {
    pub(crate) async fn next(&mut self) -> Option<(String, String)> {
        loop {
            match self.events.next().await? {
                Ok(event) if self.wanted.contains(&event.event) => {
                    return Some((event.event, event.data));
                }
                Ok(_) => {}
                // The ticket in the URL is spent, so no retry from here could succeed; end the
                // attempt and let the caller mint a fresh one.
                Err(_) => return None,
            }
        }
    }

    /// Dropping the response closes the connection; this exists so both platforms end a stream
    /// the same way.
    pub(crate) fn close(self) {
        drop(self);
    }
}

pub(crate) async fn subscribe(url: &str, events: &[&str]) -> Option<EventStream> {
    use eventsource_stream::Eventsource as _;

    let response = match reqwest::Client::new()
        .get(url)
        .header(reqwest::header::ACCEPT, "text/event-stream")
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(%error, "the event stream could not be opened");
            return None;
        }
    };
    if !response.status().is_success() {
        tracing::warn!(status = %response.status(), "the event stream was refused");
        return None;
    }
    Some(EventStream {
        events: Box::pin(response.bytes_stream().eventsource()),
        wanted: events.iter().map(|name| (*name).to_owned()).collect(),
    })
}

/// The best key this machine holds: a TPM-backed or non-exportable CNG key on Windows, a
/// software key otherwise or when neither works.
pub(crate) type DpopKey = tessera_keys::NativeKey;

#[expect(
    clippy::unused_async,
    reason = "the surface is async because the browser's key store is; the credential store \
              answers synchronously"
)]
pub(crate) async fn dpop_key_load() -> Result<Option<DpopKey>, tessera_client::KeyError> {
    let Some(stored) = crate::api::session_store::session_jar().dpop_key() else {
        return Ok(None);
    };
    DpopKey::restore(&stored)
        .inspect_err(|error| tracing::warn!(%error, "the stored proof key could not be read"))
}

#[expect(
    clippy::unused_async,
    reason = "the surface is async because the browser's key store is"
)]
pub(crate) async fn dpop_key_create() -> Result<DpopKey, tessera_client::KeyError> {
    // Unique per sign-in: it names a CNG key in a store other keys share.
    let mut nonce = [0_u8; 16];
    getrandom_fill(&mut nonce)?;
    let name = format!("TankoVault-DPoP-{}", u128::from_le_bytes(nonce));
    let key = DpopKey::generate(&name)?;
    tracing::info!(kind = key.kind(), "created the proof key");
    crate::api::session_store::session_jar().set_dpop_key(key.stored_ref());
    Ok(key)
}

/// Random bytes through the key crate's own source of them, so this crate needs none.
fn getrandom_fill(buf: &mut [u8; 16]) -> Result<(), tessera_client::KeyError> {
    use tessera_client::ProofSigner as _;
    *buf = tessera_keys::SoftwareKey::generate()?.random_id()?;
    Ok(())
}

#[expect(
    clippy::unused_async,
    reason = "the surface is async because the browser's key store is"
)]
pub(crate) async fn dpop_key_delete() {
    crate::api::session_store::session_jar().forget_dpop();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The review caught it: a settings document that failed to read or parse made the owed
    /// sign-out record look absent, and a restart adopted the session the reader had ended.
    #[test]
    fn an_unreadable_settings_document_does_not_read_as_an_absent_key() {
        let mut settings = Settings {
            path: None,
            values: BTreeMap::new(),
            unreadable: true,
        };
        assert_eq!(settings.read("tessera.revocation_owed"), Err(()));
        settings.values.insert("k".to_owned(), "v".to_owned());
        assert_eq!(
            settings.read("k"),
            Ok(Some("v".to_owned())),
            "a value set since"
        );
        settings.unreadable = false;
        assert_eq!(settings.read("absent"), Ok(None));
    }

    /// Work areas the sweeps below stand in for: a laptop, two desktop sizes and an ultrawide.
    ///
    /// Whole-monitor figures, which is the *worst* case for these bounds: a real work area is
    /// smaller, so anything that fits inside these fits inside that.
    const DISPLAYS: [(f64, f64); 5] = [
        (1366.0, 768.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3440.0, 1440.0),
        (5120.0, 2160.0),
    ];

    /// The bug the fit gate exists for. The window opens at [`STARTUP_INNER_SIZE`] and is resized
    /// to the display a moment later, so anything that measured itself in between read a geometry
    /// the reader never sees. Discover derives its page size from exactly such a measurement
    /// (`crate::components::use_grid_fit`): it fetched a 1280px window's worth of covers and then
    /// laid them into the fitted window's wider grid, leaving a short row and a band of dead space
    /// at every page boundary.
    ///
    /// That the two sizes differ on an ordinary display is what makes the window real. If they
    /// ever agreed, `fit_window_to_display`'s await would be silently untested, not
    /// unnecessary, so this pins the difference, not the numbers.
    #[test]
    fn the_fitted_size_is_never_the_size_the_window_opens_at() {
        for display in DISPLAYS {
            let (width, _) = fitted_inner_size(display).expect("a real monitor is fitted to");
            assert!(
                (width - STARTUP_INNER_SIZE.0).abs() > 1.0,
                "a {display:?} display fits to the placeholder width"
            );
        }
    }

    /// The window always fits the area it is given, so a laptop is never handed a window taller
    /// than the space left for it, and the width ceiling is never exceeded on an ultrawide.
    #[test]
    fn the_window_fits_the_work_area_and_stays_under_the_ceiling() {
        for display in DISPLAYS {
            let (width, height) = fitted_inner_size(display).expect("a real monitor is fitted to");
            assert!(
                width <= display.0 && height <= display.1,
                "{display:?} is handed a window bigger than itself"
            );
            assert!(
                width <= widest_useful_window(),
                "{display:?} is handed a window past the ceiling"
            );
        }
    }

    /// The bug the ceiling is a sum for: a flat `1760` (the cap on the *content column*) applied
    /// to the *window*, which also carries the rail, both gutters and the body's scrollbar. That
    /// left the column 335px short of its own cap: five covers across Discover
    /// where the layout fits seven. A ceiling has to be stated in the units of the thing it bounds,
    /// so this pins that the window it allows is one the content column can actually fill.
    #[test]
    fn the_ceiling_leaves_room_for_the_chrome_around_the_content_column() {
        let column = widest_useful_window() - RAIL_WIDTH - 2.0 * CONTENT_GUTTER - SCROLLBAR_WIDTH;
        assert!(
            (column - WIDEST_MEASURE).abs() <= 1.0,
            "the ceiling gives the content column {column}px, not the {WIDEST_MEASURE}px it caps at"
        );
    }

    /// Height is bounded by the work area and nothing else. A flat 1120px cap cost a 1440p
    /// display 60px of covers and a 4K one 1000px, for no layout reason: no band inside
    /// `.ik-main` caps its own height, so a taller window is simply more rows.
    #[test]
    fn a_tall_display_is_not_capped_to_a_fixed_height() {
        let (_, tall) = fitted_inner_size((3840.0, 2160.0)).expect("a real monitor is fitted to");
        let (_, short) = fitted_inner_size((1920.0, 1080.0)).expect("a real monitor is fitted to");
        assert!(
            tall > short * 1.9,
            "a display twice as tall yields {tall}px against {short}px"
        );
    }

    /// A monitor that reports no usable size leaves the window alone instead of collapsing it:
    /// the placeholder is a worse answer than nothing, but a zero-sized window is worse than both.
    #[test]
    fn a_monitor_with_no_size_is_not_fitted_to() {
        assert!(fitted_inner_size((0.0, 1080.0)).is_none());
        assert!(fitted_inner_size((1920.0, 0.0)).is_none());
    }
}
