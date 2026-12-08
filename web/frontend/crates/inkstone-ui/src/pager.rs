//! Owns page navigation: the collapsed window of page numbers and the control drawn from it.

use crate::skin::{use_skin, Flag, Part, Variant};
use dioxus::prelude::*;

/// The page indices to draw around `current` (0-based), `None` standing for an ellipsis.
///
/// Keeps the first and last page reachable and fills a one-page gap with the page itself, so a
/// long run does not cost a button per page and no ellipsis hides a single page.
#[must_use]
pub fn page_window(current: usize, pages: usize) -> Vec<Option<usize>> {
    if pages == 0 {
        return Vec::new();
    }
    if pages <= 7 {
        return (0..pages).map(Some).collect();
    }
    let last = pages - 1;
    let current = current.min(last);
    let mut keep = vec![0, last, current];
    if current > 0 {
        keep.push(current - 1);
    }
    if current < last {
        keep.push(current + 1);
    }
    keep.sort_unstable();
    keep.dedup();

    let mut out = Vec::with_capacity(keep.len() + 2);
    let mut previous: Option<usize> = None;
    for page in keep {
        match previous {
            Some(before) if page == before + 2 => out.push(Some(before + 1)),
            Some(before) if page > before + 1 => out.push(None),
            _ => {}
        }
        out.push(Some(page));
        previous = Some(page);
    }
    out
}

/// The text a [`Pager`] shows. The kit has no i18n runtime, so the host supplies every word.
#[derive(Clone, PartialEq, Debug)]
pub struct PagerLabels {
    /// The navigation landmark's accessible name.
    pub nav: String,
    /// The previous-page button.
    pub prev: String,
    /// The next-page button.
    pub next: String,
    /// The jump box's label. The box is drawn only when this is set and there is more than one
    /// page.
    pub jump: Option<String>,
    /// The text after the jump box, such as "of 12".
    pub of_total: String,
    /// The jump box's submit button.
    pub go: String,
}

/// Previous and next, a collapsed window of page numbers, and an optional jump box.
///
/// Controlled: `page` is 0-based and owned by the caller, which hears every move through
/// `on_page`. `has_next` lets an endpoint that reports more rows than its page count (a total
/// still growing) keep Next enabled on what looks like the last page.
#[component]
pub fn Pager(
    page: usize,
    pages: usize,
    #[props(default = false)] has_next: bool,
    labels: PagerLabels,
    on_page: EventHandler<usize>,
    /// Distinguishes the jump box when two pagers share a screen.
    #[props(default = "ik-pager-jump".to_owned())]
    jump_id: String,
) -> Element {
    let skin = use_skin();
    let mut jump = use_signal(String::new);
    let last = pages.saturating_sub(1);
    let mut submit = move |()| {
        if let Ok(typed) = jump.read().trim().parse::<usize>() {
            if typed >= 1 {
                on_page.call((typed - 1).min(last));
            }
        }
        jump.set(String::new());
    };
    let page_class = skin.class(Part::PagerPage, &[]);
    rsx! {
        nav { class: skin.class(Part::Pager, &[]), "aria-label": "{labels.nav}",
            button {
                class: page_class.clone(),
                r#type: "button",
                disabled: page == 0,
                onclick: move |_| on_page.call(page.saturating_sub(1)),
                "{labels.prev}"
            }
            for slot in page_window(page, pages) {
                match slot {
                    Some(index) => rsx! {
                        button {
                            class: skin.class(Part::PagerPage, &[Variant::flag(index == page, Flag::Active)]),
                            r#type: "button",
                            "aria-current": if index == page { "page" } else { "false" },
                            onclick: move |_| on_page.call(index),
                            "{index + 1}"
                        }
                    },
                    None => rsx! {
                        span { class: skin.class(Part::PagerGap, &[]), "aria-hidden": "true", "…" }
                    },
                }
            }
            button {
                class: page_class.clone(),
                r#type: "button",
                disabled: !has_next && page + 1 >= pages,
                onclick: move |_| on_page.call(page + 1),
                "{labels.next}"
            }
            if let (Some(jump_label), true) = (labels.jump.clone(), pages > 1) {
                div { class: skin.class(Part::PagerJump, &[]),
                    label { r#for: "{jump_id}", "{jump_label}" }
                    input {
                        id: "{jump_id}",
                        r#type: "number",
                        min: "1",
                        max: "{pages}",
                        value: "{jump.read()}",
                        placeholder: "{page + 1}",
                        oninput: move |event| jump.set(event.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Enter {
                                submit(());
                            }
                        },
                    }
                    "{labels.of_total}"
                    button {
                        class: page_class.clone(),
                        r#type: "button",
                        onclick: move |_| submit(()),
                        "{labels.go}"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::page_window;

    #[test]
    fn short_runs_list_every_page() {
        assert_eq!(
            page_window(2, 5),
            vec![Some(0), Some(1), Some(2), Some(3), Some(4)]
        );
    }

    #[test]
    fn long_runs_collapse_around_the_current_page() {
        assert_eq!(
            page_window(10, 30),
            vec![Some(0), None, Some(9), Some(10), Some(11), None, Some(29)]
        );
    }

    /// A one-page gap costs the same width as an ellipsis, so it renders as the page itself:
    /// an ellipsis hiding a single reachable page is strictly worse than the page.
    #[test]
    fn single_page_gaps_render_as_the_page() {
        assert_eq!(
            page_window(2, 8),
            vec![Some(0), Some(1), Some(2), Some(3), None, Some(7)]
        );
    }

    #[test]
    fn no_pages_renders_nothing() {
        assert_eq!(page_window(0, 0), Vec::<Option<usize>>::new());
    }

    /// A current page past the end (a stale URL after rows were deleted) clamps to the last page
    /// instead of drawing pages that do not exist.
    #[test]
    fn a_page_past_the_end_clamps() {
        assert_eq!(page_window(40, 10), vec![Some(0), None, Some(8), Some(9)]);
    }
}
