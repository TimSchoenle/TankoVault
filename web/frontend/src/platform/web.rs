//! Owns the browser implementation of [`crate::platform`], typed through `web-sys`.
//!
//! Read the module contract in `mod.rs` before adding anything here: in particular, why none of
//! this may be written as `document::eval`.

use dioxus::history::History;
use futures_util::StreamExt as _;
use wasm_bindgen::JsCast as _;

pub(crate) const REFRESH_CREDENTIAL_OUTLIVES_CLEAR: bool = true;

pub(crate) fn store_get(key: &str) -> Option<String> {
    storage()?.get_item(key).ok().flatten()
}

/// `key`'s value, or `Err` when the store cannot be read at all (blocked, or the read threw).
pub(crate) fn store_read(key: &str) -> Result<Option<String>, ()> {
    storage().ok_or(())?.get_item(key).map_err(|_| ())
}

pub(crate) fn store_set(key: &str, value: &str) {
    if let Some(storage) = storage() {
        let _ = storage.set_item(key, value);
    }
}

pub(crate) fn store_remove(key: &str) {
    if let Some(storage) = storage() {
        let _ = storage.remove_item(key);
    }
}

/// `window.localStorage`, if this browser exposes it to the document; a policy block and
/// "unset" both collapse to `None` here.
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

pub(crate) fn root_attribute(name: &str) -> Option<String> {
    root()?.get_attribute(name)
}

pub(crate) fn set_root_attribute(name: &str, value: &str) {
    if let Some(root) = root() {
        let _ = root.set_attribute(name, value);
    }
}

pub(crate) fn remove_root_attribute(name: &str) {
    if let Some(root) = root() {
        let _ = root.remove_attribute(name);
    }
}

/// The `<html>` element.
fn root() -> Option<web_sys::Element> {
    web_sys::window()?.document()?.document_element()
}

/// Sets the document's `lang` attribute directly instead of through an `HtmlElement` downcast.
pub(crate) fn set_document_language(tag: &str) {
    set_root_attribute("lang", tag);
}

pub(crate) fn set_document_title(title: &str) {
    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
        document.set_title(title);
    }
}

pub(crate) fn navigate_to(url: &str) {
    if let Some(window) = web_sys::window() {
        let _ = window.location().set_href(url);
    }
}

pub(crate) fn select_focused_text() {
    let Some(field) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.active_element())
        .and_then(|element| element.dyn_into::<web_sys::HtmlInputElement>().ok())
    else {
        return;
    };
    field.select();
}

/// The history provider the router is launched with: `dioxus-web`'s own, with one behaviour
/// taken out.
///
/// [`WebHistory`](dioxus::web::WebHistory) ends *every* navigation by scrolling the window back
/// to the top: a replace exactly as much as a push. That is right for a push and wrong for a
/// replace, because a replace is how a screen corrects its own address without navigating: the
/// moment Discover's second page of covers comes into view it records the position in `?at=`,
/// the window jumps to the top, the first page reports itself as the topmost one again, and `at`
/// is replaced straight back to nothing, so the reader cannot get past the first page. The
/// debounced filter boxes on the watchlist and in the console replace per keystroke for the same
/// reason and would pay the same price. Only the browser build is affected: the desktop
/// renderer routes through `MemoryHistory`, which has no scroll position to move.
pub(crate) fn history_provider() -> std::rc::Rc<dyn History> {
    std::rc::Rc::new(InPlaceHistory {
        inner: dioxus::web::WebHistory::default(),
    })
}

/// [`history_provider`]'s type. Everything is `WebHistory`'s except [`History::replace`].
struct InPlaceHistory {
    inner: dioxus::web::WebHistory,
}

impl History for InPlaceHistory {
    fn current_route(&self) -> String {
        self.inner.current_route()
    }

    fn current_prefix(&self) -> Option<String> {
        self.inner.current_prefix()
    }

    fn can_go_back(&self) -> bool {
        self.inner.can_go_back()
    }

    fn go_back(&self) {
        self.inner.go_back();
    }

    fn can_go_forward(&self) -> bool {
        self.inner.can_go_forward()
    }

    fn go_forward(&self) {
        self.inner.go_forward();
    }

    fn push(&self, route: String) {
        self.inner.push(route);
    }

