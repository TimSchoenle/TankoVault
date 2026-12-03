//! Owns everything this app needs from the system it runs on, behind one surface with two
//! implementations: `web` (WASM in a browser) and `desktop` (a wry webview; `WebView2` on
//! Windows, `WebKitGTK` on Linux). Exactly one is compiled.
//!
//! Every function below is declared here and delegated to the active implementation, so the
//! contract is written once and both sides are held to the same one. Views never learn which
//! they are on.
//!
//! This is also what keeps the Content-Security-Policy contract checkable. The web side is the
//! only place in the crate that touches a browser API, and it does so through `web-sys`,
//! not `document::eval`: Dioxus implements web `eval` as `new Function(code)`, a CSP without
//! `'unsafe-eval'` blocks it, and the failure is not caught; it aborts the WASM instance. This
//! app hit exactly that on boot, reading appearance prefs: white page, dead instance. The
//! desktop webview is served under the same CSP for the same reason, so neither side may reach
//! for eval to fill a gap in this surface. Add to the surface instead.
//!
//! Storage can fail silently (private mode, blocked third-party storage, an unwritable config
//! directory); every caller's fallback (a boot-script attribute or the stylesheet default) is
//! a correct answer, not a reason to interrupt the reader.

#[cfg(all(feature = "web", feature = "desktop"))]
compile_error!(
    "features `web` and `desktop` are mutually exclusive — they select different \
     implementations of `crate::platform` and different Dioxus renderers. Build the desktop \
     app with `--no-default-features --features desktop`."
);
#[cfg(not(any(feature = "web", feature = "desktop")))]
compile_error!("exactly one of the `web` or `desktop` features must be enabled");

#[cfg(feature = "desktop")]
mod desktop;
#[cfg(feature = "desktop")]
mod instance;
mod local_lock;
#[cfg(feature = "web")]
mod web;

#[cfg(feature = "desktop")]
use desktop as imp;
#[cfg(feature = "web")]
use web as imp;

/// The `DPoP` proof key this build holds. See [`dpop_key_load`].
pub(crate) use imp::DpopKey;
/// A live server-sent-event subscription. See [`subscribe`].
pub(crate) use imp::EventStream;
/// Messages from this app's other tabs. See [`tabs_listen`].
pub(crate) use imp::TabListener;
/// Moments the token may have expired unnoticed. See [`wake_events`].
pub(crate) use imp::WakeEvents;

#[cfg(feature = "desktop")]
pub(crate) use desktop::{
    autostart_enabled, autostart_supported, close_to_tray_enabled, credential_delete,
    credential_get, credential_set, fit_window_to_display, log_dir, notifications_enabled, notify,
    notify_now, quit_app, reveal_path, server_origin, set_autostart, set_close_to_tray,
    set_notifications_enabled, set_server_origin, set_window_heading, set_window_hides_on_close,
    settings_path, show_window, tray_supported, use_tray_commands, window, Tray, TrayCommand,
    ROOT_ATTRIBUTES, STARTUP_INNER_SIZE, WINDOW_HEADING,
};
/// Desktop-only surface: there is no browser equivalent to reach for, so these have no
/// counterpart on the other side and their callers are `#[cfg]`-gated too.
///
/// The window controls exist because the desktop build draws its own title bar: the OS caption
/// is switched off in `main`, so minimising, maximising, moving and closing the window are the
/// app's job now. See [`crate::components::TitleBar`].
///
/// `autostart_*` is the reader's sign-in list: an `HKCU\…\Run` value on Windows, a freedesktop
/// `autostart` entry on Linux. There is no browser equivalent and there should not be: a web page
/// cannot arrange to be opened at login, and an installed app is the only thing entitled to ask.
///
/// [`Tray`] and `close_to_tray_*` are the same shape of thing one step further on: an app that
/// outlives its own window. A browser tab cannot, and a reader who closes the window still wants
/// to be told a chapter landed. [`quit_app`] exists because that choice makes the close button
/// ambiguous: it is the exit that means *exit*.
///
/// `log_dir` and `reveal_path` back [`crate::diagnostics`]. A browser tab that dies leaves a
/// console entry and a devtools stack; a native window that dies leaves nothing at all, so this
/// build writes its own log and its own crash reports and needs somewhere to put them.
///
/// `credential_*` is the OS credential store: Credential Manager, Secret Service, Keychain.
/// The web build has no counterpart because it needs none: the browser already keeps the refresh
/// cookie encrypted, scoped to the origin and out of reach of script. On desktop that guarantee
/// has to be asked for, and the credential store is the only thing that offers it; a file beside
/// `settings.json` would be a bearer credential readable by every process running as the reader.
/// Never for the access token, which stays in memory on both sides. See
/// [`crate::api::session_store`].
///
/// The instance lock is the same story a third time: a browser tab may be opened twice and a
/// desktop app may not, because the second copy shares the first one's credential entry and the
/// rotation family behind it. `instance` says what that costs and why the lock is an OS handle.
#[cfg(feature = "desktop")]
pub(crate) use instance::{acquire_instance_lock, request_activation, take_activation_request};

