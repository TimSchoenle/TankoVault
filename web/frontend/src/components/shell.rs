//! Owns the persistent app shell: left rail and top command bar, with the routed view in the
//! content area. Also owns the two background concerns that must outlive any single screen:
//! the silent token refresh and the live-notification subscription.

use crate::api;
use crate::components::{nav::Rail, topbar::TopBar, BottomTabs, Footer, UnreadBadge};
use crate::state::account_wall::{use_account_wall, Admission};
use crate::state::capabilities::use_capabilities;
use crate::state::use_session;
use crate::Route;
use dioxus::prelude::*;
use std::future::Future;
use tessera_client::{Backoff, Freshness, Mode, Refresher as _};

/// Poll cadence while signed out: there is no cookie to adopt yet, so we just check back.
const SIGNED_OUT_POLL_MS: u32 = 15_000;

/// How often the features are fetched regardless of any trigger: an operator's flag change
/// reaches an open tab within this, and a fetch that failed offline is retried. Until the live
/// stream carries `features` events this is the only path for the first; after, a backstop.
const FEATURES_POLL_MS: u32 = 300_000;

/// First delay before retrying a *transient* refresh failure.
const RETRY_BACKOFF_START_MS: u32 = 2_000;

/// Ceiling for the transient-failure backoff, so a prolonged outage settles into a steady,
/// low-frequency retry instead of growing unbounded.
const RETRY_BACKOFF_MAX_MS: u32 = 60_000;

#[component]
pub(crate) fn Shell() -> Element {
    use_token_refresh();
    use_features_sync();
    use_source_order_sync();
    use_unread_count();
    use_live_notifications();
    crate::state::branding::use_branding_sync();
    // Here instead of in each screen: the layout is the one component every route renders
    // through, so no route can be added without a title.
    crate::title::use_document_title();

    let i18n = crate::i18n::use_i18n();
    let route: Route = use_route();
    let walled_out = use_account_wall_redirect(&route);
    rsx! {
        // Above everything that links a legal document: the footer, the sheet, the register
        // form and `/legal/:slug` share its one index fetch.
        crate::state::legal::LegalRoot {
        div { class: "ik-app",
            // Skip link: without it, a keyboard reader re-tabs the ~10-stop rail on every route.
            a { class: "ik-skip", href: "#ik-content", {i18n.t("nav.skipToContent")} }
            Rail {}
            // `--measure` lands on `.ik-main`, not on the view root: the top bar and the footer
            // are siblings of the content, so a value set inside the content could not reach
            // them, and a chrome row measured differently from the list it acts on is the
            // defect this layout exists to fix.
            main { class: "ik-main", style: "--measure:{measure_for(&route)};",
                TopBar {}
                section { id: "ik-content", class: "ik-content",
                    // Withheld for the one render between deciding the reader may not be here
                    // and the router arriving at the sign-in screen. Mounting the view anyway
                    // would fire its fetches, every one of which the server refuses.
                    div { class: "ik-measure", if !walled_out { Outlet::<Route> {} } }
                }
                Footer { compact: is_compact(&route) }
            }
            // After `.ik-main`, not inside it: the bar is `position: fixed` at the viewport's
            // bottom edge below 820px and renders to nothing above it.
            BottomTabs {}
        }
        }
    }
}

/// Sends a signed-out visitor to the sign-in screen on a deployment that serves nobody else, and
/// report whether this render is one the reader may not see.
///
/// The client half of `accounts.required`. Only the server enforces it (every request is
/// refused with or without this), but a reader left staring at a screen of failed panels has no
/// way to tell a private deployment from a broken one, and no obvious way to the sign-in form.
///
/// Redirecting instead of rendering a "please sign in" card, because the wall is not about the
/// route: on a private deployment *no* address serves this reader, so leaving them on one is
/// leaving them somewhere that cannot ever load.
fn use_account_wall_redirect(route: &Route) -> bool {
    let session = use_session();
    let wall = use_account_wall();
    // No `is_settled` check here: the wall is only ever raised by a probe that already waited
    // for the boot-time refresh, so it cannot be up while "signed out" still means "we have not
    // looked yet".
    let walled_out = wall.is_up() && !session.is_authenticated() && !is_reachable_signed_out(route);

    use_effect(use_reactive!(|walled_out| {
        if walled_out {
            // `replace`, not `push`: the address the reader arrived at is one this deployment
            // has no signed-out answer for, so it does not belong in their history.
            navigator().replace(Route::Login {});
        }
    }));

    walled_out
}