    /// The current entry, re-addressed and left where it is.
    ///
    /// The `[x, y]` state shape is `WebHistory`'s and has to stay it: its own `popstate` handler
    /// reads the entry back to restore the scroll position on a back, and anything else there
    /// reads as "no position recorded".
    fn replace(&self, route: String) {
        let Some(window) = web_sys::window() else {
            return;
        };
        let Ok(history) = window.history() else {
            return;
        };
        let state = js_sys::Array::new();
        state.push(&wasm_bindgen::JsValue::from_f64(
            window.scroll_x().unwrap_or_default(),
        ));
        state.push(&wasm_bindgen::JsValue::from_f64(
            window.scroll_y().unwrap_or_default(),
        ));
        let url = full_path(self.inner.current_prefix().as_deref(), &route);
        let _ = history.replace_state_with_url(&state, "", Some(&url));
    }

    fn external(&self, url: String) -> bool {
        self.inner.external(url)
    }

    fn updater(&self, callback: std::sync::Arc<dyn Fn() + Send + Sync>) {
        self.inner.updater(callback);
    }

    fn include_prevent_default(&self) -> bool {
        self.inner.include_prevent_default()
    }
}

/// The URL a route addresses: the router speaks in prefix-less routes, so a deployment served
/// under a base path has it put back on here.
fn full_path(prefix: Option<&str>, route: &str) -> String {
    match prefix {
        Some(prefix) => format!("{prefix}{route}"),
        None => route.to_owned(),
    }
}

pub(crate) fn now_ms() -> f64 {
    js_sys::Date::now()
}

pub(crate) fn parse_timestamp_ms(text: &str) -> f64 {
    js_sys::Date::parse(text)
}

pub(crate) fn format_timestamp_iso(ms: f64) -> Option<String> {
    js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms))
        .to_iso_string()
        .as_string()
}

pub(crate) fn local_hour() -> u32 {
    js_sys::Date::new_0().get_hours()
}

pub(crate) async fn sleep_ms(ms: u32) {
    gloo_timers::future::TimeoutFuture::new(ms).await;
}

pub(crate) fn preferred_language() -> Option<String> {
    web_sys::window()?.navigator().language()
}

pub(crate) fn origin() -> String {
    // Unlike the browser's own `fetch`, reqwest rejects a relative URL with a builder error, so
    // this needs the concrete origin. An empty base outside a browser is the honest answer.
    web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .unwrap_or_default()
}

/// Built from a `Blob` + object URL + a synthetic anchor click, which is the only way to make a
/// browser save a document the app already holds in memory.
///
/// The object URL is revoked immediately after the click. The download has already been handed
/// to the browser at that point, and leaving it alive pins the blob for the lifetime of the
/// document, which, for a personal-data export, means keeping the reader's entire record in
/// memory until they navigate away.
#[expect(
    clippy::unused_async,
    reason = "the surface is async because the desktop side opens a file dialog; the browser \
              hands the download over synchronously"
)]
pub(crate) async fn save_text_file(
    filename: &str,
    mime: &str,
    contents: &str,
) -> Result<(), &'static str> {
    let failed = || "common.downloadRefused";

    let parts = js_sys::Array::new();
    parts.push(&wasm_bindgen::JsValue::from_str(contents));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob =
        web_sys::Blob::new_with_str_sequence_and_options(&parts, &options).map_err(|_| failed())?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| failed())?;

    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(failed)?;
    let anchor = document
        .create_element("a")
        .map_err(|_| failed())?
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .map_err(|_| failed())?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    anchor.click();

    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

/// The name the browser suggests; where it saves is its own business.
pub(crate) struct DownloadTarget(String);

#[expect(
    clippy::unused_async,
    reason = "the surface is async because the desktop side shows a dialog"
)]
pub(crate) async fn choose_download(suggested_name: &str) -> Result<DownloadTarget, &'static str> {
    Ok(DownloadTarget(suggested_name.to_owned()))
}

