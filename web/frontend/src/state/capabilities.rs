//! Owns what the signed-in reader may do, and what this deployment offers.
//!
//! Permissions come from the access token's `perms` claim, decoded unverified; features come
//! from `GET /v1/features`, fetched on boot, sign-in, sign-out, wake and the live stream's
//! `features` event (`crate::components::Shell`). A control needs both: the reader must be
//! allowed *and* the feature must exist here.
//!
//! **None of this is a security boundary.** Every action is authorized again by the handler
//! that performs it; hiding a control the server would refuse is a courtesy. The one thing this
//! must not do is show something that cannot work.

use crate::state::{jwt, Session};
use crate::wire::types::{Feature, Permission};
use dioxus::prelude::*;

/// App-wide capabilities, provided via context at the router root.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CapabilitySet {
    /// The token's permissions, `None` while signed out. A memo, so a renewal that carries the
    /// same grants notifies nobody and only a real change re-renders what depends on it.
    permissions: Memo<Option<Vec<Permission>>>,
    /// The deployment's enabled features, `None` until the first answer.
    features: Signal<Option<Vec<Feature>>>,
    /// Bumped to ask for the features again (wake, the live stream's `features` event).
    features_wanted: Signal<u64>,
}

impl CapabilitySet {
    /// Derives the permissions from `session`'s token. Call once inside a component.
    pub(crate) fn new(session: Session) -> Self {
        Self {
            permissions: Memo::new(move || session.token.read().as_deref().map(jwt::permissions)),
            features: Signal::new(None),
            features_wanted: Signal::new(0),
        }
    }

    /// Adopts a freshly fetched feature list.
    pub(crate) fn set_features(self, features: Vec<Feature>) {
        let mut slot = self.features;
        slot.set(Some(features));
    }

    /// Asks for the features again.
    pub(crate) fn refetch_features(self) {
        let mut wanted = self.features_wanted;
        *wanted.write() += 1;
    }

    /// The refetch counter; reading it subscribes a resource to [`Self::refetch_features`].
    pub(crate) fn features_wanted(&self) -> u64 {
        *self.features_wanted.read()
    }

    /// Whether the permissions are known. Views use this to hold back a "you have no access"
    /// message that would otherwise flash while signed out or before the token arrives.
    pub(crate) fn is_ready(&self) -> bool {
        self.permissions.read().is_some()
    }

    /// Whether the reader holds `permission`.
    ///
    /// `false` while signed out. The super user grant answers yes to everything, mirroring
    /// `PermissionSet::has` on the backend: the token carries the single token instead of an
    /// expansion, so without it the deployment owner would be handed a console with every panel
    /// hidden.
    pub(crate) fn can(&self, permission: Permission) -> bool {
        self.permissions.read().as_ref().is_some_and(|held| {
            held.contains(&Permission::SystemSuperuser) || held.contains(&permission)
        })
    }

    /// Whether the reader holds **any** of `permissions`: the "should this tab exist at all?"
    /// question, which is a union instead of a specific right.
    pub(crate) fn can_any(&self, permissions: &[Permission]) -> bool {
        permissions.iter().any(|p| self.can(*p))
    }

    /// Whether `feature` is switched on for this deployment.
    ///
    /// Unlike [`Self::can`], this defaults to **true** until the first answer: defaulting to off
    /// would blank the whole app for one render on every page load. The cost of being wrong is a
    /// control that briefly appears and then 404s, same as an operator flipping the flag off
    /// mid-session.
    pub(crate) fn has_feature(&self, feature: Feature) -> bool {
        self.features
            .read()
            .as_ref()
            .is_none_or(|enabled| enabled.contains(&feature))
    }

    /// Whether the reader can reach the operator console at all.
    ///
    /// Any single operator-surface permission is enough: the console's own tabs each gate
    /// themselves, so someone holding only `merge.read` gets in and sees exactly one tab.
    pub(crate) fn is_staff(&self) -> bool {
        self.can_any(CONSOLE_PERMISSIONS)
    }

    /// The catalogue key of the word shown next to the reader's name in the rail and on Account.
    ///
    /// Derived from capabilities, not stored: there is no role to display.
    pub(crate) fn label_key(&self) -> &'static str {
        if self.is_staff() {
            "enum.tier.staff"
        } else {
            "enum.tier.reader"
        }
    }
}

/// Every permission that grants access to *some* console tab: kept beside the per-tab
/// requirements so adding one stays a single edit.
pub(crate) const CONSOLE_PERMISSIONS: &[Permission] = &[
    Permission::SystemStats,
    Permission::ProvidersRead,
    Permission::ScansRead,
    Permission::MergeRead,
    Permission::RecsysRead,
    Permission::SyncAdminRead,
    Permission::UsersRead,
    Permission::AuditRead,
    Permission::FlagsRead,
    Permission::PrivacyRead,
];

/// The capabilities for any descendant component.
pub(crate) fn use_capabilities() -> CapabilitySet {
    use_context::<CapabilitySet>()
}
