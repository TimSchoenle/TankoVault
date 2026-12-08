//! Owns the axes every control in the kit varies on.
//!
//! These are *meanings*, not appearances: nothing here knows a class name or a colour. What a
//! tone renders as is [`crate::skin`]'s business, which is what lets one component tree serve
//! more than one design system.

/// What a control means.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone {
    /// The default: no claim on attention.
    #[default]
    Neutral,
    /// The one action a screen exists for. At most one per view.
    Primary,
    /// Secondary, but still wants to be found.
    Accent,
    /// Destructive and irreversible: delete, purge, revoke, drain.
    Danger,
    /// A confirmation or healthy state.
    Positive,
    /// A caution that is not yet a failure.
    Caution,
    /// Chrome-free but still a hit target.
    Ghost,
    /// Text that happens to be clickable.
    Bare,
    /// A tone the active skin defines and this crate does not, named by the class it renders.
    ///
    /// The escape hatch that keeps the set open: add `.ik-btn.brand` to your own stylesheet and
    /// pass `Tone::Custom("brand")` without forking the kit.
    ///
    /// **The guarantee stops here.** `every_variant_has_a_rule` proves the built-in tones
    /// against `styles/inkstone.css`, the only stylesheet this crate can read. A custom token's
    /// rule lives in yours, so a typo is exactly the dead modifier this kit exists to prevent:
    /// mirror that test over your own tokens.
    Custom(&'static str),
}

impl Tone {
    /// Every tone the kit defines itself, in no particular order. [`Tone::Custom`] is not one,
    /// by construction, which is what makes this the exact set the kit's own stylesheet is
    /// answerable for. Public so a consumer can enumerate them, typically to render a gallery
    /// of a new skin against every tone it has to cover.
    pub const BUILT_IN: &'static [Self] = &[
        Self::Neutral,
        Self::Primary,
        Self::Accent,
        Self::Danger,
        Self::Positive,
        Self::Caution,
        Self::Ghost,
        Self::Bare,
    ];
}

/// How large a control is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Size {
    /// Dense: table rows, card overlays, toolbars.
    Xs,
    /// Compact: inspectors, sidebars, panel footers.
    Sm,
    /// The default body-sized control.
    #[default]
    Md,
    /// Prominent: a profile header. Only the parts that draw it say so; elsewhere it is `Md`.
    Lg,
    /// A size the active skin defines and this crate does not. See [`Tone::Custom`].
    Custom(&'static str),
}

impl Size {
    /// Every size the kit defines itself. See [`Tone::BUILT_IN`].
    pub const BUILT_IN: &'static [Self] = &[Self::Xs, Self::Sm, Self::Md, Self::Lg];
}

/// The spacing scale. A closed set, so spacing cannot drift into arbitrary pixel values.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Gap {
    /// No space.
    None,
    /// Glyph to its label.
    Xs,
    /// Controls in a group.
    Sm,
    /// The default: unrelated items on one line.
    #[default]
    Md,
    /// Separate regions.
    Lg,
}

/// Cross-axis alignment.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Align {
    /// At the leading edge.
    Start,
    /// Centred.
    #[default]
    Center,
    /// Text of different sizes sharing one line.
    Baseline,
    /// At the trailing edge.
    End,
    /// Filling the cross axis.
    Stretch,
}