/// A native download: an anchor click the browser answers by streaming to disk itself.
///
/// Same-origin, so `download` is honoured and the served policy does not need to name anything.
/// `noreferrer`, because this page's address is no business of the download and the download's is
/// a credential.
#[expect(
    clippy::unused_async,
    reason = "the surface is async because the desktop side streams the file itself"
)]
pub(crate) async fn download_url(url: &str, target: &DownloadTarget) -> Result<(), &'static str> {
    let failed = || "common.downloadRefused";
    let anchor = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(failed)?
        .create_element("a")
        .map_err(|_| failed())?
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .map_err(|_| failed())?;
    anchor.set_href(url);
    anchor.set_download(&target.0);
    anchor
        .set_attribute("rel", "noreferrer")
        .map_err(|_| failed())?;
    anchor.click();
    Ok(())
}

/// An `EventSource` and the named subscriptions taken from it.
///
/// The source is held as well as the subscriptions because closing the connection is the
/// caller's job and a subscription does not own it.
pub(crate) struct EventStream {
    source: gloo_net::eventsource::futures::EventSource,
    /// Merged, not pumped in turn: the names arrive on their own cadences, and awaiting
    /// one at a time would stall the fast one behind the slow one's tick.
    events:
        futures_util::stream::SelectAll<gloo_net::eventsource::futures::EventSourceSubscription>,
}

impl EventStream {
    /// The next message as `(event name, data)`, or `None` once the stream ends.
    ///
    /// A transport error ends the stream instead of being reported: the ticket in the URL is
    /// spent, so `EventSource`'s own retry cannot succeed and the caller has to mint a new one.
    pub(crate) async fn next(&mut self) -> Option<(String, String)> {
        loop {
            let Ok((name, message)) = self.events.next().await? else {
                return None;
            };
            if let Some(text) = message.data().as_string() {
                return Some((name, text));
            }
        }
    }

    pub(crate) fn close(self) {
        self.source.close();
    }
}

#[expect(
    clippy::unused_async,
    reason = "the surface is async because the desktop side awaits the response headers; \
              `EventSource` connects in the background"
)]
pub(crate) async fn subscribe(url: &str, events: &[&str]) -> Option<EventStream> {
    let mut source = gloo_net::eventsource::futures::EventSource::new(url).ok()?;
    let mut merged = futures_util::stream::SelectAll::new();
    for event in events {
        let Ok(subscription) = source.subscribe(*event) else {
            source.close();
            return None;
        };
        merged.push(subscription);
    }
    Some(EventStream {
        source,
        events: merged,
    })
}

/// Values a browser callback pushes, awaited from inside the Dioxus runtime.
///
/// The callbacks below run outside that runtime, where touching a signal is not allowed, so they
/// only queue what happened and wake whichever task is waiting.
struct Inbox<T> {
    items: std::collections::VecDeque<T>,
    waker: Option<std::task::Waker>,
}

type SharedInbox<T> = std::rc::Rc<std::cell::RefCell<Inbox<T>>>;

fn inbox<T>() -> SharedInbox<T> {
    std::rc::Rc::new(std::cell::RefCell::new(Inbox {
        items: std::collections::VecDeque::new(),
        waker: None,
    }))
}

fn push<T>(inbox: &SharedInbox<T>, item: T) {
    let waker = {
        let mut inbox = inbox.borrow_mut();
        inbox.items.push_back(item);
        inbox.waker.take()
    };
    if let Some(waker) = waker {
        waker.wake();
    }
}

async fn pop<T>(inbox: &SharedInbox<T>) -> T {
    std::future::poll_fn(|cx| {
        let mut inbox = inbox.borrow_mut();
        if let Some(item) = inbox.items.pop_front() {
            std::task::Poll::Ready(item)
        } else {
            inbox.waker = Some(cx.waker().clone());
            std::task::Poll::Pending
        }
    })
    .await
}

thread_local! {
    static TAB_ID: u64 = random_tab_id();
    /// The instance this tab posts on. A channel never receives its own posts, so this one is
    /// kept apart from the listener's.
    static POSTER: Option<web_sys::BroadcastChannel> =
        web_sys::BroadcastChannel::new(tessera_client::CHANNEL).ok();
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`Math.random()` is in [0, 1), so the product is a non-negative integer below 2^53"
)]
fn random_tab_id() -> u64 {
    (js_sys::Math::random() * 9_007_199_254_740_992.0) as u64
}

pub(crate) fn tab_id() -> u64 {
    TAB_ID.with(|id| *id)
}

pub(crate) fn tabs_supported() -> bool {
    POSTER.with(Option::is_some)
}