/// The screens a signed-out visitor may still reach while the deployment is private.
///
/// The mirror of `is_sign_in_surface` in `services/api/src/account_gate.rs`, and it has to stay
/// one: a screen listed here whose data the server walls renders empty forever, and a screen
/// missing from here that the server *does* serve is one the reader is bounced away from. There
/// is no compile-time relationship between the two (`openapi.json` connects the workspaces, and
/// it carries routes, not screens), so the pairing is this comment and the tests below it.
fn is_reachable_signed_out(route: &Route) -> bool {
    matches!(
        route,
        Route::Login {}
            | Route::ForgotPassword {}
            | Route::ResetPassword { .. }
            | Route::VerifyEmail { .. }
            // Registering is the act of accepting the Terms, so the documents behind that link
            // have to open for someone who has not registered yet.
            | Route::Legal { .. }
            // Static, and where an erased reader is sent after their session ends.
            | Route::ErasureInProgress {}
    )
}

/// Whether this route gets the one-line footer instead of the five-column one.
///
/// The auth card and the console are both surfaces a full directory would outweigh: a 400px
/// sign-in card with three columns of links under it, an operator console that is an
/// application instead of a document. Chosen here instead of by the views so a route cannot
/// end up rendering two footers, which is what happened when the auth view supplied its own.
fn is_compact(route: &Route) -> bool {
    matches!(
        route,
        Route::Login {}
            | Route::VerifyEmail { .. }
            | Route::ForgotPassword {}
            | Route::ResetPassword { .. }
            | Route::Console {}
    )
}

/// The measured column width for a route (layout handoff §2.1).
///
/// A grid of covers and a paragraph of prose do not want the same width: the cover screens buy
/// three or four more covers per row, the ledgers stay scannable, and the panel/prose screens
/// stop stretching a 64ch paragraph across a 1600px column. `none` is a real `max-width`, which
/// is how the console keeps its full-bleed opt-out.
fn measure_for(route: &Route) -> &'static str {
    match route {
        Route::Home {} | Route::Discover { .. } | Route::Search { .. } => "1760px",
        Route::Account {}
        | Route::AccountSection { .. }
        | Route::AnilistCallback { .. }
        | Route::Legal { .. } => "1120px",
        Route::Console {} => "none",
        _ => "1600px",
    }
}

/// Keeps an access token in memory for as long as the tab is open (`docs/ARCHITECTURE.md` §17.4).
///
/// Runs once on boot (adopting a token from the httpOnly refresh cookie so a page reload
/// stays signed in), and then again shortly before each token expires.
///
/// The recurring half is not optional. Without it the in-memory token goes stale one token
/// lifetime after boot. Calls made through [`api::Api::call`] would still recover by refreshing
/// first, but [`api::Api::client`] callers would 401. The SSE stream is the exception: it
/// authenticates with a ticket it mints per attempt and drives its own reconnect (`crate::live`).
///
/// The wait is cut into short slices against the wall clock. A suspended laptop or a throttled
/// background tab stops timers, and one long sleep scheduled before that would fire late, long
/// after the token expired; a slice that ends after a sleep sees the expiry at once. Waking
/// events (the tab shown again, the network back) cut the wait short too.
///
/// Crucially, a *failed* refresh is not a sign-out. Only a genuine `401` (the refresh
/// session really is gone: expired past its 30-day window, rotated away, or reuse-revoked)
/// clears the session. Everything else (offline, DNS, timeout, 5xx, a server restart, a
/// laptop waking from sleep) is transient, the httpOnly cookie is still valid, and we retry
/// with exponential backoff. That distinction is what makes reloads and brief outages behave
/// like a normal site instead of bouncing the reader to the login screen.
fn use_token_refresh() {
    let session = use_session();
    let api = api::use_api();

    use_future(move || async move {
        let keeper = api.keeper();
        let refresher = keeper.refresher();
        let mut wake = crate::platform::wake_events();
        let mut backoff = Backoff::new(RETRY_BACKOFF_START_MS, RETRY_BACKOFF_MAX_MS);
        // Whether the boot-time adoption from the refresh cookie still owes a definitive answer.
        // A transient failure there keeps it owed and retried, instead of leaving a reader with a
        // valid cookie looking signed out until they reload.
        let mut adoption_owed = true;
        let at_boot = session.changes();
        loop {
            // A sign-in or sign-out answers the adoption: retrying it after a sign-out whose
            // logout failed would use the cookie left behind to sign the reader back in.
            if session.changes() != at_boot {
                adoption_owed = false;
            }
            let freshness = if adoption_owed {
                keeper.ensure_fresh(Mode::Adopt).await
            } else {
                if refresher.remaining_ms().is_none() {
                    // Signed out. Never refresh from here: a sign-out whose logout request
                    // failed would be undone by the cookie it left behind.
                    sleep_or_wake(SIGNED_OUT_POLL_MS, &mut wake).await;
                    continue;
                }
                until_due(refresher, &mut wake).await;
                keeper.ensure_fresh(Mode::IfNeeded).await
            };
            adoption_owed =
                adoption_still_owed(adoption_owed, session.changes() != at_boot, freshness);
            if freshness == Freshness::Transient {
                if *session.ready.peek() {
                    sleep_or_wake(backoff.next_delay(), &mut wake).await;
                }
            } else {
                backoff.reset();
            }
            // After the first answer either way, so the UI paints promptly even offline.
            if !*session.ready.peek() {
                session.mark_ready();
            }
        }
    });
}

