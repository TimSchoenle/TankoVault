//! Owns the class vocabulary, behind a trait.
//!
//! No component in this crate contains a class name. Each one names a [`Part`] and the
//! [`Variant`]s that apply to it, and a [`Skin`] decides what that renders as. [`Inkstone`] is
//! the default and produces the `ik-*` classes `styles/inkstone.css` defines; a consumer that
//! installs its own reaches an entirely different design system without forking a component.
//!
//! # Why a trait instead of a prefix
//!
//! A prefix only reaches vocabularies shaped like this one. The interesting targets are not:
//! Bootstrap repeats the base in every modifier, and a utility framework has no base at all;
//! its "button" is a dozen atoms and its tone is two more. Both fall out of [`Skin::part`] +
//! [`Skin::modifier`] + [`Skin::join`] without either being a special case.
//!
//! Do not write literal utility class names in these comments as examples. Tailwind's scanner
//! reads this file (it is under an `@source` glob, which is what keeps the `ik-*` names alive),
//! and it cannot tell a comment from markup, so an illustrative `bg-…` emits a real rule into
//! the shipped stylesheet.

use crate::tone::{Align, Gap, Justify, Size, Tone};
use dioxus::prelude::*;
use std::sync::Arc;

/// An element the kit renders, named by what it is instead of by what it is called.
///
/// The set is closed on purpose: it is the kit's whole surface, so a [`Skin`] that handles every
/// variant is provably complete. Adding a component here means adding a `Part`, which makes
/// every existing skin fail to compile until it has an answer: that is the point.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[non_exhaustive]
pub enum Part {
    // Controls
    /// A button with a text label.
    Button,
    /// A square button that carries only a glyph.
    IconButton,
    /// A single-line text input.
    Input,
    /// A drop-down select.
    Select,
    /// A range slider.
    Range,
    /// A checkbox.
    Checkbox,
    /// A labelled form field: its label, control, hint and error.
    Field,
    /// The label of a [`Part::Field`].
    FieldLabel,
    /// The help text under a field's control.
    FieldHint,
    /// The validation message under a field's control.
    FieldError,
    /// A segmented control: a row of mutually exclusive choices.
    Seg,
    /// One choice in a [`Part::Seg`].
    SegItem,
    /// A labelled slider with its current value.
    SliderRow,
    /// The label of a [`Part::SliderRow`].
    SliderLabel,
    /// The current value shown in a [`Part::SliderRow`].
    SliderValue,
    /// A search box: its glyph, input and hit count.
    SearchField,
    /// The glyph inside a [`Part::SearchField`].
    SearchIcon,
    /// The text input inside a [`Part::SearchField`].
    SearchInput,
    /// The hit count inside a [`Part::SearchField`].
    SearchHits,
    // Status
    /// A compact label for a status or category.
    Pill,
    /// A toggleable filter token.
    Chip,
    /// A dot that shows a state by its colour.
    StatusDot,
    // Layout
    /// A horizontal flex line.
    Row,
    /// A vertical flex column.
    Stack,
    /// A bordered block of content.
    Tile,
    /// A bordered region with a head and a body.
    Panel,
    /// The heading line of a [`Part::Panel`].
    PanelHead,
    /// The trailing controls of a [`Part::PanelHead`].
    PanelHeadEnd,
    /// A titled region of a page.
    Section,
    /// The heading line of a [`Part::Section`].
    SectionHead,
    /// The trailing controls of a [`Part::SectionHead`].
    SectionHeadEnd,
    /// The title in a [`Part::SectionHead`].
    SectionLabel,
    /// A two-column list of keys and values.
    DefinitionList,
    /// A key in a [`Part::DefinitionList`].
    DefinitionKey,
    /// A horizontal rule between regions.
    Divider,
    // Data
    /// The container that bounds and scrolls a [`Part::Table`].
    TableWrap,
    /// A data table.
    Table,
    /// A table cell holding a number, aligned for comparison.
    NumericCell,
    /// Text that screen readers announce and the page does not show.
    VisuallyHidden,
    // Feedback
    /// A placeholder block shown while content loads.
    Skeleton,
    /// A placeholder line in a loading list.
    SkeletonRow,
    /// A grid of placeholder cards.
    SkeletonGrid,
    /// One placeholder card in a [`Part::SkeletonGrid`].
    SkeletonCard,
    /// The cover image placeholder in a [`Part::SkeletonCard`].
    SkeletonCover,
    /// The text placeholder in a [`Part::SkeletonCard`].
    SkeletonCardBody,
    /// The message shown when loaded content has no entries.
    Empty,
    /// The box shown when content failed to load, with a retry control.
    Error,
    /// A one-line inline failure, for a panel too small for a [`Part::Error`].
    ErrorLine,
    /// A one-line report of an action's success or failure.
    Outcome,
    /// A tinted message bar: a failure, a warning, a note or a confirmation.
    Callout,
    /// The text column of a [`Part::Callout`], beside its dismiss control.
    CalloutBody,
    /// The bold heading of a [`Part::Callout`].
    CalloutTitle,
    /// The buttons under a [`Part::Callout`]'s message.
    CalloutActions,
    /// The close control at the trailing edge of a [`Part::Callout`].
    CalloutDismiss,
    /// A muted caption under a control or heading.
    Hint,
    // Overlay
    /// The backdrop behind a [`Part::Modal`].
    ModalScrim,
    /// A dialog over the page.
    Modal,
    /// The title line of a [`Part::Modal`].
    ModalHead,
    /// The explanatory text under a modal's title.
    ModalIntro,
    /// The content of a [`Part::Modal`].
    ModalBody,
    /// The action line of a [`Part::Modal`].
    ModalFoot,
    // Navigation
    /// A tab strip.
    Tabs,
    /// The container that scrolls an overflowing [`Part::Tabs`].
    TabsScroll,
    /// One tab in a [`Part::Tabs`].
    Tab,
    /// The count beside a tab's label.
    TabCount,
    /// A row of page numbers with previous and next.
    Pager,
    /// One page number, or previous or next, in a [`Part::Pager`].
    PagerPage,
    /// The ellipsis standing for skipped pages in a [`Part::Pager`].
    PagerGap,
    /// The jump-to-page box at the end of a [`Part::Pager`].
    PagerJump,
    // Controls, continued
    /// An on/off switch.
    Switch,
    // Status, continued
    /// A count on a solid fill.
    Badge,
    /// A person's initial or picture in a disc.
    Avatar,
    // Data display
    /// A progress or proportion track.
    Meter,
    /// One filled run inside a [`Part::Meter`].
    MeterFill,
    /// The grid that lays out [`Part::StatTile`]s.
    StatGrid,
    /// A headline number with its label.
    StatTile,
    /// The label above a [`Part::StatValue`].
    StatLabel,
    /// The number in a [`Part::StatTile`].
    StatValue,
    /// The supporting line under a [`Part::StatValue`].
    StatSub,
    /// A screen's header row.
    PageHead,
    /// The title block in a [`Part::PageHead`].
    PageHeadText,
    /// A screen's `h1`.
    PageTitle,
    /// The small uppercase line above a title.
    Kicker,
    /// A connection or freshness pill.
    Live,
    /// The dot in a [`Part::Live`] pill.
    LiveDot,
    /// A run-state ring.
    Ring,
    /// Preformatted or editable monospace text.
    CodeBlock,
    /// The frame holding a [`Part::CodeBlock`] and its action.
    CodeBlockWrap,
    /// The action above a [`Part::CodeBlock`].
    CodeBlockAction,
    // Overlays and navigation
    /// An anchored popover list of actions.
    Menu,
    /// One action in a [`Part::Menu`].
    MenuItem,
    /// The wrapper that draws a rule above a [`Part::MenuItem`].
    MenuGroup,
    /// The transparent layer that closes a popover on an outside click.
    MenuCatch,
    /// The dimmed layer under a [`Part::Sheet`].
    SheetScrim,
    /// A panel of controls over the page.
    Sheet,
    /// The drag-handle mark atop a bottom [`Part::Sheet`].
    SheetGrip,
    /// The title row of a [`Part::Sheet`].
    SheetBar,
    /// The close button in a [`Part::SheetBar`].
    SheetClose,
    /// The frame around a screen's destructive actions.
    DangerZone,
    /// One unarmed action in a [`Part::DangerZone`].
    DangerRow,
    /// The text block of a [`Part::DangerRow`] or [`Part::InlineConfirm`].
    DangerRowText,
    /// An irreversible action, on the tinted ground.
    DangerGrave,
    /// An armed reversible action.
    InlineConfirm,
    /// A destructive action's name.
    ConfirmTitle,
    /// A destructive action's consequence.
    ConfirmBody,
    /// The type-to-confirm line.
    ConfirmRow,
    /// The words before the identifier to type.
    ConfirmPrompt,
    /// The identifier to type.
    ConfirmExpect,
    /// The box the identifier is typed into.
    ConfirmInput,
    /// A breadcrumb trail.
    Breadcrumbs,
    /// One step of a [`Part::Breadcrumbs`] trail.
    Crumb,
    /// A vertical event log.
    Timeline,
    /// One event in a [`Part::Timeline`].
    TimelineEntry,
    /// What happened, in a [`Part::TimelineEntry`].
    TimelineWhat,
    /// A horizontal strip of selectable points.
    PointStrip,
    /// The line the points of a [`Part::PointStrip`] sit on.
    PointTrack,
    /// One point of a [`Part::PointStrip`].
    Point,
    /// The labels under the ends of a [`Part::PointStrip`].
    PointEnds,
    // Shell and composites
    /// The frame of an app: rail beside the main column.
    AppShell,
    /// The main column of a [`Part::AppShell`].
    AppMain,
    /// The content landmark of a [`Part::AppShell`].
    AppContent,
    /// The skip-to-content link, off screen until focused.
    SkipLink,
    /// A cover image.
    CoverArt,
    /// What stands in for a missing cover image.
    CoverFallback,
    /// A cover card's outer element.
    CoverCard,
    /// The artwork box of a cover card, which its badge is pinned to.
    CoverWrap,
    /// The text block of a cover card.
    CoverCardBody,
    /// A cover card's title, clamped to two lines.
    CoverTitle,
    /// A tooltip's trigger wrapper.
    Tooltip,
    /// The text of a [`Part::Tooltip`].
    TooltipBubble,
    /// The fixed corner toasts stack in.
    ToastRegion,
    /// One transient note.
    Toast,
    /// The text of a [`Part::Toast`].
    ToastBody,
    /// The dismiss button of a [`Part::Toast`].
    ToastDismiss,
    /// An A to Z jump bar.
    AlphaIndex,
    /// One letter of a [`Part::AlphaIndex`].
    AlphaLetter,
    /// The heading of one letter's section.
    AlphaDivider,
    // Typography
    /// Text in the monospace face.
    Mono,
}