pub(crate) fn tabs_post(message: &str) {
    POSTER.with(|poster| {
        if let Some(channel) = poster {
            let _ = channel.post_message(&wasm_bindgen::JsValue::from_str(message));
        }
    });
}

/// Runs `work` holding the origin-wide Web Lock `name`, so no other tab runs work under the same
/// name at the same time, and always under an in-tab lock as well: where the browser offers no Web
/// Locks or refuses the request, requests in this tab still never overlap, and across tabs the
/// refresh election and the server's rotation grace window are what remain. Failing closed
/// instead would leave such a browser unable to sign in at all.
///
/// Reached through `js_sys` because web-sys exposes `navigator.locks` only behind
/// `web_sys_unstable_apis`. The lock is held by a promise this tab resolves when `work` finishes
/// or the caller is dropped, before or after the grant, so a cancelled caller never strands it.
pub(crate) async fn exclusive<T>(name: &str, work: impl std::future::Future<Output = T>) -> T {
    // The in-tab lock always, the Web Lock inside it: a request that holds the Web Lock and one
    // whose Web Lock request was refused must still never overlap in this tab.
    super::local_lock::exclusive(name, across_tabs(name, work)).await
}

/// `work` under the Web Lock `name` where the browser grants it, else as it is.
async fn across_tabs<T>(name: &str, work: impl std::future::Future<Output = T>) -> T {
    let Some((granted, settled, release)) = request_lock(name) else {
        return work.await;
    };
    // Armed before the wait: a caller dropped while queued resolves the holding promise early, so
    // the lock is handed straight on when it is granted instead of held until the page unloads.
    let _held = Release(release);
    let granted = wasm_bindgen_futures::JsFuture::from(granted);
    let settled = wasm_bindgen_futures::JsFuture::from(settled);
    match futures_util::future::select(std::pin::pin!(granted), std::pin::pin!(settled)).await {
        futures_util::future::Either::Left((Ok(_), _)) => {}
        // The request settled (it was refused) before the lock was ever granted.
        _ => return work.await,
    }
    work.await
}

/// Resolves the promise that holds a Web Lock, when dropped.
struct Release(js_sys::Function);

impl Drop for Release {
    fn drop(&mut self) {
        let _ = self.0.call0(&wasm_bindgen::JsValue::NULL);
    }
}

/// Asks for the lock `name`: a promise resolved when it is granted, the request's own promise,
/// and the function that releases it.
fn request_lock(name: &str) -> Option<(js_sys::Promise, js_sys::Promise, js_sys::Function)> {
    let navigator = web_sys::window()?.navigator();
    let locks = js_sys::Reflect::get(&navigator, &"locks".into()).ok()?;
    if locks.is_undefined() || locks.is_null() {
        return None;
    }
    let request = js_sys::Reflect::get(&locks, &"request".into())
        .ok()?
        .dyn_into::<js_sys::Function>()
        .ok()?;
    let mut grant = None;
    let granted = js_sys::Promise::new(&mut |resolve, _| grant = Some(resolve));
    let mut release = None;
    let held = js_sys::Promise::new(&mut |resolve, _| release = Some(resolve));
    let (grant, release) = (grant?, release?);
    // Leaked only when the request is refused without ever calling it, which is rare and small.
    let callback = wasm_bindgen::closure::Closure::once_into_js(
        move |_lock: wasm_bindgen::JsValue| -> wasm_bindgen::JsValue {
            let _ = grant.call0(&wasm_bindgen::JsValue::NULL);
            held.into()
        },
    );
    let settled = request
        .call2(&locks, &wasm_bindgen::JsValue::from_str(name), &callback)
        .ok()?
        .dyn_into::<js_sys::Promise>()
        .ok()?;
    Some((granted, settled, release))
}

/// The other tabs' messages, from a `BroadcastChannel` of its own.
pub(crate) struct TabListener {
    channel: web_sys::BroadcastChannel,
    _on_message: wasm_bindgen::closure::Closure<dyn FnMut(web_sys::MessageEvent)>,
    inbox: SharedInbox<String>,
}

impl TabListener {
    pub(crate) async fn next(&mut self) -> String {
        pop(&self.inbox).await
    }
}

impl Drop for TabListener {
    fn drop(&mut self) {
        self.channel.set_onmessage(None);
        self.channel.close();
    }
}

