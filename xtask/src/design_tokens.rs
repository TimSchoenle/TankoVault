//! Owns `xtask design-tokens`: renders the kit's `tokens.json` into `inkstone-tokens.css`, and
//! measures every contrast pair the file declares in every theme and accent. `repo-lint` runs
//! both as a check; this command is the writer.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The source, relative to the workspace root.
pub(crate) const SOURCE: &str = "web/frontend/crates/inkstone-ui/styles/tokens.json";
/// The generated stylesheet, relative to the workspace root.
pub(crate) const OUTPUT: &str = "web/frontend/crates/inkstone-ui/styles/inkstone-tokens.css";

#[derive(Debug, Deserialize)]
pub(crate) struct Tokens {
    themes: Vec<Theme>,
    color: Vec<ColorToken>,
    accents: Vec<BTreeMap<String, String>>,
    contrast: Vec<ContrastRule>,
    metrics: Vec<MetricGroup>,
}

#[derive(Debug, Deserialize)]
struct Theme {
    id: String,
    name: String,
    selector: String,
    #[serde(rename = "colorScheme")]
    color_scheme: String,
}

#[derive(Debug, Deserialize)]
struct ColorToken {
    name: String,
    #[serde(default)]
    note: Option<String>,
    /// Theme id to value; the first theme's entry is required.
    #[serde(flatten)]
    values: BTreeMap<String, Value>,
}

/// A token value: a CSS string (with `{name}` references) or an sRGB mix of two of them.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Value {
    Css(String),
    Mix { mix: (String, u8, String) },
}