/// A boolean state a part can be in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[non_exhaustive]
pub enum Flag {
    /// Fills its container.
    Block,
    /// Wraps onto more lines.
    Wrap,
    /// Takes the free space in a flex line.
    Grow,
    /// The lit one of a set.
    Active,
    /// The chosen one of a set: [`Part::SegItem`]'s form of [`Flag::Active`].
    Selected,
    /// Against an inspector's edge instead of a page's.
    Flush,
    /// Denser than the default.
    Compact,
    /// Bounded, not growing, and scrolled in place.
    Scroll,
    /// At the trailing edge, set off from the rest.
    Apart,
    /// A narrower key column.
    Narrow,
    /// Rendered in the monospace face.
    Mono,
    /// Wider than the default.
    Wide,
    /// Cautionary, not neutral.
    Warn,
    /// Reports success.
    Ok,
    /// Reports failure.
    Err,
    /// Quieter than the default.
    Muted,
    /// Working, with no measurable progress.
    Busy,
    /// Finished: no longer moving.
    Settled,
    /// Centred over the page instead of along an edge.
    Centered,
}

/// One axis of variation on a [`Part`].
///
/// [`Variant::None`] exists so a caller can build a fixed-length list with conditional entries
/// and not allocate: see [`Variant::flag`].
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub enum Variant {
    /// Adds nothing.
    None,
    /// What the part means.
    Tone(Tone),
    /// How large the part is.
    Size(Size),
    /// The space between the part's children.
    Gap(Gap),
    /// How the part's children line up on the cross axis.
    Align(Align),
    /// How the part's children are spread on the main axis.
    Justify(Justify),
    /// The space above the part.
    Above(Gap),
    /// The space below the part.
    Below(Gap),
    /// A boolean state the part is in.
    Flag(Flag),
}