pub(crate) fn tabs_listen() -> Option<TabListener> {
    let channel = web_sys::BroadcastChannel::new(tessera_client::CHANNEL).ok()?;
    let inbox = inbox();
    let sink = inbox.clone();
    let on_message = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::MessageEvent)>::new(
        move |event: web_sys::MessageEvent| {
            if let Some(text) = event.data().as_string() {
                push(&sink, text);
            }
        },
    );
    channel.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    Some(TabListener {
        channel,
        _on_message: on_message,
        inbox,
    })
}

/// The tab becoming visible again, the network returning, or a page restored from the
/// back-forward cache: each a moment the token may have expired unnoticed.
pub(crate) struct WakeEvents {
    window: web_sys::Window,
    document: web_sys::Document,
    on_visible: wasm_bindgen::closure::Closure<dyn FnMut()>,
    on_return: wasm_bindgen::closure::Closure<dyn FnMut()>,
    inbox: SharedInbox<()>,
}

const RETURN_EVENTS: [&str; 2] = ["online", "pageshow"];

impl WakeEvents {
    pub(crate) async fn next(&mut self) {
        pop(&self.inbox).await;
    }
}

impl Drop for WakeEvents {
    fn drop(&mut self) {
        let _ = self.document.remove_event_listener_with_callback(
            "visibilitychange",
            self.on_visible.as_ref().unchecked_ref(),
        );
        for event in RETURN_EVENTS {
            let _ = self.window.remove_event_listener_with_callback(
                event,
                self.on_return.as_ref().unchecked_ref(),
            );
        }
    }
}

pub(crate) fn wake_events() -> Option<WakeEvents> {
    let window = web_sys::window()?;
    let document = window.document()?;
    let inbox = inbox();

    let sink = inbox.clone();
    let watched = document.clone();
    let on_visible = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
        if watched.visibility_state() == web_sys::VisibilityState::Visible {
            push(&sink, ());
        }
    });
    let sink = inbox.clone();
    let on_return = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || push(&sink, ()));

    // Built before registering, so a failed registration still drops through `Drop`, which
    // detaches whatever was attached; a listener left behind would call a freed closure.
    let events = WakeEvents {
        window,
        document,
        on_visible,
        on_return,
        inbox,
    };
    events
        .document
        .add_event_listener_with_callback(
            "visibilitychange",
            events.on_visible.as_ref().unchecked_ref(),
        )
        .ok()?;
    for event in RETURN_EVENTS {
        events
            .window
            .add_event_listener_with_callback(event, events.on_return.as_ref().unchecked_ref())
            .ok()?;
    }
    Some(events)
}

pub(crate) type DpopKey = tessera_keys::WebKey;

pub(crate) async fn dpop_key_load() -> Result<Option<DpopKey>, tessera_client::KeyError> {
    DpopKey::load()
        .await
        .inspect_err(|error| tracing::warn!(%error, "the stored proof key could not be read"))
}

pub(crate) async fn dpop_key_create() -> Result<DpopKey, tessera_client::KeyError> {
    let key = DpopKey::generate().await?;
    match key.store_unless_present().await {
        Ok(None) => Ok(key),
        // Another tab stored one first; sharing it keeps both tabs' sessions on one key.
        Ok(Some(stored)) => Ok(stored),
        Err(error) => {
            tracing::warn!(%error, "the proof key could not be stored and lasts for this tab only");
            Ok(key)
        }
    }
}

pub(crate) async fn dpop_key_delete() {
    if let Err(error) = DpopKey::delete().await {
        tracing::warn!(%error, "the stored proof key could not be deleted");
    }
}

#[cfg(test)]
mod tests {
    use super::full_path;

    /// A replace builds its own URL here instead of going through `WebHistory`, and losing the
    /// deployment's base path is the way that goes wrong without anything failing: the address
    /// bar would read `/discover` under an app served from `/app`, and the reader would find out
    /// on the next reload.
    #[test]
    fn a_replace_keeps_the_deployment_prefix() {
        assert_eq!(full_path(None, "/discover?at=24"), "/discover?at=24");
        assert_eq!(
            full_path(Some("/app"), "/discover?at=24"),
            "/app/discover?at=24"
        );
    }
}