/// Whether the boot-time adoption is still owed after an attempt answered `answer`: only a
/// transient failure keeps it, and only while no sign-in or sign-out has answered it instead.
fn adoption_still_owed(owed: bool, session_changed: bool, answer: Freshness) -> bool {
    owed && !session_changed && answer == Freshness::Transient
}

/// Longest single wait in [`until_due`]: how late a refresh can be after the system wakes.
const WAIT_SLICE_MS: f64 = 15_000.0;

/// Returns once the token is inside the refresh buffer, it is gone, or something woke the app.
async fn until_due(
    refresher: &api::SessionRefresher,
    wake: &mut Option<crate::platform::WakeEvents>,
) {
    while let Some(remaining) = refresher.remaining_ms() {
        let due_in = remaining - api::REFRESH_BUFFER_MS;
        if due_in <= 0.0 {
            return;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "positive and capped at `WAIT_SLICE_MS`, so it fits u32 exactly"
        )]
        let slice = due_in.min(WAIT_SLICE_MS).ceil() as u32;
        if sleep_or_wake(slice, wake).await {
            return;
        }
    }
}

/// Sleeps `ms`, returning early (with `true`) if the platform reports a wake.
async fn sleep_or_wake(ms: u32, wake: &mut Option<crate::platform::WakeEvents>) -> bool {
    let sleep = std::pin::pin!(crate::platform::sleep_ms(ms));
    let Some(events) = wake else {
        sleep.await;
        return false;
    };
    let next_wake = std::pin::pin!(events.next());
    matches!(
        futures_util::future::select(sleep, next_wake).await,
        futures_util::future::Either::Right(_)
    )
}

/// Keeps this deployment's enabled features current, and observes its admission policy.
///
/// Fetched on boot, sign-in, sign-out, wake, every [`FEATURES_POLL_MS`] and the live stream's
/// `features` event; not on a token renewal, which changes nothing it reads. Permissions need no fetch: they ride in the
/// token ([`crate::state::capabilities`]). A failed fetch keeps the previous answer, since an
/// unreachable server says nothing about which features are on.
///
/// While signed *out* the same call answers whether this deployment serves anonymous callers at
/// all: a deployment behind `accounts.required` refuses it with `account_required`, and that
/// refusal is the only channel that carries the answer. Held back until the session has
/// settled: before the boot-time silent refresh lands, "signed out" only means "we have not
/// looked yet", and probing then would raise the wall in front of a reader a moment away from
/// being signed in.
fn use_features_sync() {
    let session = use_session();
    let api = api::use_api();
    let capabilities = use_capabilities();
    let wall = use_account_wall();

    use_future(move || async move {
        let mut wake = crate::platform::wake_events();
        loop {
            next_features_trigger(
                wake.as_mut().map(crate::platform::WakeEvents::next),
                crate::platform::sleep_ms(FEATURES_POLL_MS),
            )
            .await;
            capabilities.refetch_features();
        }
    });

    use_resource(move || {
        let _wanted = capabilities.features_wanted();
        let signed_in = session.is_authenticated();
        let settled = session.is_settled();
        let client = api.client();
        async move {
            if !signed_in && !settled {
                return;
            }
            match client.features().send().await {
                Ok(response) => {
                    capabilities.set_features(response.into_inner().features);
                    // Signed in, an account is through the wall by definition; signed out, an
                    // answer at all means the deployment serves anonymous callers.
                    wall.set(if signed_in {
                        Admission::Unknown
                    } else {
                        Admission::Public
                    });
                }
                // A transport fault yields `None` and leaves the previous answer alone: an
                // unreachable server is not evidence of an admission policy.
                Err(error) if !signed_in => {
                    if let Some(admission) = api::admission(&error) {
                        wall.set(admission);
                    }
                }
                Err(_) => {}
            }
        }
    });
}

