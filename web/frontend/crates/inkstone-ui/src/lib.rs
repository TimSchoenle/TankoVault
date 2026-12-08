//! Owns Inkstone: a Dioxus component kit with no application in it.
//!
//! Every component here renders the `ik-*` class contract defined by `styles/inkstone.css` and
//! nothing else: no i18n runtime, no icon set, no HTTP client, no router. Anything an app has an
//! opinion about arrives as a prop: text as `String`, glyphs as `Element`, actions as
//! `EventHandler`. That is what makes the directory liftable into another Dioxus project
//! alongside `styles/inkstone.css`.
//!
//! # Why typed variants instead of class strings
//!
//! A class string compiles and renders whether or not the stylesheet defines its modifier: a
//! misspelt or missing `danger` rule draws the destructive button exactly like the neutral one
//! beside it. The built-in [`Tone`] and [`Size`] variants are tested against the stylesheet, so
//! for them that failure mode is impossible, not documented. `Custom` tokens name a rule in the
//! host's stylesheet, which this crate cannot check.

mod alpha;
mod button;
mod confirm;
mod cover;
mod crumbs;
mod display;
mod feedback;
mod field;
mod layout;
mod menu;
mod notice;
mod overlay;
mod pager;
mod pill;
mod shell;
pub mod skin;
mod table;
mod tabs;
mod timeline;
mod tone;

pub use alpha::{AlphaDivider, AlphaIndex, AlphaLetter};
pub use button::{button_class, Button, ButtonType, IconButton, Switch, ToggleButton};
pub use confirm::{DangerRow, DangerZone, InlineConfirm, TypeToConfirm};
pub use cover::{cover_card_class, CoverArt, CoverCardContent};
pub use crumbs::{Breadcrumbs, Crumb};
pub use display::{
    CodeBlock, CodeEditor, Live, LiveDot, Meter, MeterSegment, PageHead, PageTitle, RunRing,
    StatGrid, StatTile,
};
pub use feedback::{
    async_list, async_view, Callout, EmptyBox, ErrorBox, ErrorLine, Hint, Outcome, OutcomeLine,
    Skeleton, SkeletonGrid, SkeletonRows,
};
pub use field::{
    Checkbox, Field, FieldShell, FilterSelect, SearchField, SegControl, SegOption, SelectField,
    SliderRow, TextArea, TextInput,
};
pub use layout::{Brush, Card, Kv, KvRow, Row, Section, Stack, Tile};
pub use menu::{Menu, MenuCatch, MenuEntry};
pub use notice::{Toast, ToastDismiss, ToastRegion, Tooltip};
pub use overlay::{Modal, ModalSize, Sheet, SheetPlacement};
pub use pager::{page_window, Pager, PagerLabels};
pub use pill::{initial, Avatar, Badge, Chip, Pill, StatusDot};
pub use shell::AppShell;
pub use skin::{use_skin, Flag, Inkstone, Part, Skin, SkinHandle, SkinProvider, Variant};
pub use table::{Table, TableColumn};
pub use tabs::{TabBar, TabItem};
pub use timeline::{PointStrip, Timeline, TimelineEntry};
pub use tone::{Align, Gap, Justify, Size, Tone};
