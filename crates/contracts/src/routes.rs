//! The route templates of the internal services, and the concrete paths their callers request.
//!
//! A template is what the callee's router and its internal-auth table are keyed on. `route!`
//! generates a parameterised template and its builder from the same tokens, so a caller cannot
//! request a path the callee does not serve.

use tankovault_domain::{ProviderId, UserId};
use uuid::Uuid;

use crate::subjects::is_valid_provider_slug;

/// A value that fills one `{…}` segment of a route template.
trait PathSegment {
    /// Appends the segment's text to `out`.
    fn write_segment(&self, out: &mut String);
}

impl PathSegment for str {
    fn write_segment(&self, out: &mut String) {
        debug_assert!(
            is_valid_provider_slug(self),
            "`{self}` is not a URL-safe slug"
        );
        out.push_str(self);
    }
}

impl PathSegment for Uuid {
    fn write_segment(&self, out: &mut String) {
        let mut buf = [0u8; 36];
        out.push_str(self.hyphenated().encode_lower(&mut buf));
    }
}

impl PathSegment for UserId {
    fn write_segment(&self, out: &mut String) {
        self.0.write_segment(out);
    }
}

impl PathSegment for ProviderId {
    fn write_segment(&self, out: &mut String) {
        self.0.write_segment(out);
    }
}