impl Variant {
    /// `flag` when `on`, nothing otherwise.
    #[must_use]
    pub fn flag(on: bool, flag: Flag) -> Self {
        if on {
            Self::Flag(flag)
        } else {
            Self::None
        }
    }
}

/// Decides what every part and variant is called.
///
/// Implement it to put the kit's components on a different design system. The two required
/// methods are lookups; [`Skin::join`] has a default that is right for space-separated class
/// vocabularies, which is most of them.
pub trait Skin: Send + Sync + 'static {
    /// The base class for a part. `""` for a part this skin draws with nothing of its own.
    fn part(&self, part: &Part) -> &str;

    /// The class a variant adds to a part. `""` when the variant needs none: a default size,
    /// or a tone the base class already expresses.
    fn modifier(&self, part: &Part, variant: &Variant) -> &str;

    /// Assembles a base and its modifiers. Space-separated, empties dropped, base first.
    fn join(&self, base: &str, modifiers: &[&str]) -> String {
        let width = base.len() + modifiers.iter().map(|m| m.len() + 1).sum::<usize>();
        let mut out = String::with_capacity(width);
        out.push_str(base);
        for modifier in modifiers {
            if modifier.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(modifier);
        }
        out
    }
}

/// The kit's own vocabulary: the `ik-*` classes `styles/inkstone.css` defines.
#[derive(Clone, Copy, Default, Debug)]
pub struct Inkstone;

