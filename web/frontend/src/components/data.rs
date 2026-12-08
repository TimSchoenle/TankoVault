//! Owns the provider health pill.

use crate::i18n::use_i18n;
use crate::models::ProviderState;
use dioxus::prelude::*;
use inkstone_ui::{Pill, Tone};
#[component]
pub(crate) fn HealthPill(state: Option<ProviderState>) -> Element {
    let i18n = use_i18n();
    let tone = match state {
        Some(ProviderState::Active) => Tone::Positive,
        Some(ProviderState::Blocked | ProviderState::Disabled) => Tone::Danger,
        _ => Tone::Neutral,
    };
    // The wire token doubles as the catalogue key, so the colour and the word cannot drift into
    // two separate enumerations.
    let label = state.map_or_else(
        || i18n.t("console.providerState.unknown"),
        |state| i18n.t(&format!("console.providerState.{state}")),
    );
    rsx! {
        Pill { tone, class: "ik-pill-tiny", "{label}" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    /// `HealthPill` derives its catalogue key from `Display`, and `stats.rs` recovers the enum
    /// from the wire string with `FromStr`. Both are generated, so this pins that they agree:
    /// a mismatch would render `Key 'console.providerState.…' not found` to an operator.
    #[test]
    fn provider_state_tokens_round_trip() {
        for state in [
            ProviderState::Active,
            ProviderState::Degraded,
            ProviderState::Challenged,
            ProviderState::Solving,
            ProviderState::Blocked,
            ProviderState::Disabled,
        ] {
            assert_eq!(
                ProviderState::from_str(&state.to_string()).ok(),
                Some(state)
            );
        }
    }
}