/// Declares a route template and the builder that fills it.
///
/// The constant is the literal segments and `{name}` placeholders of the declaration, and the
/// builder pushes the same segments in the same order, so the two cannot disagree.
macro_rules! route {
    ($(#[$meta:meta])* $name:ident, $builder:ident; $prefix:literal $( {$param:ident : $ty:ty} $lit:literal )*) => {
        $(#[$meta])*
        pub const $name: &str = concat!($prefix $(, "{", stringify!($param), "}", $lit)*);

        #[doc = concat!("[`", stringify!($name), "`] with its placeholders filled in.")]
        #[must_use]
        pub fn $builder($($param: $ty),*) -> String {
            let mut out = String::with_capacity($name.len() + 40);
            out.push_str($prefix);
            $(
                $param.write_segment(&mut out);
                out.push_str($lit);
            )*
            out
        }
    };
}

/// `services/control-plane`.
pub mod control_plane {
    /// Trigger a scan run for one provider, or for every enabled provider.
    pub const SCANS: &str = "/internal/scans";
    /// Sweep the catalogue for duplicate series and merge what passes the threshold.
    pub const MERGE_SWEEP: &str = "/internal/merge-sweep";
    /// Starts an exhaustive sweep: rounds of [`MERGE_SWEEP`] until every shortlist is walked out.
    pub const MERGE_SWEEP_ALL: &str = "/internal/merge-sweep-all";
    /// Reads (`GET`) and writes (`POST`) the automatic-merge policy the sweep applies.
    pub const MERGE_POLICY: &str = "/internal/merge-policy";
    /// Rebuild the recommendation model.
    pub const RECSYS_BUILD: &str = "/internal/recsys-build";
}

/// `services/worker`.
pub mod worker {
    use super::{PathSegment, ProviderId};

    route!(
        /// Runs one provider's adapter against the live site and reports what it parsed.
        TEST_ADAPTER, test_adapter;
        "/internal/providers/" {id: ProviderId} "/test"
    );
}

/// `services/sync`.
///
/// `provider` parameters are slugs the caller has already validated as URL-safe.
pub mod sync {
    use super::{PathSegment, UserId, Uuid};

    /// The registered providers.
    pub const PROVIDERS: &str = "/v1/sync/providers";
    /// Pushes one series to every provider a user has linked.
    pub const PUSH_SERIES: &str = "/v1/sync/push-series";
    /// One tokenless metadata-enrichment sweep.
    pub const ENRICH: &str = "/v1/sync/enrich";
    /// The decision journal.
    pub const DECISIONS: &str = "/v1/sync/decisions";
    /// Refuses one title match permanently.
    pub const MATCH_BLOCKS: &str = "/v1/sync/match-blocks";
    /// Starts re-verifying every stored mapping.
    pub const REVERIFY_MAPPINGS: &str = "/v1/sync/mappings/reverify";

    route!(
        /// A provider's OAuth consent URL.
        AUTHORIZE_URL, authorize_url;
        "/v1/sync/" {provider: &str} "/authorize-url"
    );
    route!(
        /// A user's link status at a provider.
        STATUS, status;
        "/v1/sync/" {provider: &str} "/status/" {user_id: UserId} ""
    );
    route!(
        /// Links (`POST`) or unlinks (`DELETE`) a user's account at a provider.
        LINK, link;
        "/v1/sync/" {provider: &str} "/link"
    );
    route!(
        /// Imports a provider's list into local state.
        PULL, pull;
        "/v1/sync/" {provider: &str} "/pull"
    );
    route!(
        /// Reflects local state to a provider.
        PUSH, push;
        "/v1/sync/" {provider: &str} "/push"
    );
    route!(
        /// Reads (`GET`) or updates (`PATCH`) a user's automatic-sync settings.
        SETTINGS, settings;
        "/v1/sync/" {provider: &str} "/settings/" {user_id: UserId} ""
    );
    route!(
        /// A user's pending conflicts.
        CONFLICTS, conflicts;
        "/v1/sync/conflicts/" {user_id: UserId} ""
    );
    route!(
        /// Applies a user's chosen resolution to one conflict.
        RESOLVE_CONFLICT, resolve_conflict;
        "/v1/sync/conflicts/" {id: Uuid} "/resolve"
    );
    route!(
        /// A page of a user's sync history.
        HISTORY, history;
        "/v1/sync/history/" {user_id: UserId} ""
    );
    route!(
        /// Undoes one journalled decision.
        REVERT_DECISION, revert_decision;
        "/v1/sync/decisions/" {id: Uuid} "/revert"
    );
    route!(
        /// Marks one decision wrong without undoing it.
        FLAG_DECISION, flag_decision;
        "/v1/sync/decisions/" {id: Uuid} "/flag"
    );
}

#[cfg(test)]
mod tests {
    use super::{sync, worker};
    use tankovault_domain::{ProviderId, UserId};
    use uuid::Uuid;

    /// Each segment of `path` matches the template's literal segment or stands in for a
    /// placeholder, which is how axum will route it.
    fn routes_to(template: &str, path: &str) -> bool {
        let (t, p): (Vec<_>, Vec<_>) = (template.split('/').collect(), path.split('/').collect());
        t.len() == p.len()
            && t.iter().zip(&p).all(|(t, p)| {
                if t.starts_with('{') {
                    !p.is_empty() && !p.contains(['{', '}'])
                } else {
                    t == p
                }
            })
    }

    /// Every builder lands on its own template: a parameter dropped or swapped would route to
    /// a different handler, or to none, and only fail at runtime against a live peer.
    #[test]
    fn every_built_path_routes_to_its_template() {
        let user = UserId::from_uuid(Uuid::nil());
        let id = Uuid::from_u128(1);
        let cases = [
            (worker::TEST_ADAPTER, worker::test_adapter(ProviderId(id))),
            (sync::AUTHORIZE_URL, sync::authorize_url("anilist")),
            (sync::STATUS, sync::status("anilist", user)),
            (sync::LINK, sync::link("anilist")),
            (sync::PULL, sync::pull("anilist")),
            (sync::PUSH, sync::push("anilist")),
            (sync::SETTINGS, sync::settings("anilist", user)),
            (sync::CONFLICTS, sync::conflicts(user)),
            (sync::RESOLVE_CONFLICT, sync::resolve_conflict(id)),
            (sync::HISTORY, sync::history(user)),
            (sync::REVERT_DECISION, sync::revert_decision(id)),
            (sync::FLAG_DECISION, sync::flag_decision(id)),
        ];
        for (template, path) in cases {
            assert!(
                routes_to(template, &path),
                "{path} does not route to {template}"
            );
        }
        assert_eq!(
            sync::status("anilist", user),
            "/v1/sync/anilist/status/00000000-0000-0000-0000-000000000000"
        );
    }
}