impl Skin for Inkstone {
    fn part(&self, part: &Part) -> &str {
        match part {
            Part::Button => "ik-btn",
            // Composed, not standalone: an icon button is a button that is square.
            Part::IconButton => "ik-btn ik-iconbtn",
            Part::Input => "ik-input",
            Part::Select => "ik-select",
            Part::Range => "ik-range",
            Part::Checkbox => "ik-check",
            Part::Field => "ik-field",
            Part::FieldLabel | Part::DefinitionKey | Part::SliderLabel => "k",
            Part::FieldHint => "ik-field-hint",
            Part::FieldError => "ik-field-error",
            Part::Seg => "ik-seg",
            // Two parts this skin draws with nothing of their own: the stylesheet styles
            // `.ik-seg button` by element, so a segment needs no class until it is selected;
            // and a section is a bare wrapper whose head carries all the styling.
            Part::SegItem | Part::Section => "",
            Part::SliderRow => "ik-slider-row",
            Part::SliderValue => "v",
            Part::SearchField => "ik-searchfield",
            Part::SearchIcon => "ik-searchfield-icon",
            Part::SearchInput => "ik-searchfield-input",
            Part::SearchHits => "ik-searchfield-hits ik-mono",
            Part::Pill => "ik-pill",
            Part::Chip => "ik-chip",
            Part::StatusDot => "ik-status-dot",
            Part::Row => "ik-flex",
            Part::Stack => "ik-stack",
            Part::Tile => "ik-tile",
            Part::Panel => "ik-panel",
            Part::PanelHead => "ik-card-head",
            Part::PanelHeadEnd => "ik-card-head-end",
            Part::SectionHead => "ik-sec-head",
            Part::SectionHeadEnd => "ik-sec-head-end",
            Part::SectionLabel => "ik-sec-lbl",
            Part::DefinitionList => "ik-kv",
            Part::Divider => "ik-brush",
            Part::TableWrap => "ik-tablewrap",
            Part::Table => "ik-table",
            Part::NumericCell => "ik-num",
            Part::VisuallyHidden => "ik-visually-hidden",
            Part::Skeleton => "ik-skeleton",
            Part::SkeletonRow => "ik-row",
            Part::SkeletonGrid => "ik-grid",
            // The skeleton is a cover card that has not loaded, so they share the frame.
            Part::SkeletonCard | Part::CoverCard => "ik-card",
            Part::SkeletonCover => "ik-skeleton ik-skel-cover",
            Part::SkeletonCardBody | Part::CoverCardBody => "ik-card-body",
            Part::Empty => "ik-empty",
            Part::Error => "ik-error",
            Part::ErrorLine => "ik-error-line",
            Part::Outcome => "ik-outcome",
            Part::Callout => "ik-callout",
            Part::CalloutBody => "ik-callout-body",
            Part::CalloutTitle => "ik-callout-title",
            Part::CalloutActions => "ik-callout-actions",
            Part::CalloutDismiss => "ik-callout-dismiss",
            Part::Hint => "ik-hint",
            Part::ModalScrim => "ik-modal-scrim",
            Part::Modal => "ik-modal",
            Part::ModalHead => "ik-modal-head",
            Part::ModalIntro => "ik-modal-intro",
            Part::ModalBody => "ik-modal-body",
            Part::ModalFoot => "ik-modal-foot",
            Part::Tabs => "ik-tabs",
            Part::TabsScroll => "ik-tabs-scroll",
            Part::Tab => "ik-tab",
            Part::TabCount => "ik-tab-count",
            Part::Mono => "ik-mono",
            Part::Pager => "ik-pager",
            Part::PagerPage => "ik-pager-page",
            Part::PagerGap => "ik-pager-gap",
            Part::PagerJump => "ik-pager-jump",
            Part::Switch => "ik-switch",
            Part::Badge => "ik-badge",
            Part::Avatar => "ik-avatar",
            Part::Meter => "ik-meter",
            Part::MeterFill => "ik-meter-fill",
            Part::StatGrid => "ik-kpis",
            Part::StatTile => "ik-kpi",
            Part::StatLabel => "ik-kpi-label",
            Part::StatValue => "ik-kpi-value",
            Part::StatSub => "ik-kpi-sub",
            Part::PageHead => "ik-page-head",
            Part::PageHeadText => "ik-page-head-text",
            Part::PageTitle => "ik-page-title",
            Part::Kicker => "ik-kicker",
            Part::Live => "ik-live",
            Part::LiveDot => "ik-live-dot",
            Part::Ring => "ik-ring",
            Part::CodeBlock => "ik-codeblock",
            Part::CodeBlockWrap => "ik-codeblock-wrap",
            Part::CodeBlockAction => "ik-codeblock-action",
            Part::Menu => "ik-menu",
            Part::MenuItem => "ik-menu-item",
            Part::MenuGroup => "ik-menu-group",
            Part::MenuCatch => "ik-menu-catch",
            Part::SheetScrim => "ik-sheet-scrim",
            Part::Sheet => "ik-sheet",
            Part::SheetGrip => "ik-sheet-grip",
            Part::SheetBar => "ik-sheet-bar",
            Part::SheetClose => "ik-sheet-close",
            Part::DangerZone => "ik-danger",
            Part::DangerRow => "ik-danger-row",
            Part::DangerRowText => "ik-danger-text",
            Part::DangerGrave => "ik-danger-grave",
            Part::InlineConfirm => "ik-inline-confirm",
            Part::ConfirmTitle => "ik-confirm-title",
            Part::ConfirmBody => "ik-confirm-body",
            Part::ConfirmRow => "ik-confirm",
            Part::ConfirmPrompt => "ik-confirm-prompt",
            Part::ConfirmExpect => "ik-confirm-expect",
            Part::ConfirmInput => "ik-confirm-input",
            Part::Breadcrumbs => "ik-crumbs",
            Part::Crumb => "ik-crumb",
            Part::Timeline => "ik-timeline",
            Part::TimelineEntry => "ik-timeline-entry",
            Part::TimelineWhat => "ik-timeline-what",
            Part::PointStrip => "ik-points",
            Part::PointTrack => "ik-points-track",
            Part::Point => "ik-point",
            Part::PointEnds => "ik-points-ends",
            Part::AppShell => "ik-app",
            Part::AppMain => "ik-main",
            Part::AppContent => "ik-content",
            Part::SkipLink => "ik-skip",
            Part::CoverArt => "ik-cover",
            Part::CoverFallback => "ik-cover-fallback",
            Part::CoverWrap => "ik-cover-wrap",
            Part::CoverTitle => "ik-card-title",
            Part::Tooltip => "ik-tip",
            Part::TooltipBubble => "ik-tip-bubble",
            Part::ToastRegion => "ik-toasts",
            Part::Toast => "ik-toast",
            Part::ToastBody => "ik-toast-body",
            Part::ToastDismiss => "ik-toast-dismiss",
            Part::AlphaIndex => "ik-alpha",
            Part::AlphaLetter => "ik-alpha-letter",
            Part::AlphaDivider => "ik-alpha-divider",
        }
    }

    fn modifier(&self, part: &Part, variant: &Variant) -> &str {
        match variant {
            Variant::None => "",
            Variant::Tone(tone) => Self::tone(*part, *tone),
            Variant::Size(size) => Self::size(*part, *size),
            Variant::Gap(gap) => match gap {
                Gap::None => "ik-g-0",
                Gap::Xs => "ik-g-xs",
                Gap::Sm => "ik-g-sm",
                Gap::Md => "",
                Gap::Lg => "ik-g-lg",
            },
            Variant::Align(align) => match align {
                Align::Start => "ik-a-start",
                Align::Center => "",
                Align::Baseline => "ik-a-base",
                Align::End => "ik-a-end",
                Align::Stretch => "ik-a-stretch",
            },
            Variant::Justify(justify) => match justify {
                Justify::Start => "",
                Justify::Center => "ik-j-center",
                Justify::End => "ik-j-end",
                Justify::Between => "ik-j-between",
            },
            Variant::Above(gap) => match gap {
                Gap::None => "",
                Gap::Xs => "ik-mt-xs",
                Gap::Sm => "ik-mt-sm",
                Gap::Md => "ik-mt-md",
                Gap::Lg => "ik-mt-lg",
            },
            Variant::Below(gap) => match gap {
                Gap::None => "",
                Gap::Xs => "ik-mb-xs",
                Gap::Sm => "ik-mb-sm",
                Gap::Md => "ik-mb-md",
                Gap::Lg => "ik-mb-lg",
            },
            Variant::Flag(flag) => Self::flag(*part, *flag),
        }
    }
}

