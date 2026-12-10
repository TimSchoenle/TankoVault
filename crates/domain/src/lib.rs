//! Pure domain types for the `TankoVault` manga aggregator: entities, typed ids, enums, the
//! [`Permission`] and [`Feature`] registries, the [`resolve_link`] resolver, crawl
//! [`Politeness`], title [`normalize_title`], the [`NotificationPrefs`] delivery rules, and the
//! [`implausible_indices`] guard against junk chapter numbers. No I/O, no async, no persistence.

pub mod adult;
pub mod chapter_number;
pub mod chapter_outliers;
pub mod entities;
pub mod enums;
pub mod external_id;
pub mod features;
pub mod ids;
pub mod link;
pub mod matching;
pub mod metadata_priority;
pub mod normalize;
pub mod notifications;
pub mod pacing;
pub mod permissions;
pub mod politeness;
pub mod processing;
pub mod scan_stage;
pub mod ssrf;
pub mod term_filter;
pub mod title_keys;
pub mod tunables;
pub mod watchlist_transfer;

pub use adult::{AdultTagSet, DEFAULT_ADULT_TAGS};
pub use chapter_number::{
    MAX_CHAPTER_NUMBER, MILLI_SCALE, from_milli, is_storable, to_milli, whole_of_milli,
};
pub use chapter_outliers::{OutlierPolicy, implausible_indices};
pub use entities::{
    Author, Chapter, Notification, PresetDefinition, PresetLink, Provider, ReadProgress, ScanRun,
    ScanTask, Series, SeriesSource, SeriesTitle, Tag, User, WatchlistEntry,
};
pub use enums::{
    AccountStatus, AdapterKind, ChapterAccess, ContentType, ParseEnumError, ProviderState,
    RunState, ScanMode, SeriesStatus, TaskState, WatchStatus,
};
pub use external_id::{ExternalIdKind, MAX_EXTERNAL_ID, strong_id};
pub use features::{Feature, FeatureGroup, ParseFeatureError};
pub use ids::{
    AuthorId, NotificationId, ProviderId, ScanRunId, ScanTaskId, SeriesId, SeriesSourceId, TagId,
    UserId,
};
pub use link::{ResolveError, compress_chapter_path, expand_chapter_path, resolve_link};
pub use metadata_priority::{MetadataField, MetadataPriority, MetadataSource, MetadataValue};
pub use normalize::{
    alias_is_distinctive, alias_is_placeholder, compact_key, normalize_name, normalize_title,
};
pub use notifications::{
    ChannelPrefs, KindPrefs, NotificationKind, NotificationPrefs, PREFS_VERSION, PrefsError,
    QuietHours, StatusPrefs,
};
pub use pacing::{Pacer, PacingPolicy};
pub use permissions::{
    ParsePermissionError, Permission, PermissionGroup, PermissionPreset, PermissionSet,
};
pub use politeness::{BrowserEmulation, MAX_RPS, MIN_RPS, Politeness, PolitenessInput};
pub use processing::{ProcessingPurpose, UnknownPurpose};
pub use scan_stage::{ParseStageError, ScanStage, StageTimings};
pub use term_filter::{DEFAULT_BLOCKED_TERMS, TermBlocklist, slugify};
pub use tunables::{Applies, ParseTunableError, Tunable, TunableGroup, TunableKind, TunableSpec};