/// Main-axis distribution.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Justify {
    /// Packed at the leading edge.
    #[default]
    Start,
    /// Packed in the centre.
    Center,
    /// Packed at the trailing edge.
    End,
    /// First item left, last item right: the toolbar shape.
    Between,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::{Inkstone, Part, Skin, Variant};

    /// Every tone and size the default skin can render names a class the stylesheet defines, or
    /// is listed below as a deliberate collapse onto the base class.
    ///
    /// The bug this pins: `ik-btn danger`, `ik-btn ghost`, `ik-btn vermilion` and `ik-pill
    /// ghost` were all written at call sites with no rule behind any of them, so five buttons
    /// (one of them a queue drain) drew as ordinary neutral controls.
    ///
    /// An earlier version skipped every empty modifier, and so passed while `Tone::Positive` and
    /// `Tone::Caution` on a *button* resolved to `""`: a confirm read exactly like a cancel,
    /// which is the same failure one size smaller. Do not reintroduce a blanket skip. A tone
    /// that genuinely has no modifier belongs in `BASE_IS_THE_TONE` with the reason.
    #[test]
    fn every_variant_has_a_rule() {
        /// `(part, tone)` pairs where the unmodified base class *is* the tone, with why.
        const BASE_IS_THE_TONE: &[(Part, Tone, &str)] = &[
            (
                Part::Button,
                Tone::Neutral,
                "the bordered surface button is the neutral one",
            ),
            (
                Part::IconButton,
                Tone::Neutral,
                "the bordered surface button is the neutral one",
            ),
            (
                Part::Pill,
                Tone::Neutral,
                "the bordered pill is the neutral one",
            ),
            (
                Part::Pill,
                Tone::Bare,
                "a pill is already chrome-light; `Bare` distinguishes a button from its border, \
                 and a pill has nothing further to give up",
            ),
            (
                Part::StatusDot,
                Tone::Neutral,
                "the muted dot is the neutral one",
            ),
            (
                Part::StatusDot,
                Tone::Bare,
                "a dot has no chrome to give up",
            ),
            (
                Part::Callout,
                Tone::Neutral,
                "the plain callout is the neutral one",
            ),
            (
                Part::Callout,
                Tone::Ghost,
                "a callout has no chrome-free form; it stays a neutral note",
            ),
            (
                Part::Callout,
                Tone::Bare,
                "a callout has no chrome-free form; it stays a neutral note",
            ),
            (
                Part::Toast,
                Tone::Neutral,
                "the plain toast is the neutral one",
            ),
            (
                Part::Toast,
                Tone::Ghost,
                "a toast has no chrome-free form; it stays a neutral note",
            ),
            (
                Part::Toast,
                Tone::Bare,
                "a toast has no chrome-free form; it stays a neutral note",
            ),
            (
                Part::MeterFill,
                Tone::Neutral,
                "the accent gradient is the default fill",
            ),
            (
                Part::MeterFill,
                Tone::Bare,
                "a fill has no chrome to give up",
            ),
            (
                Part::StatValue,
                Tone::Neutral,
                "a figure in the text colour is the neutral one",
            ),
            (
                Part::StatValue,
                Tone::Bare,
                "a figure has no chrome to give up",
            ),
        ];
        /// Parts that take a size, and those that take a tone.
        const SIZED: &[Part] = &[
            Part::Button,
            Part::IconButton,
            Part::Chip,
            Part::Hint,
            Part::Switch,
            Part::Avatar,
            Part::Meter,
            Part::StatValue,
            Part::LiveDot,
        ];
        const TONED: &[Part] = &[
            Part::Button,
            Part::IconButton,
            Part::Pill,
            Part::StatusDot,
            Part::Callout,
            Part::MeterFill,
            Part::StatValue,
            Part::Ring,
            Part::Toast,
        ];

        let css = include_str!("../styles/inkstone.css");
        let skin = Inkstone;
        // A part's base can be several classes (`ik-btn ik-iconbtn`); a rule on any of them counts.
        let defined = |part: Part, modifier: &str| {
            skin.part(&part)
                .split_whitespace()
                .any(|base| css.contains(&format!(".{base}.{modifier}")))
        };
        for &part in TONED {
            let base = skin.part(&part);
            for &tone in Tone::BUILT_IN {
                let modifier = skin.modifier(&part, &Variant::Tone(tone));
                assert!(
                    !modifier.is_empty()
                        || BASE_IS_THE_TONE
                            .iter()
                            .any(|(entry, allowed, _)| *entry == part && *allowed == tone),
                    "{tone:?} renders a bare `{base}`, so it is indistinguishable from \
                     `Tone::Neutral`. Add a rule, or list the pair in BASE_IS_THE_TONE with the \
                     reason that is intended"
                );
                assert!(
                    modifier.is_empty() || defined(part, modifier),
                    "{tone:?} renders `{base} {modifier}`, which no rule defines"
                );
            }
        }
        for &part in SIZED {
            for &size in Size::BUILT_IN {
                let modifier = skin.modifier(&part, &Variant::Size(size));
                assert!(
                    modifier.is_empty() || defined(part, modifier),
                    "{size:?} on {part:?} renders a class no rule defines"
                );
            }
        }
    }

    /// `StatusDot` takes a tone like a pill does, and each tone draws a different dot.
    ///
    /// The bug this pins: the skin mapped the dot's tones to `acc`, `jade` and `amber`, but the
    /// stylesheet had no rule for any of them, so every dot was jade whatever it meant. The test
    /// above only covered buttons and pills at the time.
    #[test]
    fn status_dot_tones_are_distinct() {
        let css = include_str!("../styles/inkstone.css");
        let skin = Inkstone;
        let mut seen = Vec::new();
        for tone in [
            Tone::Neutral,
            Tone::Positive,
            Tone::Danger,
            Tone::Caution,
            Tone::Ghost,
        ] {
            let modifier = skin.modifier(&Part::StatusDot, &Variant::Tone(tone));
            assert!(
                !seen.contains(&modifier),
                "{tone:?} draws the same dot as another tone"
            );
            assert!(
                modifier.is_empty() || css.contains(&format!(".ik-status-dot.{modifier} {{")),
                "{tone:?} renders `ik-status-dot {modifier}`, which no rule defines"
            );
            seen.push(modifier);
        }
    }

    /// A destructive tone is drawn from the `--danger` tokens on every part that draws it, never
    /// from the accent.
    ///
    /// The bug this pins: `Tone::Danger` rendered through `--acc`, so under the azure or amethyst
    /// accent a delete button, a failed pill and an error callout turned blue or purple.
    #[test]
    fn danger_does_not_follow_the_accent() {
        let css = include_str!("../styles/inkstone.css");
        let skin = Inkstone;
        for part in [Part::Button, Part::Pill, Part::StatusDot, Part::Callout] {
            let danger = skin.modifier(&part, &Variant::Tone(Tone::Danger));
            let accent = skin.modifier(&part, &Variant::Tone(Tone::Accent));
            assert_ne!(danger, accent, "{part:?} draws Danger as Accent");
            let base = skin.part(&part);
            let selector = format!(".{base}.{danger}");
            for (index, _) in css.match_indices(&selector) {
                let rule = &css[index..];
                let rule = &rule[..rule.find('}').unwrap_or(rule.len())];
                assert!(
                    !rule.contains("var(--acc"),
                    "`{selector}` reads an accent token: {rule}"
                );
            }
        }
    }

    /// Kit rules set no text in the raw tone colours; text takes the matching `*-ink`.
    ///
    /// The bug this pins: tinted controls set their label in `--acc3` and `--jade-bright`, which
    /// read at 9:1 on the dark ground and at 1.7:1 and 2.6:1 on Warm Paper, so the active chip,
    /// the active tab, the accent and positive pills and the field error were unreadable in the
    /// light theme while looking right in the dark one they were designed in.
    #[test]
    fn text_takes_an_ink_token() {
        let css = include_str!("../styles/inkstone.css");
        for raw in [
            "--acc)",
            "--acc3)",
            "--jade)",
            "--jade-bright)",
            "--star)",
            "--danger)",
        ] {
            for (index, _) in css.match_indices(&format!("color: var({raw}")) {
                let before = &css[..index];
                assert!(
                    before.ends_with('-'),
                    "a rule sets text in `var({raw}`; use the matching `*-ink` token"
                );
            }
        }
        assert!(!css.contains("#fff"), "a literal white bypasses `--on-acc`");
    }

    /// Every rule's font size is a step of the `--ik-size-*` scale, through a token.
    ///
    /// Before the scale, about ten literal sizes between 11px and 15px were scattered across the
    /// rules with no name, so no style could retune them and two controls meant to match drifted.
    #[test]
    fn font_sizes_come_from_the_scale() {
        let css = include_str!("../styles/inkstone.css");
        for (index, _) in css.match_indices("font-size: ") {
            let value = &css[index + "font-size: ".len()..];
            assert!(
                value.starts_with("var(--ik-"),
                "a rule sets a literal font size: `{}`",
                &value[..value.find(';').unwrap_or(value.len()).min(24)]
            );
        }
    }

    /// Every custom property a rule reads has a default in the generated token sheet, so the kit
    /// renders with no host tokens at all. The faces are the one exception: a font is the host's
    /// to ship.
    ///
    /// A `var(--ik-typo)` with no default and no host override resolves to nothing, and the
    /// declaration is dropped: a button silently loses its padding, or its border, with no error
    /// anywhere. Before the token sheet the palette had no defaults at all, so a host that missed
    /// one of the 27 colour properties got illegible controls.
    #[test]
    fn every_token_has_a_default() {
        let css = include_str!("../styles/inkstone.css");
        let tokens = include_str!("../styles/inkstone-tokens.css");
        let defined: Vec<&str> = tokens
            .match_indices("--")
            .filter_map(|(index, _)| {
                let rest = &tokens[index..];
                let end = rest.find(':')?;
                let name = &rest[..end];
                name.chars()
                    .skip(2)
                    .all(|c| c.is_ascii_alphanumeric() || c == '-')
                    .then_some(name)
            })
            .collect();
        assert!(defined.len() > 100, "the token sheet looks truncated");

        for (index, _) in css.match_indices("var(--") {
            let rest = &css[index + "var(".len()..];
            let end = rest.find([')', ',']).expect("unclosed var()");
            let name = &rest[..end];
            // A token read with a fallback (`var(--ik-font-btn, var(--ik-size-body))`) is
            // deliberately undeclared; the fallback is its own `var(` and is checked in turn. The
            // faces are the host's to ship.
            if rest[end..].starts_with(',') || name.starts_with("--font-") {
                continue;
            }
            assert!(
                defined.contains(&name),
                "`{name}` is read by a rule but has no default in `inkstone-tokens.css`"
            );
        }
    }

    /// No `--ik-*` default is declared as another token.
    ///
    /// The bug this pins: `--ik-font-btn: var(--ik-size-body)` on `:root` resolved there, so a
    /// container that set `--ik-size-body: 18px` still drew its buttons at 14px, contradicting the
    /// documented scoped restyle. A per-control token is read at the use site with its step as
    /// the fallback instead.
    #[test]
    fn no_default_is_an_alias() {
        let tokens = include_str!("../styles/inkstone-tokens.css");
        for line in tokens.lines() {
            let line = line.trim();
            if line.starts_with("--ik-") {
                assert!(
                    !line.contains("var(--ik-"),
                    "`{line}` resolves on `:root`; read it at the use site with a fallback"
                );
            }
        }
    }
}