impl Inkstone {
    /// The tone modifier. Split per part because the same meaning is drawn differently on a
    /// button and on a pill, and on most parts is not drawn at all.
    fn tone(part: Part, tone: Tone) -> &'static str {
        match part {
            Part::Callout | Part::Toast => match tone {
                Tone::Primary | Tone::Accent => "acc",
                Tone::Danger => "danger",
                Tone::Caution => "caution",
                Tone::Positive => "positive",
                Tone::Custom(modifier) => modifier,
                _ => "",
            },
            Part::Button | Part::IconButton => match tone {
                Tone::Neutral => "",
                Tone::Primary => "primary",
                Tone::Accent => "acc",
                Tone::Danger => "danger",
                Tone::Positive => "jade",
                Tone::Caution => "amber",
                Tone::Ghost => "ghost",
                Tone::Bare => "bare",
                Tone::Custom(modifier) => modifier,
            },
            Part::Pill | Part::StatusDot => match tone {
                Tone::Neutral | Tone::Bare => "",
                Tone::Primary | Tone::Accent => "acc",
                Tone::Danger => "danger",
                Tone::Positive => "jade",
                Tone::Caution => "amber",
                Tone::Ghost => "ghost",
                Tone::Custom(modifier) => modifier,
            },
            Part::MeterFill | Part::StatValue => match tone {
                Tone::Neutral | Tone::Bare => "",
                Tone::Primary | Tone::Accent => "acc",
                Tone::Danger => "danger",
                Tone::Positive => "jade",
                Tone::Caution => "amber",
                Tone::Ghost => "ghost",
                Tone::Custom(modifier) => modifier,
            },
            Part::MenuItem => match tone {
                Tone::Danger => "danger",
                Tone::Custom(modifier) => modifier,
                _ => "",
            },
            Part::Ring => match tone {
                Tone::Neutral | Tone::Ghost | Tone::Bare => "inert",
                Tone::Primary | Tone::Accent => "acc",
                Tone::Danger => "bad",
                Tone::Positive => "ok",
                Tone::Caution => "warn",
                Tone::Custom(modifier) => modifier,
            },
            // A custom tone is the caller's own class and is honoured on any part; the built-in
            // tones are not drawn outside the families above.
            _ => match tone {
                Tone::Custom(modifier) => modifier,
                _ => "",
            },
        }
    }

    fn size(part: Part, size: Size) -> &'static str {
        match part {
            Part::Button | Part::IconButton | Part::Hint => match size {
                Size::Xs => "xs",
                Size::Sm => "sm",
                Size::Md | Size::Lg => "",
                Size::Custom(modifier) => modifier,
            },
            Part::Chip => match size {
                Size::Xs => "xs",
                Size::Custom(modifier) => modifier,
                _ => "",
            },
            Part::Switch => match size {
                Size::Xs | Size::Sm => "sm",
                Size::Custom(modifier) => modifier,
                _ => "",
            },
            Part::Meter | Part::StatValue | Part::LiveDot => match size {
                Size::Xs | Size::Sm => match part {
                    Part::Meter => "thin",
                    _ => "sm",
                },
                Size::Custom(modifier) => modifier,
                _ => "",
            },
            Part::Avatar => match size {
                Size::Xs | Size::Sm => "sm",
                Size::Lg => "lg",
                Size::Custom(modifier) => modifier,
                Size::Md => "",
            },
            _ => match size {
                Size::Custom(modifier) => modifier,
                _ => "",
            },
        }
    }

    fn flag(part: Part, flag: Flag) -> &'static str {
        match (part, flag) {
            (Part::Button | Part::IconButton, Flag::Block) => "block",
            (Part::Row, Flag::Wrap) => "ik-wrap",
            (Part::Row | Part::Stack, Flag::Grow) => "ik-grow",
            // The range input grows inside its slider row, which is a different rule from the
            // layout primitives': `.ik-range.grow` sets `width: auto` as well as `flex: 1`.
            (Part::Range, Flag::Grow) => "grow",
            (Part::Chip | Part::Tab | Part::PagerPage | Part::AlphaLetter, Flag::Active) => {
                "active"
            }
            (Part::Switch | Part::Live, Flag::Active)
            | (Part::SegItem | Part::Point, Flag::Selected) => "on",
            (Part::Avatar | Part::AlphaLetter, Flag::Muted) => "muted",
            (Part::Tooltip, Flag::Muted) => "hush",
            (Part::Meter, Flag::Busy) => "indeterminate",
            (Part::Ring, Flag::Settled) => "settled",
            (Part::MenuGroup, Flag::Apart) => "sep",
            (Part::Sheet | Part::SheetScrim, Flag::Centered) => "center",
            (Part::CodeBlock, Flag::Wrap) => "wrap",
            (Part::CodeBlock, Flag::Err) => "bad",
            (Part::Chip, Flag::Warn) => "warn",
            (Part::Tabs, Flag::Flush) => "flush",
            (Part::Tab, Flag::Apart) => "apart",
            (Part::Table, Flag::Compact) => "ik-table-compact",
            (Part::Empty, Flag::Compact) => "compact",
            (Part::Hint, Flag::Narrow) => "measure",
            (Part::TableWrap, Flag::Scroll) => "scroll",
            (Part::DefinitionList, Flag::Narrow) => "narrow",
            (Part::Input | Part::Select, Flag::Mono) => "ik-mono",
            (Part::Modal, Flag::Wide) => "wide",
            (Part::Outcome, Flag::Ok) => "ok",
            (Part::Outcome, Flag::Err) => "err",
            _ => "",
        }
    }
}

