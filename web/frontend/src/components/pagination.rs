//! Owns the offset pagination: the server-window arithmetic, and the pagers built on it. The
//! page-number window itself is the kit's (`inkstone_ui::page_window`).
//!
//! [`Window`] is the shared arithmetic; its failure mode is invisible until someone notices a
//! page they cannot reach.

use crate::i18n::use_i18n;
use dioxus::prelude::*;
use inkstone_ui::{Button, Pager, PagerLabels, Size};
/// One page of an offset-paginated list, as the three counts the arithmetic needs.
///
/// `page_len` is what the **server** returned for this window. It is deliberately not "the
/// number of rows on screen": a screen that filters the page client-side has fewer rows than
/// the server sent, and using that count here is what made Next lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Window {
    /// Rows skipped before this page.
    pub(crate) offset: i64,
    /// Rows the server returned for this page.
    pub(crate) page_len: i64,
    /// Rows in the whole collection, per the server.
    pub(crate) total: i64,
}

impl Window {
    /// Whether an earlier page exists.
    pub(crate) fn has_prev(self) -> bool {
        self.offset > 0
    }

    /// Whether a later page exists.
    pub(crate) fn has_next(self) -> bool {
        self.offset + self.page_len < self.total
    }

    /// The 1-based index of this page's first row, or 0 when the page is empty.
    pub(crate) fn first(self) -> i64 {
        if self.page_len == 0 {
            0
        } else {
            self.offset + 1
        }
    }

    /// The 1-based index of this page's last row.
    pub(crate) fn last(self) -> i64 {
        self.offset + self.page_len
    }
}

/// The full pager: the kit's [`inkstone_ui::Pager`] with this app's words.
#[component]
pub(crate) fn Pagination(page: Signal<usize>, pages: usize, has_next: bool) -> Element {
    let i18n = use_i18n();
    let mut page = page;
    let labels = PagerLabels {
        nav: i18n.t("discover.page.label"),
        prev: i18n.t("discover.page.prev"),
        next: i18n.t("discover.page.next"),
        jump: Some(i18n.t("discover.page.goTo")),
        of_total: i18n.args("discover.page.ofTotal", &[("pages", &pages.to_string())]),
        go: i18n.t("discover.page.go"),
    };
    rsx! {
        Pager {
            page: *page.read(),
            pages,
            has_next,
            labels,
            jump_id: "tv-page-jump",
            on_page: move |next| page.set(next),
        }
    }
}

/// The console list footer's pager: a range sentence and prev/next, sized for a 328px column.
///
/// `page` is a 0-based page index; `window` describes what the server returned for it.
#[component]
pub(crate) fn CompactPager(
    /// Controlled: the console's page lives in the URL, so the caller owns it.
    page: i64,
    window: Window,
    on_page: EventHandler<i64>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        div { class: "ik-cons-foot",
            span {
                {
                    i18n.args(
                        "console.users.range",
                        &[
                            ("first", &window.first().to_string()),
                            ("last", &window.last().to_string()),
                            ("total", &crate::util::thousands(window.total)),
                        ],
                    )
                }
            }
            span { class: "hint", style: "display:flex;gap:6px;",
                Button {
                    size: Size::Xs,
                    disabled: !window.has_prev(),
                    on_click: move |_| on_page.call(page - 1),
                    {i18n.t("common.previous")}
                }
                Button {
                    size: Size::Xs,
                    disabled: !window.has_next(),
                    on_click: move |_| on_page.call(page + 1),
                    {i18n.t("common.next")}
                }
            }
        }
    }
}

/// [`CompactPager`] for an endpoint that reports no total: the caller's sentence and prev/next,
/// with `has_next` from whatever probe the caller made.
#[component]
pub(crate) fn SeekPager(
    /// Controlled, as for [`CompactPager`].
    page: i64,
    has_next: bool,
    summary: String,
    on_page: EventHandler<i64>,
) -> Element {
    let i18n = use_i18n();
    rsx! {
        div { class: "ik-cons-foot",
            span { "{summary}" }
            span { class: "hint", style: "display:flex;gap:6px;",
                Button {
                    size: Size::Xs,
                    disabled: page <= 0,
                    on_click: move |_| on_page.call(page - 1),
                    {i18n.t("common.previous")}
                }
                Button {
                    size: Size::Xs,
                    disabled: !has_next,
                    on_click: move |_| on_page.call(page + 1),
                    {i18n.t("common.next")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bug this pins: the console directory passed the *filtered* row
    /// count as `page_len`, so switching on a chip that hid rows shrank the left-hand side and
    /// left Next enabled on the last page, and the range sentence reported a client-side count
    /// against a server-side total.
    #[test]
    fn next_follows_the_server_page_length_not_the_visible_rows() {
        // The server returned a full page of 25 out of 60; two later pages exist.
        let full = Window {
            offset: 0,
            page_len: 25,
            total: 60,
        };
        assert!(full.has_next());
        assert!(!full.has_prev());
        assert_eq!((full.first(), full.last()), (1, 25));

        // The last page: the window ends exactly at the total, so there is nothing after it.
        let tail = Window {
            offset: 50,
            page_len: 10,
            total: 60,
        };
        assert!(!tail.has_next());
        assert!(tail.has_prev());
        assert_eq!((tail.first(), tail.last()), (51, 60));
    }

    #[test]
    fn an_empty_collection_reports_a_zero_range() {
        let empty = Window {
            offset: 0,
            page_len: 0,
            total: 0,
        };
        assert_eq!((empty.first(), empty.last()), (0, 0));
        assert!(!empty.has_next());
        assert!(!empty.has_prev());
    }
}