/// Resolves at the next wake or when `poll` elapses, whichever is first; on the poll alone where
/// the platform reports no wakes (desktop).
async fn next_features_trigger(
    wake: Option<impl Future<Output = ()>>,
    poll: impl Future<Output = ()>,
) {
    let poll = std::pin::pin!(poll);
    match wake {
        Some(wake) => {
            futures_util::future::select(std::pin::pin!(wake), poll).await;
        }
        None => poll.await,
    }
}

/// Keeps the cached global source order in step with the session.
///
/// Keyed on the signed-in account: the order is per reader, so a sign-out must not leave the
/// previous reader's preference shaping this one's links. A renewal changes nothing it reads.
fn use_source_order_sync() {
    let session = use_session();
    let api = api::use_api();
    let order = crate::state::source_order::use_source_order();

    use_resource(move || {
        let client = api.client();
        let signed_in = session.is_authenticated();
        async move {
            if !signed_in {
                order.clear();
                return;
            }
            match client.source_preferences().send().await {
                Ok(response) => order.set(
                    response
                        .into_inner()
                        .providers
                        .into_iter()
                        .map(|p| p.slug)
                        .collect(),
                ),
                Err(_) => order.clear(),
            }
        }
    });
}

/// Subscribes to the per-user SSE stream while signed in, keeping the rail's unread badge
/// current (`docs/ARCHITECTURE.md` §14, §17.4).
///
/// `use_resource` restarts when the signed-in account changes (dropping the previous
/// `EventSource` and closing its connection), so a sign-out tears the stream down and a sign-in
/// establishes it. A renewal does not restart it: the stream authenticates with a single-use
/// ticket [`crate::live::run`] mints for itself, so a fresh token changes nothing it holds,
/// and restarting it on every refresh would be a reconnect burst per reader per ~14 minutes.
fn use_live_notifications() {
    let session = use_session();
    let api = api::use_api();
    let badge = use_context::<UnreadBadge>();
    // Threaded in, not read inside the stream: the desktop build words its OS
    // notification through the catalogue, and `use_i18n` is a hook; it cannot be called from
    // inside a future that has already awaited.
    let i18n = crate::i18n::use_i18n();
    // Same reasoning as `i18n`: the toast names the deployment, and the lookup that resolves it
    // is a hook.
    let branding = crate::state::branding::use_branding();
    let capabilities = use_capabilities();

    use_resource(move || {
        let signed_in = session.is_authenticated();
        async move {
            if signed_in {
                crate::live::run(api, badge, i18n, branding, capabilities).await;
            }
        }
    });
}

