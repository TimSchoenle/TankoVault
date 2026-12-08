//! Owns the routed screens (`docs/ARCHITECTURE.md` §17.2). Each is a Dioxus component named to
//! match a `Route` variant in `main.rs`.

mod account;
mod auth;
// Not a route: it renders instead of the router until a server is chosen. Desktop only: the
// web build is served by the API it talks to and has nothing to ask.
#[cfg(feature = "desktop")]
pub(crate) mod connect;
mod console;
mod discover;
mod erasure;
mod home;
mod kit;
mod legal;
mod licenses;
// `pub(crate)` for one function: `crate::live` reuses this screen's payload-to-sentence logic
// for the OS notification, instead of growing a second reading of the same free-form JSON.
pub(crate) mod notifications;
mod password;
mod recommendations;
mod search;
mod series;
mod watchlist;

pub(crate) use account::{Account, AccountPanel, AccountSection, AnilistCallback};
pub(crate) use auth::{Login, VerifyEmail};
#[cfg(feature = "desktop")]
pub(crate) use connect::ConnectServer;
pub(crate) use console::{Console, ConsoleEntity, ConsoleQuery, ConsoleSection};
pub(crate) use discover::{Discover, DiscoverQuery};
pub(crate) use erasure::ErasureInProgress;
pub(crate) use home::Home;
pub(crate) use kit::KitGallery;
pub(crate) use legal::Legal;
pub(crate) use licenses::Licenses;
pub(crate) use notifications::{Notifications, NotificationsQuery};
pub(crate) use password::{ForgotPassword, ResetPassword};
pub(crate) use recommendations::Recommendations;
pub(crate) use search::{Search, SearchQuery};
pub(crate) use series::Series;
pub(crate) use watchlist::{Watchlist, WatchlistQuery};

use dioxus::prelude::*;
use inkstone_ui::{button_class, EmptyBox, Size, Tone};
/// Catch-all 404 (`docs/ARCHITECTURE.md` §17.3: error states name what failed).
#[component]
pub(crate) fn NotFound(segments: Vec<String>) -> Element {
    let i18n = crate::i18n::use_i18n();
    let path = segments.join("/");
    rsx! {
        h1 { class: "ik-page-title", {i18n.t("notFound.title")} }
        EmptyBox {
            message: i18n.args("notFound.body", &[("path", &format!("/{path}"))]),
            action: rsx! {
                Link { to: crate::Route::Home {}, class: button_class(Tone::Primary, Size::Md, false), {i18n.t("notFound.back")} }
            },
        }
    }
}