/// Only the Windows update relauncher takes the lock without requesting activation.
#[cfg(all(feature = "desktop", windows))]
pub(crate) use instance::try_acquire_instance_lock;

/// Web-only surface: the router's history provider, handed to the renderer in `main`.
///
/// There is no desktop counterpart because there is no desktop address bar: that build routes
/// through Dioxus's in-memory history and needs nothing from the system. See the function's own
/// doc comment for the one behaviour of the browser provider this app cannot keep.
#[cfg(feature = "web")]
pub(crate) use web::history_provider;

// ---------------------------------------------------------------------------------------------
// Persistent key/value settings
// ---------------------------------------------------------------------------------------------

/// Reads `key` from persistent settings, or `None` if unset or the store is unavailable.
pub(crate) fn store_get(key: &str) -> Option<String> {
    imp::store_get(key)
}

/// Reads `key`, telling an unset key (`Ok(None)`) from a store that cannot be read (`Err`): for
/// the rare caller that must not take the one for the other.
pub(crate) fn store_read(key: &str) -> Result<Option<String>, ()> {
    imp::store_read(key)
}

/// Whether the refresh credential survives clearing the session here: on web it is an `HttpOnly`
/// cookie only the server can remove; desktop deletes its stored credential on a clear.
pub(crate) const REFRESH_CREDENTIAL_OUTLIVES_CLEAR: bool = imp::REFRESH_CREDENTIAL_OUTLIVES_CLEAR;

/// Persists `value` under `key`. A refusal is silent; see the module contract.
pub(crate) fn store_set(key: &str, value: &str) {
    imp::store_set(key, value);
}

/// Forgets `key`, so whatever default the caller falls back to takes over again.
pub(crate) fn store_remove(key: &str) {
    imp::store_remove(key);
}

// ---------------------------------------------------------------------------------------------
// Appearance attributes
// ---------------------------------------------------------------------------------------------

/// Reads an appearance attribute (`data-theme`, `data-accent`, …).
///
/// On web this is the attribute the boot script in `index.html` applied before first paint,
/// which is the fallback when storage has no answer. Desktop has no pre-paint script (it reads
/// the settings file synchronously at startup instead), so there is nothing earlier to fall back
/// to and this answers from what the app has already applied.
pub(crate) fn root_attribute(name: &str) -> Option<String> {
    imp::root_attribute(name)
}

/// Applies an appearance attribute, which is what the `[data-*]` rules in the stylesheet select on.
pub(crate) fn set_root_attribute(name: &str, value: &str) {
    imp::set_root_attribute(name, value);
}

/// Drops an appearance attribute, handing the choice back to the `:root` defaults.
pub(crate) fn remove_root_attribute(name: &str) {
    imp::remove_root_attribute(name);
}

/// Mirror the active language onto the document, for screen-reader voice selection,
/// hyphenation and locale-aware font fallback.
pub(crate) fn set_document_language(tag: &str) {
    imp::set_document_language(tag);
}