/// A cheap, cloneable handle to the skin in force.
///
/// Defaults to [`Inkstone`], so a consumer that installs nothing still gets a working kit.
#[derive(Clone)]
pub struct SkinHandle(Arc<dyn Skin>);

impl SkinHandle {
    /// Wraps a skin for [`SkinProvider`].
    #[must_use]
    pub fn new(skin: impl Skin) -> Self {
        Self(Arc::new(skin))
    }

    /// The class for a part and its variants.
    #[must_use]
    pub fn class(&self, part: Part, variants: &[Variant]) -> String {
        self.class_with(part, variants, "")
    }

    /// [`SkinHandle::class`] and a caller's own classes, appended last so they can override.
    #[must_use]
    pub fn class_with(&self, part: Part, variants: &[Variant], extra: &str) -> String {
        let skin = self.0.as_ref();
        let mut modifiers: Vec<&str> = variants
            .iter()
            .map(|variant| skin.modifier(&part, variant))
            .collect();
        modifiers.push(extra);
        skin.join(skin.part(&part), &modifiers)
    }
}

impl Default for SkinHandle {
    fn default() -> Self {
        Self(Arc::new(Inkstone))
    }
}

impl PartialEq for SkinHandle {
    /// By identity: two handles are the same skin when they point at the same one. A `Skin` is
    /// a lookup table with no state, so there is nothing else to compare, and this is only here
    /// because Dioxus props require it.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for SkinHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SkinHandle")
    }
}

/// The skin in force for this subtree, or [`Inkstone`] if none was installed.
///
/// Deliberately not a hook: it reads context on every render instead of caching in a slot, so
/// it is safe to call inside a branch. A skin swap therefore takes effect wherever the subtree
/// re-renders; nothing here subscribes to it, because a skin is a build-time choice. Runtime
/// restyling is the `--ik-*` custom properties, which need no re-render at all.
#[must_use]
pub fn use_skin() -> SkinHandle {
    try_consume_context::<SkinHandle>().unwrap_or_default()
}