#[derive(Debug, Deserialize)]
struct ContrastRule {
    rule: String,
    #[serde(default)]
    fg: Vec<String>,
    #[serde(default)]
    on: Vec<String>,
    #[serde(default)]
    pairs: Vec<(String, String)>,
    min: f64,
    #[serde(default, rename = "minByTheme")]
    min_by_theme: BTreeMap<String, f64>,
    /// The themes the rule holds in; every theme when empty.
    #[serde(default)]
    themes: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct MetricGroup {
    group: String,
    #[serde(default)]
    note: Option<String>,
    tokens: Vec<(String, String)>,
}

/// One pair under its floor.
#[derive(Debug, PartialEq)]
pub(crate) struct Shortfall {
    pub(crate) detail: String,
}

/// Reads and parses the source.
///
/// # Errors
/// The file is missing or does not match the schema.
pub(crate) fn load(root: &Path) -> anyhow::Result<Tokens> {
    let path = root.join(SOURCE);
    let text = std::fs::read_to_string(&path)
        .map_err(|error| anyhow::anyhow!("reading {}: {error}", path.display()))?;
    parse(&text)
}

fn parse(text: &str) -> anyhow::Result<Tokens> {
    let tokens: Tokens = serde_json::from_str(text)?;
    let first = tokens
        .themes
        .first()
        .ok_or_else(|| anyhow::anyhow!("tokens.json declares no theme"))?;
    if tokens.accents.is_empty() {
        anyhow::bail!("tokens.json declares no accent");
    }
    for token in &tokens.color {
        if !token.values.contains_key(&first.id) {
            anyhow::bail!("colour token {} has no {} value", token.name, first.id);
        }
        for theme in token.values.keys() {
            if !tokens.themes.iter().any(|known| &known.id == theme) {
                anyhow::bail!("colour token {} names unknown theme {theme}", token.name);
            }
        }
    }
    Ok(tokens)
}

/// Writes the stylesheet after checking contrast, so a failing palette never lands.
///
/// # Errors
/// An unreadable source, a pair under its floor, or a failed write.
pub(crate) fn run(root: &Path) -> anyhow::Result<()> {
    let tokens = load(root)?;
    let shortfalls = contrast(&tokens)?;
    if !shortfalls.is_empty() {
        let list: Vec<String> = shortfalls.into_iter().map(|s| s.detail).collect();
        anyhow::bail!("contrast below the floor:\n  {}", list.join("\n  "));
    }
    let out: PathBuf = root.join(OUTPUT);
    std::fs::write(&out, render(&tokens))?;
    println!("wrote {}", out.display());
    Ok(())
}

/// Renders the stylesheet.
pub(crate) fn render(tokens: &Tokens) -> String {
    let mut css = String::from(
        "/*\n * Inkstone's tokens: the default palette and the style surface.\n *\n \
         * GENERATED from tokens.json by `cargo run -p xtask -- design-tokens`. Edit the JSON, not\n \
         * this file; `xtask repo-lint` fails when the two disagree.\n */\n",
    );
    let default_accent = &tokens.accents[0];
    for (index, theme) in tokens.themes.iter().enumerate() {
        let _ = writeln!(css, "\n/* {} */\n{} {{", theme.name, theme.selector);
        let _ = writeln!(css, "  color-scheme: {};", theme.color_scheme);
        for token in &tokens.color {
            let Some(value) = token.values.get(&theme.id) else {
                continue;
            };
            if let (0, Some(note)) = (index, &token.note) {
                comment(&mut css, note);
            }
            let _ = writeln!(css, "  --{}: {};", token.name, css_value(value));
        }
        if index == 0 {
            for (key, value) in default_accent.iter().filter(|(key, _)| *key != "id") {
                let _ = writeln!(css, "  --{key}: {};", references(value));
            }
        }
        css.push_str("}\n");
        if index == 0 {
            render_aliases(&mut css, tokens, &theme.id);
        }
    }
    // The default accent is redeclared too, so a nested `[data-accent]` region can return to it.
    css.push_str("\n/* Accents: [data-accent] on any element re-tints every theme below it. */\n");
    for accent in &tokens.accents {
        let id = accent.get("id").map_or("", String::as_str);
        let body: Vec<String> = accent
            .iter()
            .filter(|(key, _)| *key != "id")
            .map(|(key, value)| format!("--{key}: {};", references(value)))
            .collect();
        let _ = writeln!(css, "[data-accent=\"{id}\"] {{ {} }}", body.join(" "));
    }
    css.push_str("\n/* The style surface: shape, density, type, tint and motion. */\n:root {\n");
    for (index, group) in tokens.metrics.iter().enumerate() {
        if index > 0 {
            css.push('\n');
        }
        let _ = writeln!(css, "  /* --- {} --- */", group.group);
        if let Some(note) = &group.note {
            comment(&mut css, note);
        }
        for (name, value) in &group.tokens {
            let _ = writeln!(css, "  --{name}: {};", references(value));
        }
    }
    css.push_str("}\n");
    css
}

/// Redeclares every base-theme token that reads another, on any element carrying an appearance
/// attribute.
///
/// A custom property that reads another resolves where it is declared, so on `:root` alone
/// `--acc-ink` and `--ring` froze at the default accent whenever `[data-accent]` sat on a
/// descendant: the desktop build puts it on `.ik-desktop-root`. Emitted before the other themes,
/// which override these at equal specificity.
fn render_aliases(css: &mut String, tokens: &Tokens, base: &str) {
    let aliases: Vec<String> = tokens
        .color
        .iter()
        .filter_map(|token| {
            let value = token.values.get(base)?;
            let reads = match value {
                Value::Css(text) => text.contains('{'),
                Value::Mix { .. } => true,
            };
            reads.then(|| format!("  --{}: {};", token.name, css_value(value)))
        })
        .collect();
    if aliases.is_empty() {
        return;
    }
    css.push_str(
        "\n/* The base theme's aliases again, so they resolve against the accent of whichever\n \
         * element carries the appearance attributes. */\n[data-theme], [data-accent] {\n",
    );
    for line in aliases {
        css.push_str(&line);
        css.push('\n');
    }
    css.push_str("}\n");
}

/// Writes `note` as an indented block comment wrapped at 100 columns.
fn comment(css: &mut String, note: &str) {
    let mut line = String::from("  /*");
    for word in note.split_whitespace() {
        if line.len() + word.len() + 1 > 97 {
            css.push_str(&line);
            css.push('\n');
            line = String::from("   *");
        }
        line.push(' ');
        line.push_str(word);
    }
    css.push_str(&line);
    css.push_str(" */\n");
}

fn css_value(value: &Value) -> String {
    match value {
        Value::Css(text) => references(text),
        Value::Mix {
            mix: (a, percent, b),
        } => format!(
            "color-mix(in srgb, {} {percent}%, {})",
            references(a),
            references(b)
        ),
    }
}

/// Rewrites every `{name}` into `var(--name)`.
fn references(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start..].find('}') {
            let _ = write!(out, "var(--{})", &rest[start + 1..start + end]);
            rest = &rest[start + end + 1..];
        } else {
            out.push_str(&rest[start..]);
            rest = "";
        }
    }
    out.push_str(rest);
    out
}