/// Name the browser tab (or the OS window) after the screen on display (see [`crate::title`]).
///
/// Not `document::Title`: `dioxus-web` implements it as `eval("document.title = …")`, which is
/// the call the served CSP aborts the WASM instance over.
pub(crate) fn set_document_title(title: &str) {
    imp::set_document_title(title);
}

/// Leaves the app for `url`: a real navigation on web, the user's own browser on desktop.
///
/// For destinations outside this origin (an OAuth consent screen), never for in-app routing.
pub(crate) fn navigate_to(url: &str) {
    imp::navigate_to(url);
}

/// Selects the contents of the focused text field, so the next keystroke replaces them.
///
/// Focusing itself is the renderer's job (`MountedData::set_focus`, see
/// [`crate::components::focus_and_select`]); this is only the selection, and it is a nicety, not
/// a behaviour anything depends on. The desktop renderer exposes no equivalent and this is a
/// no-op there: the field is still focused, it just keeps its caret at the end.
pub(crate) fn select_focused_text() {
    imp::select_focused_text();
}

// ---------------------------------------------------------------------------------------------
// Clock
// ---------------------------------------------------------------------------------------------

/// Milliseconds since the Unix epoch.
pub(crate) fn now_ms() -> f64 {
    imp::now_ms()
}

/// Parses an RFC-3339 timestamp to milliseconds since the epoch, or `f64::NAN` if it cannot be
/// read. Callers render the raw string on `NAN` instead of inventing an age.
pub(crate) fn parse_timestamp_ms(text: &str) -> f64 {
    imp::parse_timestamp_ms(text)
}

/// Renders epoch milliseconds as the UTC RFC-3339 string the API's date parameters take, or
/// `None` if the value is not a representable instant.
pub(crate) fn format_timestamp_iso(ms: f64) -> Option<String> {
    imp::format_timestamp_iso(ms)
}

/// The hour of the day in the reader's own timezone, `0..=23`.
pub(crate) fn local_hour() -> u32 {
    imp::local_hour()
}

/// Yields for `ms`.
///
/// Never `std::thread::sleep`, on either platform: it freezes the browser's main thread on web
/// and blocks a runtime worker on desktop. Banned in `clippy.toml`.
pub(crate) async fn sleep_ms(ms: u32) {
    imp::sleep_ms(ms).await;
}

// ---------------------------------------------------------------------------------------------
// Environment
// ---------------------------------------------------------------------------------------------

/// The reader's preferred language tag (`en-GB`), if the system exposes one.
pub(crate) fn preferred_language() -> Option<String> {
    imp::preferred_language()
}

/// Absolute base URL for API calls (`docs/ARCHITECTURE.md` §19).
///
/// On web this is the origin the SPA was served from, which is the API's own. Desktop has no
/// served origin, so it is the server the reader connected to at first run; empty until then,
/// which is the state the desktop connect screen exists to resolve.
pub(crate) fn origin() -> String {
    imp::origin()
}

/// Hands `contents` to the system as a document named `filename`.
///
/// The one caller shape is a bearer-authenticated export the app already holds in memory:
/// pointing a link at the endpoint cannot work, because a plain navigation carries no
/// `Authorization` header.
///
/// # Errors
/// A **catalogue key**, not a sentence: resolved through the caller's translator.
pub(crate) async fn save_text_file(
    filename: &str,
    mime: &str,
    contents: &str,
) -> Result<(), &'static str> {
    imp::save_text_file(filename, mime, contents).await
}

/// Where [`download_url`] puts a file.
pub(crate) use imp::DownloadTarget;

/// Settles where a download named `suggested_name` goes, asking where the platform has to ask.
///
/// Called before the download's credential is minted, so the credential does not age, or go to
/// waste, while the reader is in a dialog.
///
/// # Errors
/// A **catalogue key**, as for [`save_text_file`].
pub(crate) async fn choose_download(suggested_name: &str) -> Result<DownloadTarget, &'static str> {
    imp::choose_download(suggested_name).await
}