/// Installs a skin for everything below it.
#[component]
pub fn SkinProvider(skin: SkinHandle, children: Element) -> Element {
    use_context_provider(|| skin);
    rsx! {
        {children}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_compose_after_the_base() {
        let skin = SkinHandle::default();
        assert_eq!(
            skin.class(
                Part::Button,
                &[
                    Variant::Tone(Tone::Danger),
                    Variant::Size(Size::Xs),
                    Variant::flag(true, Flag::Block),
                ]
            ),
            "ik-btn danger xs block"
        );
    }

    #[test]
    fn absent_variants_and_flags_add_nothing() {
        let skin = SkinHandle::default();
        assert_eq!(
            skin.class(
                Part::Button,
                &[
                    Variant::Tone(Tone::Neutral),
                    Variant::Size(Size::Md),
                    Variant::flag(false, Flag::Block),
                ]
            ),
            "ik-btn"
        );
    }

    #[test]
    fn a_caller_s_own_classes_come_last() {
        let skin = SkinHandle::default();
        assert_eq!(
            skin.class_with(Part::Pill, &[Variant::Tone(Tone::Positive)], "star"),
            "ik-pill jade star"
        );
    }

    /// A part whose base class is empty must not open with a stray space, or the class attribute
    /// starts with one and every equality assertion in a consumer's tests fails for no reason.
    #[test]
    fn an_empty_base_does_not_leak_whitespace() {
        let skin = SkinHandle::default();
        assert_eq!(
            skin.class(Part::SegItem, &[Variant::flag(true, Flag::Selected)]),
            "on"
        );
        assert_eq!(skin.class(Part::SegItem, &[]), "");
    }

    /// Every part, for tests that must cover the whole surface.
    const EVERY_PART: &[Part] = &[
        Part::Button,
        Part::IconButton,
        Part::Input,
        Part::Select,
        Part::Range,
        Part::Checkbox,
        Part::Field,
        Part::FieldLabel,
        Part::FieldHint,
        Part::FieldError,
        Part::Seg,
        Part::SegItem,
        Part::SliderRow,
        Part::SliderLabel,
        Part::SliderValue,
        Part::SearchField,
        Part::SearchIcon,
        Part::SearchInput,
        Part::SearchHits,
        Part::Pill,
        Part::Chip,
        Part::StatusDot,
        Part::Row,
        Part::Stack,
        Part::Tile,
        Part::Panel,
        Part::PanelHead,
        Part::PanelHeadEnd,
        Part::Section,
        Part::SectionHead,
        Part::SectionHeadEnd,
        Part::SectionLabel,
        Part::DefinitionList,
        Part::DefinitionKey,
        Part::Divider,
        Part::TableWrap,
        Part::Table,
        Part::NumericCell,
        Part::VisuallyHidden,
        Part::Skeleton,
        Part::SkeletonRow,
        Part::SkeletonGrid,
        Part::SkeletonCard,
        Part::SkeletonCover,
        Part::SkeletonCardBody,
        Part::Empty,
        Part::Error,
        Part::ErrorLine,
        Part::Outcome,
        Part::Callout,
        Part::CalloutBody,
        Part::CalloutTitle,
        Part::CalloutActions,
        Part::CalloutDismiss,
        Part::Hint,
        Part::ModalScrim,
        Part::Modal,
        Part::ModalHead,
        Part::ModalIntro,
        Part::ModalBody,
        Part::ModalFoot,
        Part::Tabs,
        Part::TabsScroll,
        Part::Tab,
        Part::TabCount,
        Part::Mono,
        Part::Switch,
        Part::Badge,
        Part::Avatar,
        Part::Pager,
        Part::PagerPage,
        Part::PagerGap,
        Part::PagerJump,
        Part::Meter,
        Part::MeterFill,
        Part::StatGrid,
        Part::StatTile,
        Part::StatLabel,
        Part::StatValue,
        Part::StatSub,
        Part::PageHead,
        Part::PageHeadText,
        Part::PageTitle,
        Part::Kicker,
        Part::Live,
        Part::LiveDot,
        Part::Ring,
        Part::CodeBlock,
        Part::CodeBlockWrap,
        Part::CodeBlockAction,
        Part::Menu,
        Part::MenuItem,
        Part::MenuGroup,
        Part::MenuCatch,
        Part::SheetScrim,
        Part::Sheet,
        Part::SheetGrip,
        Part::SheetBar,
        Part::SheetClose,
        Part::DangerZone,
        Part::DangerRow,
        Part::DangerRowText,
        Part::DangerGrave,
        Part::InlineConfirm,
        Part::ConfirmTitle,
        Part::ConfirmBody,
        Part::ConfirmRow,
        Part::ConfirmPrompt,
        Part::ConfirmExpect,
        Part::ConfirmInput,
        Part::Breadcrumbs,
        Part::Crumb,
        Part::Timeline,
        Part::TimelineEntry,
        Part::TimelineWhat,
        Part::PointStrip,
        Part::PointTrack,
        Part::Point,
        Part::PointEnds,
        Part::AppShell,
        Part::AppMain,
        Part::AppContent,
        Part::SkipLink,
        Part::CoverArt,
        Part::CoverFallback,
        Part::CoverCard,
        Part::CoverWrap,
        Part::CoverCardBody,
        Part::CoverTitle,
        Part::Tooltip,
        Part::TooltipBubble,
        Part::ToastRegion,
        Part::Toast,
        Part::ToastBody,
        Part::ToastDismiss,
        Part::AlphaIndex,
        Part::AlphaLetter,
        Part::AlphaDivider,
    ];

    /// Fails to compile when a `Part` is added without a place in [`EVERY_PART`].
    #[expect(
        dead_code,
        reason = "exists only so the match is checked for exhaustiveness"
    )]
    fn every_part_is_listed(part: Part) {
        match part {
            Part::Button
            | Part::IconButton
            | Part::Input
            | Part::Select
            | Part::Range
            | Part::Checkbox
            | Part::Field
            | Part::FieldLabel
            | Part::FieldHint
            | Part::FieldError
            | Part::Seg
            | Part::SegItem
            | Part::SliderRow
            | Part::SliderLabel
            | Part::SliderValue
            | Part::SearchField
            | Part::SearchIcon
            | Part::SearchInput
            | Part::SearchHits
            | Part::Pill
            | Part::Chip
            | Part::StatusDot
            | Part::Row
            | Part::Stack
            | Part::Tile
            | Part::Panel
            | Part::PanelHead
            | Part::PanelHeadEnd
            | Part::Section
            | Part::SectionHead
            | Part::SectionHeadEnd
            | Part::SectionLabel
            | Part::DefinitionList
            | Part::DefinitionKey
            | Part::Divider
            | Part::TableWrap
            | Part::Table
            | Part::NumericCell
            | Part::VisuallyHidden
            | Part::Skeleton
            | Part::SkeletonRow
            | Part::SkeletonGrid
            | Part::SkeletonCard
            | Part::SkeletonCover
            | Part::SkeletonCardBody
            | Part::Empty
            | Part::Error
            | Part::ErrorLine
            | Part::Outcome
            | Part::Callout
            | Part::CalloutBody
            | Part::CalloutTitle
            | Part::CalloutActions
            | Part::CalloutDismiss
            | Part::Hint
            | Part::ModalScrim
            | Part::Modal
            | Part::ModalHead
            | Part::ModalIntro
            | Part::ModalBody
            | Part::ModalFoot
            | Part::Tabs
            | Part::TabsScroll
            | Part::Tab
            | Part::TabCount
            | Part::Mono
            | Part::Switch
            | Part::Badge
            | Part::Avatar
            | Part::Pager
            | Part::PagerPage
            | Part::PagerGap
            | Part::PagerJump
            | Part::Meter
            | Part::MeterFill
            | Part::StatGrid
            | Part::StatTile
            | Part::StatLabel
            | Part::StatValue
            | Part::StatSub
            | Part::PageHead
            | Part::PageHeadText
            | Part::PageTitle
            | Part::Kicker
            | Part::Live
            | Part::LiveDot
            | Part::Ring
            | Part::CodeBlock
            | Part::CodeBlockWrap
            | Part::CodeBlockAction
            | Part::Menu
            | Part::MenuItem
            | Part::MenuGroup
            | Part::MenuCatch
            | Part::SheetScrim
            | Part::Sheet
            | Part::SheetGrip
            | Part::SheetBar
            | Part::SheetClose
            | Part::DangerZone
            | Part::DangerRow
            | Part::DangerRowText
            | Part::DangerGrave
            | Part::InlineConfirm
            | Part::ConfirmTitle
            | Part::ConfirmBody
            | Part::ConfirmRow
            | Part::ConfirmPrompt
            | Part::ConfirmExpect
            | Part::ConfirmInput
            | Part::Breadcrumbs
            | Part::Crumb
            | Part::Timeline
            | Part::TimelineEntry
            | Part::TimelineWhat
            | Part::PointStrip
            | Part::PointTrack
            | Part::Point
            | Part::PointEnds
            | Part::AppShell
            | Part::AppMain
            | Part::AppContent
            | Part::SkipLink
            | Part::CoverArt
            | Part::CoverFallback
            | Part::CoverCard
            | Part::CoverWrap
            | Part::CoverCardBody
            | Part::CoverTitle
            | Part::Tooltip
            | Part::TooltipBubble
            | Part::ToastRegion
            | Part::Toast
            | Part::ToastBody
            | Part::ToastDismiss
            | Part::AlphaIndex
            | Part::AlphaLetter
            | Part::AlphaDivider => {}
        }
    }

    /// Every class the default skin gives a part is defined in `styles/inkstone.css`.
    ///
    /// The bug this pins: `SkeletonGrid` and `SkeletonCard` emitted `ik-grid`, `ik-card` and
    /// `ik-card-body`, which only the app's own stylesheet defined, so on any other host the
    /// loading state rendered as unstyled blocks. The stylesheet promises every class the crate
    /// emits; this is what holds it to that.
    #[test]
    fn every_part_class_is_defined() {
        /// Classes that are a hook for the host and carry no styling of their own, with why.
        const UNSTYLED: &[(&str, &str)] = &[(
            "ik-modal-body",
            "the modal body is the caller's content; it is named so a host can reach it",
        )];
        assert_eq!(
            EVERY_PART.len(),
            138,
            "EVERY_PART has drifted from the enum"
        );
        let css = include_str!("../styles/inkstone.css");
        let skin = Inkstone;
        for part in EVERY_PART {
            for class in skin.part(part).split_whitespace() {
                if UNSTYLED.iter().any(|(name, _)| *name == class) {
                    continue;
                }
                let selector = format!(".{class}");
                let found = css.match_indices(&selector).any(|(index, _)| {
                    css[index + selector.len()..]
                        .chars()
                        .next()
                        .is_some_and(|next| {
                            !next.is_ascii_alphanumeric() && next != '-' && next != '_'
                        })
                });
                assert!(
                    found,
                    "{part:?} renders `{class}`, which `inkstone.css` does not define"
                );
            }
        }
    }

    #[test]
    fn a_callout_takes_its_tone_from_the_kit_palette() {
        let skin = SkinHandle::default();
        assert_eq!(
            skin.class(Part::Callout, &[Variant::Tone(Tone::Danger)]),
            "ik-callout danger"
        );
        assert_eq!(
            skin.class(Part::Callout, &[Variant::Tone(Tone::Caution)]),
            "ik-callout caution"
        );
        assert_eq!(
            skin.class(Part::Callout, &[Variant::Tone(Tone::Positive)]),
            "ik-callout positive"
        );
        assert_eq!(
            skin.class(Part::Callout, &[Variant::Tone(Tone::Primary)]),
            "ik-callout acc"
        );
        assert_eq!(
            skin.class(Part::Callout, &[Variant::Tone(Tone::Neutral)]),
            "ik-callout"
        );
    }

    /// The escape hatch has to reach parts the built-in tones do not draw, or a consumer's own
    /// vocabulary stops at buttons and pills.
    #[test]
    fn a_custom_tone_is_honoured_on_any_part() {
        let skin = SkinHandle::default();
        assert_eq!(
            skin.class(Part::Tile, &[Variant::Tone(Tone::Custom("brand"))]),
            "ik-tile brand"
        );
        assert_eq!(
            skin.class(Part::Tile, &[Variant::Tone(Tone::Danger)]),
            "ik-tile"
        );
    }

    /// Only this module may name a class.
    ///
    /// The whole abstraction is worth nothing if a component keeps one literal: that element
    /// silently ignores the skin, so a consumer's design system comes out ninety-five per cent
    /// applied and nobody can see which five per cent is missing. `class:` must always be a
    /// value the skin produced.
    #[test]
    fn no_component_names_a_class() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut offenders = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("the crate must have a src directory") {
            let path = entry.expect("readable directory entry").path();
            if path.file_name().is_some_and(|name| name == "skin.rs")
                || path.extension().is_none_or(|ext| ext != "rs")
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("readable source file");
            for (number, line) in text.lines().enumerate() {
                // Doc comments quote class names to explain the contract; only real markup
                // counts.
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                if code.contains("class: \"") {
                    offenders.push(format!(
                        "{}:{}",
                        path.file_name().unwrap_or_default().to_string_lossy(),
                        number + 1
                    ));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "class literals outside `skin.rs` at {offenders:?} — name a `Part` instead"
        );
    }

    /// A skin with a different shape entirely: the case a prefix parameter could not have
    /// served. Bootstrap repeats the base in every modifier and would otherwise need each
    /// component rewritten.
    #[test]
    fn a_foreign_vocabulary_needs_no_component_changes() {
        struct Bootstrap;
        impl Skin for Bootstrap {
            fn part(&self, part: &Part) -> &str {
                match part {
                    Part::Button => "btn",
                    Part::Input => "form-control",
                    _ => "",
                }
            }

            fn modifier(&self, part: &Part, variant: &Variant) -> &str {
                match (part, variant) {
                    (Part::Button, Variant::Tone(Tone::Danger)) => "btn-danger",
                    (Part::Button, Variant::Tone(Tone::Primary)) => "btn-primary",
                    (Part::Button, Variant::Size(Size::Sm)) => "btn-sm",
                    _ => "",
                }
            }
        }

        let skin = SkinHandle::new(Bootstrap);
        assert_eq!(
            skin.class(
                Part::Button,
                &[Variant::Tone(Tone::Danger), Variant::Size(Size::Sm)]
            ),
            "btn btn-danger btn-sm"
        );
    }
}