/// Every declared pair under its floor, across every theme and accent.
///
/// # Errors
/// A pair names a token that does not resolve to an opaque hex colour.
pub(crate) fn contrast(tokens: &Tokens) -> anyhow::Result<Vec<Shortfall>> {
    let mut shortfalls = Vec::new();
    for theme in &tokens.themes {
        for accent in &tokens.accents {
            let accent_id = accent.get("id").map_or("", String::as_str);
            let resolve = |name: &str| resolve(tokens, &theme.id, accent, name, 0);
            for rule in &tokens.contrast {
                if !rule.themes.is_empty() && !rule.themes.contains(&theme.id) {
                    continue;
                }
                let floor = rule
                    .min_by_theme
                    .get(&theme.id)
                    .copied()
                    .unwrap_or(rule.min);
                let mut pairs = rule.pairs.clone();
                for fg in &rule.fg {
                    for on in &rule.on {
                        pairs.push((fg.clone(), on.clone()));
                    }
                }
                for (fg, on) in pairs {
                    let ratio = ratio(resolve(&fg)?, resolve(&on)?);
                    if ratio + 1e-9 < floor {
                        shortfalls.push(Shortfall {
                            detail: format!(
                                "{} ({}, {accent_id}): --{fg} on --{on} is {ratio:.2}:1, needs {floor}:1",
                                rule.rule, theme.id
                            ),
                        });
                    }
                }
            }
        }
    }
    Ok(shortfalls)
}

type Rgb = [f64; 3];

fn resolve(
    tokens: &Tokens,
    theme: &str,
    accent: &BTreeMap<String, String>,
    name: &str,
    depth: u8,
) -> anyhow::Result<Rgb> {
    if depth > 8 {
        anyhow::bail!("--{name} is part of a reference cycle");
    }
    if let Some(value) = accent.get(name).filter(|_| name != "id") {
        return resolve_value(tokens, theme, accent, &Value::Css(value.clone()), depth);
    }
    let token = tokens
        .color
        .iter()
        .find(|token| token.name == name)
        .ok_or_else(|| anyhow::anyhow!("--{name} is not a colour token"))?;
    let value = token
        .values
        .get(theme)
        .or_else(|| token.values.get(&tokens.themes[0].id))
        .ok_or_else(|| anyhow::anyhow!("--{name} has no value"))?;
    resolve_value(tokens, theme, accent, value, depth)
}

fn resolve_value(
    tokens: &Tokens,
    theme: &str,
    accent: &BTreeMap<String, String>,
    value: &Value,
    depth: u8,
) -> anyhow::Result<Rgb> {
    match value {
        Value::Css(text) => {
            if let Some(name) = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')) {
                return resolve(tokens, theme, accent, name, depth + 1);
            }
            hex(text).ok_or_else(|| anyhow::anyhow!("{text} is not an opaque hex colour"))
        }
        Value::Mix {
            mix: (a, percent, b),
        } => {
            let a = resolve_value(tokens, theme, accent, &Value::Css(a.clone()), depth + 1)?;
            let b = resolve_value(tokens, theme, accent, &Value::Css(b.clone()), depth + 1)?;
            let weight = f64::from(*percent) / 100.0;
            // `color-mix(in srgb, …)` interpolates the encoded channels, not linear light.
            Ok([0, 1, 2].map(|i| a[i] * weight + b[i] * (1.0 - weight)))
        }
    }
}