/// Downloads `url`, whose path carries its own single-use credential, to `target`.
///
/// Never through this app's memory: what it points at can be gigabytes. `Ok` means the download
/// was handed to the browser (web) or is complete on disk (desktop).
///
/// # Errors
/// A **catalogue key**, as for [`save_text_file`].
pub(crate) async fn download_url(url: &str, target: &DownloadTarget) -> Result<(), &'static str> {
    imp::download_url(url, target).await
}

// ---------------------------------------------------------------------------------------------
// Server-sent events
// ---------------------------------------------------------------------------------------------

/// Opens an SSE subscription to `url`, delivering `(event name, data)` for every message whose
/// `event:` is one of `events`.
///
/// The name is carried alongside the payload because one stream can serve several: the console
/// takes `stats` and `runs` off a single connection, on their own cadences.
///
/// `url` carries a single-use ticket instead of the access token (see
/// [`crate::api::stream_url`]), so both implementations authenticate the same way and neither
/// needs to set a header. Returns `None` if the stream cannot be opened at all; the caller
/// treats that as an attempt that failed and backs off.
pub(crate) async fn subscribe(url: &str, events: &[&str]) -> Option<EventStream> {
    imp::subscribe(url, events).await
}

// ---------------------------------------------------------------------------------------------
// Other tabs, and waking up
// ---------------------------------------------------------------------------------------------

/// Identifies this tab in messages to the others; random per tab on web, constant on desktop.
pub(crate) fn tab_id() -> u64 {
    imp::tab_id()
}

/// Whether other instances of the app can hear [`tabs_post`]: a `BroadcastChannel` on web,
/// never on the single-instance desktop build.
pub(crate) fn tabs_supported() -> bool {
    imp::tabs_supported()
}

/// Sends `message` to every other tab of this origin. Silent where unsupported.
pub(crate) fn tabs_post(message: &str) {
    imp::tabs_post(message);
}

/// Runs `work` while no other tab of this origin runs work under the same `name`: a Web Lock on
/// web (an in-process lock where there is none), an in-process lock on the single-instance desktop
/// build.
pub(crate) async fn exclusive<T>(name: &str, work: impl std::future::Future<Output = T>) -> T {
    imp::exclusive(name, work).await
}

/// Subscribes to the other tabs' messages, or `None` where there are no other tabs.
///
/// Also delivers this tab's own posts made through [`tabs_post`], since those go out on a
/// separate channel instance; callers filter by [`tab_id`].
pub(crate) fn tabs_listen() -> Option<TabListener> {
    imp::tabs_listen()
}

/// Subscribes to the moments a token may have expired while nothing was running: the tab
/// becoming visible, the network returning, a page restored from the back-forward cache.
/// `None` where the platform offers no such events (desktop; see its implementation).
pub(crate) fn wake_events() -> Option<WakeEvents> {
    imp::wake_events()
}

// ---------------------------------------------------------------------------------------------
// The DPoP proof key
// ---------------------------------------------------------------------------------------------

/// The stored proof key, or `None` when there is none.
///
/// # Errors
/// [`tessera_client::KeyError::Malformed`] for an unreadable entry; others when the store fails.
///
/// Web: a non-extractable `WebCrypto` key in `IndexedDB`. Desktop: a P-256 key whose scalar is in
/// the OS credential store document beside the refresh cookie, written and cleared with it.
pub(crate) async fn dpop_key_load() -> Result<Option<DpopKey>, tessera_client::KeyError> {
    imp::dpop_key_load().await
}

/// A new proof key, stored where [`dpop_key_load`] finds it. Where it cannot be stored (a private
/// window without `IndexedDB`) it is still returned and lives as long as the tab.
///
/// # Errors
/// When no key can be made at all, for example without `WebCrypto` or randomness.
pub(crate) async fn dpop_key_create() -> Result<DpopKey, tessera_client::KeyError> {
    imp::dpop_key_create().await
}

/// Deletes the stored proof key. A failure is logged, not returned: the session it was bound to
/// has already ended, and the next sign-in replaces it.
pub(crate) async fn dpop_key_delete() {
    imp::dpop_key_delete().await;
}