/// Seeds the unread badge from the server, and re-seeds it on every token renewal.
///
/// The stream alone was not enough, and this is the defect that made the count "not always
/// load": the SSE stream only ever *pushes a change*. A reader who opens the app with unread
/// notifications and receives nothing new while the tab is open gets no push at all, so the
/// badge sat at its initial zero until they happened to visit `/notifications`, which is the one
/// screen that recounts. On a reload the same thing happened again.
///
/// Keyed on the token like the stream and the capability sync, so the count is fetched on
/// sign-in, on the boot-time silent refresh, and on each renewal: the cadence that also
/// repairs a badge the stream drifted away from during a disconnection.
///
/// `limit(1)`: the inbox-wide `unread` total is a field of the response, not something counted
/// from the rows, so there is no reason to transfer a page of them to read it. A failed fetch
/// deliberately leaves the previous count alone: the badge is a nicety, and blanking it on a
/// transient error would report "nothing unread", which is a specific and wrong claim.
fn use_unread_count() {
    let session = use_session();
    let api = api::use_api();
    let badge = use_context::<UnreadBadge>();

    use_resource(move || {
        // Tracked on purpose: renewal is what repairs a badge the stream drifted from.
        let _renewal = session.token.read();
        let client = api.client();
        let signed_in = session.is_authenticated();
        let mut count = badge.0;
        async move {
            if !signed_in {
                count.set(0);
                return;
            }
            if let Ok(response) = client.notifications().limit(1).offset(0).send().await {
                count.set(response.into_inner().unread);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::next_features_trigger;
    use futures_util::future::{pending, ready};
    use futures_util::FutureExt as _;

    /// The bug the review caught: with no `features` event from the server, features were
    /// refetched only on a wake, so an operator's flag change never reached an open tab, a
    /// fetch that failed offline was never retried, and on desktop (which reports no wakes)
    /// nothing refetched at all. The poll must fire on its own.
    #[test]
    fn the_features_poll_fires_with_or_without_a_wake() {
        assert_eq!(
            next_features_trigger(None::<std::future::Pending<()>>, ready(())).now_or_never(),
            Some(()),
            "no wake source: the poll alone triggers"
        );
        assert_eq!(
            next_features_trigger(Some(pending()), ready(())).now_or_never(),
            Some(()),
            "a wake that never comes does not hold the poll back"
        );
        assert_eq!(
            next_features_trigger(Some(ready(())), pending()).now_or_never(),
            Some(()),
            "a wake triggers before the poll"
        );
        assert_eq!(
            next_features_trigger(Some(pending::<()>()), pending()).now_or_never(),
            None
        );
    }

    use super::{adoption_still_owed, is_reachable_signed_out, Route};
    use crate::views::{
        ConsoleQuery, DiscoverQuery, NotificationsQuery, SearchQuery, WatchlistQuery,
    };
    use tessera_client::Freshness;

    /// The review caught it: a boot adoption that failed transiently must be retried, or a reader
    /// with a valid cookie looks signed out until they reload; and a sign-out in between must
    /// stop the retry, or the cookie a failed logout left behind signs them back in.
    #[test]
    fn only_a_transient_failure_keeps_the_boot_adoption_owed() {
        assert!(adoption_still_owed(true, false, Freshness::Transient));
        assert!(!adoption_still_owed(true, true, Freshness::Transient));
        for answer in [
            Freshness::Current,
            Freshness::Refreshed,
            Freshness::SignedOut,
        ] {
            assert!(!adoption_still_owed(true, false, answer));
        }
        assert!(!adoption_still_owed(false, false, Freshness::Transient));
    }

    /// Every screen the API's `account_gate` also lets through, so a private deployment still
    /// has a way in. A screen dropped from this list is a reader bounced off the very form they
    /// were sent a link to: the password reset and the email confirmation both arrive by email
    /// at an address whose owner is, by definition, signed out.
    #[test]
    fn the_way_in_is_reachable_signed_out() {
        for route in [
            Route::Login {},
            Route::ForgotPassword {},
            Route::ResetPassword {
                token: "t".to_owned(),
            },
            Route::VerifyEmail {
                token: "t".to_owned(),
            },
            Route::Legal {
                slug: "terms".to_owned(),
            },
        ] {
            assert!(
                is_reachable_signed_out(&route),
                "{route} is part of getting an account and must survive the wall"
            );
        }
    }

    /// The inverse leg: a predicate that answered `true` too readily would leave every screen
    /// mounted, each one fetching data the server refuses, on a deployment whose whole point is
    /// that it serves none of it.
    #[test]
    fn everything_a_reader_comes_for_is_behind_the_wall() {
        for route in [
            Route::Home {},
            Route::Discover {
                query: DiscoverQuery::default(),
            },
            Route::Search {
                query: SearchQuery::default(),
            },
            Route::Series {
                id: "id".to_owned(),
            },
            Route::Watchlist {
                query: WatchlistQuery::default(),
            },
            Route::Notifications {
                query: NotificationsQuery::default(),
            },
            Route::Account {},
            Route::Console {},
            Route::NotFound {
                segments: Vec::new(),
            },
        ] {
            assert!(
                !is_reachable_signed_out(&route),
                "{route} must not be reachable on a deployment that requires an account"
            );
        }
    }

    /// `ConsoleQuery` is in scope for the operator route above; naming it keeps the import
    /// honest if that list ever changes.
    #[test]
    fn the_console_section_is_behind_the_wall_too() {
        assert!(!is_reachable_signed_out(&Route::ConsoleSection {
            entity: crate::views::ConsoleEntity::Overview,
            query: ConsoleQuery::fresh(),
        }));
    }
}