fn hex(text: &str) -> Option<Rgb> {
    let digits = text.strip_prefix('#')?;
    let expanded: String = match digits.len() {
        3 => digits.chars().flat_map(|c| [c, c]).collect(),
        6 => digits.to_owned(),
        _ => return None,
    };
    let channel = |i: usize| {
        u8::from_str_radix(expanded.get(i..i + 2)?, 16)
            .ok()
            .map(|v| f64::from(v) / 255.0)
    };
    Some([channel(0)?, channel(2)?, channel(4)?])
}

/// The WCAG 2 contrast ratio.
fn ratio(a: Rgb, b: Rgb) -> f64 {
    let luminance = |c: Rgb| {
        let linear = |v: f64| {
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
    };
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r##"{
      "themes": [
        {"id": "dark", "name": "D", "selector": ":root", "colorScheme": "dark"},
        {"id": "light", "name": "L", "selector": "[data-theme=\"light\"]", "colorScheme": "light"}
      ],
      "color": [
        {"name": "bg", "dark": "#000000", "light": "#ffffff"},
        {"name": "text", "dark": "#ffffff", "light": "#000000"},
        {"name": "ink", "dark": "{acc}", "light": {"mix": ["{acc}", 50, "#000"]}}
      ],
      "accents": [{"id": "red", "acc": "#ff0000"}, {"id": "grey", "acc": "#444444"}],
      "contrast": [{"rule": "text", "fg": ["text", "ink"], "on": ["bg"], "min": 4.5}],
      "metrics": [{"group": "Space", "tokens": [["s", "2px"], ["pad", "{s} {s}"]]}]
    }"##;

    #[test]
    fn the_ratio_matches_the_wcag_endpoints() {
        assert!((ratio([0.0; 3], [1.0; 3]) - 21.0).abs() < 1e-9);
        assert!((ratio([0.5; 3], [0.5; 3]) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn references_and_mixes_render_as_css() {
        let css = render(&parse(MINIMAL).unwrap());
        assert!(css.contains("--ink: var(--acc);"), "{css}");
        assert!(
            css.contains("--ink: color-mix(in srgb, var(--acc) 50%, #000);"),
            "{css}"
        );
        assert!(css.contains("--pad: var(--s) var(--s);"), "{css}");
        assert!(
            css.contains("[data-accent=\"grey\"] { --acc: #444444; }"),
            "{css}"
        );
    }

    /// The bug this pins: aliases declared on `:root` alone resolved there, so on the desktop
    /// build, whose `[data-accent]` sits on `.ik-desktop-root`, focus rings and accent text kept
    /// the default accent. They are redeclared on the attribute selectors, before the next theme.
    #[test]
    fn aliases_resolve_where_the_accent_is_set() {
        let css = render(&parse(MINIMAL).unwrap());
        let block = css
            .split_once("[data-theme], [data-accent] {")
            .expect("an alias block")
            .1;
        assert!(block.starts_with("\n  --ink: var(--acc);\n}"), "{css}");
        assert!(
            css.find("[data-theme], [data-accent]") < css.find("/* L */"),
            "the alias block must precede the next theme"
        );
    }

    /// The bug this pins: the default accent lived only on `:root`, so a region nested under
    /// another `[data-accent]` had no selector that set it back, and the `/kit` gallery's
    /// vermilion column rendered in whatever accent its ancestor carried.
    #[test]
    fn the_default_accent_has_its_own_block() {
        let css = render(&parse(MINIMAL).unwrap());
        assert!(
            css.contains("[data-accent=\"red\"] { --acc: #ff0000; }"),
            "{css}"
        );
    }

    /// The gate measures each accent separately: `--ink` passes with the red accent on the dark
    /// ground and fails with the grey one, so a check of the default accent alone would miss it.
    #[test]
    fn contrast_is_measured_per_accent() {
        let shortfalls = contrast(&parse(MINIMAL).unwrap()).unwrap();
        let details: Vec<&str> = shortfalls.iter().map(|s| s.detail.as_str()).collect();
        assert!(
            details.iter().any(|d| d.contains("(dark, grey): --ink")),
            "{details:?}"
        );
        assert!(
            !details.iter().any(|d| d.contains("(dark, red)")),
            "{details:?}"
        );
    }

    #[test]
    fn a_token_without_a_base_value_is_refused() {
        let broken = MINIMAL.replace(r##""dark": "#000000", "light""##, r#""light""#);
        assert!(parse(&broken).is_err());
    }

    /// The committed palette clears every floor it declares.
    #[test]
    fn the_shipped_palette_meets_its_floors() {
        let tokens = load(crate::workspace_root()).unwrap();
        let shortfalls = contrast(&tokens).unwrap();
        assert!(shortfalls.is_empty(), "{shortfalls:?}");
    }

    /// A percentage token's value as a weight, read from the colour or metric tables.
    fn weight(tokens: &Tokens, theme: &str, name: &str) -> f64 {
        let color = tokens
            .color
            .iter()
            .find(|token| token.name == name)
            .and_then(|token| {
                token
                    .values
                    .get(theme)
                    .or_else(|| token.values.get(&tokens.themes[0].id))
            });
        let text = match color {
            Some(Value::Css(text)) => text.clone(),
            Some(Value::Mix { .. }) => panic!("--{name} is a colour, not a percentage"),
            None => tokens
                .metrics
                .iter()
                .flat_map(|group| &group.tokens)
                .find(|(token, _)| token == name)
                .map_or_else(
                    || panic!("--{name} is not a token"),
                    |(_, value)| value.clone(),
                ),
        };
        text.strip_suffix('%')
            .and_then(|number| number.parse::<f64>().ok())
            .unwrap_or_else(|| panic!("--{name} is {text}, not a percentage"))
            / 100.0
    }

    /// The bug this pins: in Ink Contrast the danger button's 55% edge, drawn over the button's
    /// own danger tint, measured 2.6:1 on `--surface-2`, under the theme's 3:1 control-edge
    /// floor. The contrast table can only check opaque pairs, so this composites the edge as
    /// `.ik-btn.danger` draws it: `max(--ik-edge-strong, --danger-edge-floor)` of `--danger` over
    /// `--ik-tint-btn-danger` of `--danger` over the ground.
    #[test]
    fn the_ink_contrast_danger_button_edge_clears_three_to_one() {
        let tokens = load(crate::workspace_root()).unwrap();
        let theme = "contrast";
        let accent = &tokens.accents[0];
        let colour = |name: &str| resolve(&tokens, theme, accent, name, 0).unwrap();
        let over = |top: Rgb, alpha: f64, under: Rgb| {
            [0, 1, 2].map(|i| top[i] * alpha + under[i] * (1.0 - alpha))
        };
        let danger = colour("danger");
        let tint = weight(&tokens, theme, "ik-tint-btn-danger");
        let edge = weight(&tokens, theme, "ik-edge-strong").max(weight(
            &tokens,
            theme,
            "danger-edge-floor",
        ));
        for ground in ["bg", "rail", "surface", "surface-2"] {
            let ground_rgb = colour(ground);
            let border = over(danger, edge, over(danger, tint, ground_rgb));
            let measured = ratio(border, ground_rgb);
            assert!(
                measured >= 3.0,
                "danger button edge on --{ground} is {measured:.2}:1, needs 3:1"
            );
        }
    }
}
