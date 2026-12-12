//! Owns the configuration surface, read out of the config structs themselves: [`Table`]/[`walk`]
//! descend `#[derive(Deserialize)]` structs from each service's root `Config`, and
//! [`direct_env_keys`] finds the keys no config struct has a field for: `std::env::var("…")`
//! call sites that bypass the layering, and the loader-builder calls that name the variables
//! driving it. The walker **refuses** any `serde` attribute it doesn't model (`alias`,
//! `rename_all`) instead of guessing, since a gate that quietly mis-derives blesses a wrong
//! document with a green tick.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context as _, Result, bail};

/// One struct the walker can descend into.
struct Block {
    /// Where it was parsed from. Only used to name both sides of a collision.
    origin: String,
    fields: Vec<Field>,
}

/// One field of a [`Block`], reduced to what key derivation needs.
struct Field {
    /// The key figment matches: the field name, or its `#[serde(rename = "…")]`.
    key: String,
    /// The declared type, `Option`/`Box` already unwrapped. `None` for a type that cannot
    /// name a struct at all (a tuple, a reference), which is always a leaf.
    ty: Option<TypeRef>,
    /// `#[serde(flatten)]`: the field contributes its own block's keys at *this* level, so
    /// [`Scope::descend`] does not push [`Self::key`] onto the path.
    flatten: bool,
    /// `#[config(nested)]`: the `Describe` derive treats the field as a block, so the walker must
    /// find one.
    nested: bool,
}

/// A field's type path, reduced to the qualifier and the name.
struct TypeRef {
    /// The segment before the name, when the type was written qualified
    /// (`tankovault_config` in `tankovault_config::SecurityConfig`).
    qualifier: Option<String>,
    /// The final segment.
    name: String,
}

/// Every `#[derive(Deserialize)]` struct parsed from a set of source files, by name.
///
/// A name can map to more than one definition: two services may each declare a `Config`, and
/// nothing stops an unrelated DTO from colliding with a config block. The ambiguity is only an
/// error if a walk actually reaches it, so it is recorded, not rejected on sight.
#[derive(Default)]
pub(super) struct Table {
    blocks: BTreeMap<String, Vec<Block>>,
    /// Cargo features of the parsed crate this workspace leaves off: a field behind
    /// `#[cfg(feature = "…")]` naming one does not exist in the build, so it is no key.
    off: Vec<String>,
}

impl Table {
    /// A table for a crate built without `off` features.
    pub(super) fn without_features(off: &[&str]) -> Self {
        Self {
            blocks: BTreeMap::new(),
            off: off.iter().map(|f| (*f).to_owned()).collect(),
        }
    }

    /// Parses every `.rs` file under `dir`, recursively.
    ///
    /// # Errors
    /// An unreadable file, a file that does not parse as Rust, or a `serde` attribute the
    /// walker cannot model.
    pub(super) fn parse_dir(&mut self, dir: &Path) -> Result<()> {
        for path in rust_sources(dir)? {
            self.parse_file(&path)?;
        }
        Ok(())
    }

    /// Parses one `.rs` file.
    ///
    /// # Errors
    /// As [`Self::parse_dir`].
    pub(super) fn parse_file(&mut self, path: &Path) -> Result<()> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let file = syn::parse_file(&text)
            .with_context(|| format!("parsing {} as Rust", path.display()))?;
        let origin = path.display().to_string();
        collect(&file.items, &origin, &self.off, &mut self.blocks)
            .with_context(|| format!("in {}", path.display()))
    }

    fn get(&self, name: &str) -> Option<&[Block]> {
        self.blocks.get(name).map(Vec::as_slice)
    }
}

/// Config blocks declared by crates outside this workspace, keyed by the name a type path uses
/// for the crate (`terrace_legal` in `terrace_legal::LegalConfig`).
#[derive(Default)]
pub(super) struct External {
    crates: BTreeMap<String, Table>,
}

impl External {
    /// Registers `table` as the blocks of the crate a type path names as `ident`.
    pub(super) fn insert(&mut self, ident: &str, table: Table) {
        self.crates.insert(ident.to_owned(), table);
    }

    fn get(&self, ident: &str) -> Option<(&str, &Table)> {
        self.crates
            .get_key_value(ident)
            .map(|(name, table)| (name.as_str(), table))
    }
}

/// The tables one walk resolves against.
struct Scope<'a> {
    local: &'a Table,
    shared: &'a Table,
    external: &'a External,
}

/// A block found by [`Scope::resolve`], with the external crate it was declared in, if any.
struct Found<'a> {
    block: &'a Block,
    /// A bare type name inside an external block names that crate's type, not a workspace one.
    within: Option<&'a str>,
}

/// Every environment key a service reads through `tankovault_config::load`, derived by
/// descending from its root config struct.
///
/// `local` is that service's own source; `shared` is `crates/config` and the one domain type a
/// config struct names. A bare type name resolves against `local` first and `shared` second,
/// which is how `DatabaseConfig` (imported) and `AuthConfig` (declared next to `Config`) can sit
/// in the same struct, but a name present in *both* is an error instead of a coin toss. A type
/// qualified by a crate in `external` resolves there, and so does every bare name beneath it.
///
/// # Errors
/// An unresolvable ambiguity, a `serde` attribute the walker cannot model, a cycle, or a
/// `#[config(nested)]` field whose block cannot be found.
pub(super) fn walk(
    local: &Table,
    shared: &Table,
    external: &External,
    root: &str,
) -> Result<BTreeSet<String>> {
    let scope = Scope {
        local,
        shared,
        external,
    };
    let found = scope
        .resolve(root, None, None)?
        .ok_or_else(|| anyhow::anyhow!("no `#[derive(Deserialize)]` struct named `{root}`"))?;
    let mut keys = BTreeSet::new();
    let mut path = Vec::new();
    let mut stack = Vec::new();
    scope.descend(root, &found, &mut path, &mut stack, &mut keys)?;
    Ok(keys)
}

impl<'a> Scope<'a> {
    fn descend(
        &self,
        name: &str,
        found: &Found<'a>,
        path: &mut Vec<String>,
        stack: &mut Vec<String>,
        keys: &mut BTreeSet<String>,
    ) -> Result<()> {
        if stack.iter().any(|s| s == name) {
            bail!(
                "config struct `{name}` contains itself: {} -> {name}",
                stack.join(" -> ")
            );
        }

        stack.push(name.to_owned());
        for field in &found.block.fields {
            // A field whose type names a struct in a table is a nested block; anything else (a
            // scalar, a `Vec`, an enum) is a value figment parses directly.
            let nested = match field.ty.as_ref() {
                Some(ty) => self
                    .resolve(&ty.name, ty.qualifier.as_deref(), found.within)?
                    .map(|inner| (ty, inner)),
                None => None,
            };
            // The derive's own claim that this is a block. Without this a block the walker cannot
            // see (one declared in a crate it was not told about) is a leaf, and the document
            // is checked against one key where the code reads many.
            if field.nested && nested.is_none() {
                bail!(
                    "`{name}`'s field `{}` is `#[config(nested)]`, but its type names no \
                     `#[derive(Deserialize)]` struct the walker can read; if it lives in \
                     another crate, add that crate to `config_docs::EXTERNAL`",
                    field.key
                );
            }
            // A flattened field owns no segment of its own: serde merges its block into this
            // one, so its keys are derived at this level. That only holds for a block:
            // `#[serde(flatten)]` over a map collects whatever keys the input happens to carry,
            // which no walk can enumerate, so it is refused, not derived as empty.
            if field.flatten {
                let Some((ty, inner)) = nested else {
                    bail!(
                        "`{name}`'s field `{}` is `#[serde(flatten)]` over something that is \
                         not a config block, so the keys it answers to cannot be derived",
                        field.key
                    );
                };
                self.descend(&ty.name, &inner, path, stack, keys)?;
                continue;
            }
            path.push(field.key.clone());
            if let Some((ty, inner)) = nested {
                self.descend(&ty.name, &inner, path, stack, keys)?;
            } else {
                keys.insert(format!("TANKOVAULT_{}", path.join("__").to_uppercase()));
            }
            path.pop();
        }
        stack.pop();
        Ok(())
    }

    /// Looks a type name up.
    ///
    /// `Ok(None)` means "not a config block" (a `String`, a `Vec`, an enum), which is the common
    /// case and is what makes a field a leaf.
    fn resolve(
        &self,
        name: &str,
        qualifier: Option<&str>,
        within: Option<&'a str>,
    ) -> Result<Option<Found<'a>>> {
        let found = |block: Option<&'a Block>, within: Option<&'a str>| {
            block.map(|block| Found { block, within })
        };
        // A type written `tankovault_config::X` names the shared crate and nothing else, so a
        // service-local struct of the same name cannot shadow it.
        if qualifier.is_some_and(|q| q.starts_with("tankovault_")) {
            return Ok(found(one(self.shared.get(name), name)?, None));
        }
        // An external crate's type, named by its crate or reached from inside one of its blocks;
        // `crate::X` inside an external block names that same crate.
        let qualifier = qualifier.filter(|q| !matches!(*q, "crate" | "self" | "super"));
        if let Some((ident, table)) = qualifier.or(within).and_then(|q| self.external.get(q)) {
            return Ok(found(one(table.get(name), name)?, Some(ident)));
        }
        match (self.local.get(name), self.shared.get(name)) {
            (Some(_), Some(_)) => bail!(
                "`{name}` is declared both in this service and in the shared config crate; \
                 write the field's type as a qualified path so which one is meant is not a guess"
            ),
            (Some(blocks), None) | (None, Some(blocks)) => {
                Ok(found(one(Some(blocks), name)?, None))
            }
            (None, None) => Ok(None),
        }
    }
}

fn one<'a>(blocks: Option<&'a [Block]>, name: &str) -> Result<Option<&'a Block>> {
    match blocks {
        None | Some([]) => Ok(None),
        Some([only]) => Ok(Some(only)),
        Some(many) => bail!(
            "`{name}` is declared {} times ({}); the walker cannot tell which one a field means",
            many.len(),
            many.iter()
                .map(|b| b.origin.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

// --- parsing -------------------------------------------------------------------------------

fn collect(
    items: &[syn::Item],
    origin: &str,
    off: &[String],
    out: &mut BTreeMap<String, Vec<Block>>,
) -> Result<()> {
    for item in items {
        match item {
            // Inline `mod x { … }`; a `mod x;` is reached as its own file by `parse_dir`.
            syn::Item::Mod(m) => {
                if let Some((_, inner)) = &m.content {
                    collect(inner, origin, off, out)?;
                }
            }
            syn::Item::Struct(s) => {
                if let Some(block) =
                    block_from(s, origin, off).with_context(|| format!("struct `{}`", s.ident))?
                {
                    out.entry(s.ident.to_string()).or_default().push(block);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// A struct becomes a [`Block`] only if it derives `Deserialize` and has named fields.
///
/// The derive requirement is what keeps the hundreds of unrelated structs in a service's tree
/// out of the table, and it is not merely a filter: a struct that does not derive `Deserialize`
/// cannot be a configuration block in the first place.
fn block_from(item: &syn::ItemStruct, origin: &str, off: &[String]) -> Result<Option<Block>> {
    let syn::Fields::Named(named) = &item.fields else {
        return Ok(None);
    };
    let attrs = expand_cfg_attr(&item.attrs)?;
    if !derives_deserialize(&attrs) {
        return Ok(None);
    }
    reject_container_renames(&attrs)?;

    let mut fields = Vec::with_capacity(named.named.len());
    for field in &named.named {
        let ident = field
            .ident
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("named fields have idents"))?;
        if gated_off(&field.attrs, off) {
            continue;
        }
        let meta = expand_cfg_attr(&field.attrs)
            .and_then(|attrs| field_serde(&attrs))
            .with_context(|| format!("field `{ident}`"))?;
        if meta.skip {
            continue;
        }
        fields.push(Field {
            key: meta.rename.unwrap_or_else(|| ident.to_string()),
            ty: type_ref(&field.ty),
            flatten: meta.flatten,
            nested: meta.nested,
        });
    }
    Ok(Some(Block {
        origin: origin.to_owned(),
        fields,
    }))
}

/// Whether a `#[cfg(feature = "x")]` among `attrs` names a feature in `off`.
fn gated_off(attrs: &[syn::Attribute], off: &[String]) -> bool {
    attrs.iter().any(|attr| {
        let Ok(syn::Meta::NameValue(nv)) = attr.parse_args::<syn::Meta>() else {
            return false;
        };
        attr.path().is_ident("cfg")
            && nv.path.is_ident("feature")
            && matches!(&nv.value, syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. })
                if off.iter().any(|f| *f == s.value()))
    })
}

/// `attrs` with every `#[cfg_attr(predicate, a, b)]` replaced by `#[a]` and `#[b]`.
///
/// Every predicate is taken as true: a dependency's configuration types derive `Deserialize` and
/// carry their `serde` and `config` attributes behind its own features (tessera's `serde` and
/// `describe`), which this workspace turns on wherever it nests them.
fn expand_cfg_attr(attrs: &[syn::Attribute]) -> Result<Vec<syn::Attribute>> {
    let mut out = Vec::with_capacity(attrs.len());
    for attr in attrs {
        if !attr.path().is_ident("cfg_attr") {
            out.push(attr.clone());
            continue;
        }
        let metas = attr.parse_args_with(
            syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
        )?;
        for meta in metas.into_iter().skip(1) {
            out.push(syn::Attribute {
                meta,
                ..attr.clone()
            });
        }
    }
    Ok(out)
}

fn derives_deserialize(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let mut found = false;
        attr.path().is_ident("derive")
            && attr
                .parse_nested_meta(|meta| {
                    if meta
                        .path
                        .segments
                        .last()
                        .is_some_and(|s| s.ident == "Deserialize")
                    {
                        found = true;
                    }
                    Ok(())
                })
                .is_ok()
            && found
    })
}

/// Container-level `serde` attributes that would rewrite every key beneath them.
fn reject_container_renames(attrs: &[syn::Attribute]) -> Result<()> {
    for attr in attrs {
        if !attr.path().is_ident("serde") {
            continue;
        }
        let mut offender = None;
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename_all") || meta.path.is_ident("rename_all_fields") {
                offender = meta.path.get_ident().map(ToString::to_string);
            }
            skip_value(&meta)
        })?;
        if let Some(name) = offender {
            bail!(
                "`#[serde({name} = …)]` rewrites every key in this struct; teach \
                 `config_docs::surface` how before using it, or the derived surface is wrong"
            );
        }
    }
    Ok(())
}

#[derive(Default)]
struct FieldMeta {
    rename: Option<String>,
    skip: bool,
    flatten: bool,
    nested: bool,
}

fn field_serde(attrs: &[syn::Attribute]) -> Result<FieldMeta> {
    let mut out = FieldMeta::default();
    let mut unsupported = None;
    for attr in attrs {
        if attr.path().is_ident("config") {
            attr.parse_nested_meta(|meta| {
                if meta.path.is_ident("nested") {
                    out.nested = true;
                }
                skip_any_value(&meta)
            })?;
            continue;
        }
        if !attr.path().is_ident("serde") {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("rename") {
                out.rename = Some(meta.value()?.parse::<syn::LitStr>()?.value());
            } else if meta.path.is_ident("skip") || meta.path.is_ident("skip_deserializing") {
                out.skip = true;
            } else if meta.path.is_ident("flatten") {
                out.flatten = true;
            } else if meta.path.is_ident("alias") {
                unsupported = meta.path.get_ident().map(ToString::to_string);
                skip_value(&meta)?;
            } else {
                skip_value(&meta)?;
            }
            Ok(())
        })?;
    }
    if let Some(name) = unsupported {
        bail!(
            "`#[serde({name})]` changes which keys this field answers to; teach \
             `config_docs::surface` how before using it, or the derived surface is wrong"
        );
    }
    Ok(out)
}

/// Consumes a `= value` or `(…)` payload so `parse_nested_meta` can reach the next entry.
///
/// Without this, an attribute the walker does not care about (`default = "…"`,
/// `deserialize_with = "…"`) is a parse error instead of something ignored.
fn skip_value(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<()> {
    if meta.input.peek(syn::Token![=]) {
        meta.value()?.parse::<syn::Expr>()?;
    } else if meta.input.peek(syn::token::Paren) {
        meta.parse_nested_meta(|nested| skip_value(&nested))?;
    }
    Ok(())
}

/// As [`skip_value`], for an attribute whose lists hold literals as well as idents
/// (`#[config(values("none", "accept"))]`).
fn skip_any_value(meta: &syn::meta::ParseNestedMeta<'_>) -> syn::Result<()> {
    if meta.input.peek(syn::Token![=]) {
        meta.value()?.parse::<syn::Expr>()?;
    } else if meta.input.peek(syn::token::Paren) {
        let content;
        syn::parenthesized!(content in meta.input);
        content.step(|cursor| {
            let mut rest = *cursor;
            while let Some((_, next)) = rest.token_tree() {
                rest = next;
            }
            Ok(((), rest))
        })?;
    }
    Ok(())
}

/// Reduces a declared type to the name a lookup can use.
///
/// `Option<T>` and `Box<T>` are transparent to figment, so they unwrap: `Option<NatsConfig>`
/// on the API's `Config` still contributes `TANKOVAULT_NATS__URL`. `Vec<T>` and `HashMap<K, V>`
/// deliberately do not: a list is one value figment parses as JSON, not a nested block.
fn type_ref(ty: &syn::Type) -> Option<TypeRef> {
    let syn::Type::Path(path) = ty else {
        return None;
    };
    let segments = &path.path.segments;
    let last = segments.last()?;
    if last.ident == "Option" || last.ident == "Box" {
        let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
            return None;
        };
        return args.args.iter().find_map(|arg| match arg {
            syn::GenericArgument::Type(inner) => type_ref(inner),
            _ => None,
        });
    }
    // The crate is the first segment: `tessera_core::dpop::DpopSettings` lives in
    // `tessera_core`, whatever module of it declares the type.
    Some(TypeRef {
        qualifier: (segments.len() > 1).then(|| segments[0].ident.to_string()),
        name: last.ident.to_string(),
    })
}

// --- direct environment reads --------------------------------------------------------------

/// `TANKOVAULT_*` keys that are not fields of any config struct, found by the call sites that
/// name them.
///
/// Two kinds, and both have to be here or the document would promise a key nothing reads:
///
/// * `env::var("LITERAL")`: read straight from the environment, bypassing the layering.
/// * the `terrace_config::Terrace` builder calls that name the variables *driving* the
///   layering. `TANKOVAULT_CONFIG` and `TANKOVAULT_SECRETS_DIR` are read inside the
///   dependency, from a name it derives from the prefix, so no `env::var` literal for them
///   exists in this tree: `crates/config/src/loader.rs` spells them out to the builder for
///   exactly this reason. `reserve` is scanned for the same reason in reverse: a reserved key
///   is one a file may not supply, which is behaviour an operator has to be told about.
///
/// Textual on purpose. Every one of these is a bare string literal, so the literal *is* the
/// key and a parser would add nothing; what matters is that the list is derived, not
/// kept by hand, because a hand-kept list leaves a key undocumented until someone reads for
/// it.
///
/// # Errors
/// An unreadable source file.
pub(super) fn direct_env_keys(dirs: &[std::path::PathBuf]) -> Result<BTreeSet<String>> {
    const CALLS: [&str; 5] = [
        "env::var(\"",
        "env::var_os(\"",
        "config_var(\"",
        "secrets_dir_var(\"",
        "reserve(\"",
    ];
    let mut keys = BTreeSet::new();
    for dir in dirs {
        for path in rust_sources(dir)? {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("reading {}", path.display()))?;
            for call in CALLS {
                for (offset, _) in text.match_indices(call) {
                    let rest = &text[offset + call.len()..];
                    let Some(end) = rest.find('"') else { continue };
                    let literal = &rest[..end];
                    // A key, not prose about one. Without this the scan reads its own
                    // documentation: `env::var("TANKOVAULT_…")` above is a literal too.
                    if literal.starts_with("TANKOVAULT_") && is_key_text(literal) {
                        keys.insert(literal.to_owned());
                    }
                }
            }
        }
    }
    Ok(keys)
}

/// Whether a string literal is a bare environment key, not prose mentioning one.
fn is_key_text(literal: &str) -> bool {
    literal
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// Every `.rs` file under `dir`, recursively, in a stable order.
fn rust_sources(dir: &Path) -> Result<Vec<std::path::PathBuf>> {
    let mut out = Vec::new();
    let mut queue = vec![dir.to_path_buf()];
    while let Some(current) = queue.pop() {
        let entries = std::fs::read_dir(&current)
            .with_context(|| format!("reading {}", current.display()))?;
        for entry in entries {
            let path = entry?.path();
            if path.is_dir() {
                queue.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{External, Table, walk};

    fn table(source: &str) -> Table {
        let mut table = Table::default();
        let file = syn::parse_file(source).expect("test source parses");
        super::collect(&file.items, "<test>", &table.off.clone(), &mut table.blocks)
            .expect("test source is modelled");
        table
    }

    fn keys(source: &str) -> Vec<String> {
        walk(
            &table(source),
            &Table::default(),
            &External::default(),
            "Config",
        )
        .expect("walk succeeds")
        .into_iter()
        .collect()
    }

    /// The shape every service's root config has: scalars beside nested blocks.
    #[test]
    fn a_nested_block_becomes_a_double_underscore_path() {
        assert_eq!(
            keys(
                r"
                #[derive(Deserialize)]
                struct Config { bind_addr: String, database: DatabaseConfig }
                #[derive(Deserialize)]
                struct DatabaseConfig { url: String, max_connections: u32 }
            "
            ),
            [
                "TANKOVAULT_BIND_ADDR",
                "TANKOVAULT_DATABASE__MAX_CONNECTIONS",
                "TANKOVAULT_DATABASE__URL",
            ]
        );
    }

    /// `Option<T>` is transparent to figment, so the API's optional `nats` block still
    /// contributes its keys. A `Vec<T>` is not: it is one value, parsed as JSON.
    #[test]
    fn option_unwraps_and_vec_does_not() {
        assert_eq!(
            keys(
                r"
                #[derive(Deserialize)]
                struct Config { nats: Option<NatsConfig>, origins: Vec<NatsConfig> }
                #[derive(Deserialize)]
                struct NatsConfig { url: String }
            "
            ),
            ["TANKOVAULT_NATS__URL", "TANKOVAULT_ORIGINS"]
        );
    }

    /// A struct with no `Deserialize` cannot be a configuration block, and keeping it out of
    /// the table is what lets a service's whole `src/` tree be parsed without its DTOs
    /// colliding with the config blocks.
    #[test]
    fn a_struct_without_deserialize_is_a_leaf() {
        assert_eq!(
            keys(
                r"
                #[derive(Deserialize)]
                struct Config { render: RenderConfig }
                struct RenderConfig { chrome_path: String }
            "
            ),
            ["TANKOVAULT_RENDER"]
        );
    }

    /// `#[serde(rename)]` decides the key; `#[serde(skip)]` removes it. Both are what figment
    /// actually matches, so the derived surface must follow them instead of the field name.
    #[test]
    fn rename_and_skip_follow_serde_not_the_field_name() {
        assert_eq!(
            keys(
                r#"
                #[derive(Deserialize)]
                struct Config {
                    #[serde(rename = "bind_addr")] listen: String,
                    #[serde(skip)] runtime_only: String,
                    #[serde(default = "default_port")] port: u16,
                }
            "#
            ),
            ["TANKOVAULT_BIND_ADDR", "TANKOVAULT_PORT"]
        );
    }

    /// A `flatten` lifts its block's fields into the parent's key space, which is how one key
    /// can be declared once and read by services that need different halves of a section
    /// (`metadata.tags`). Derived one level too deep it would name keys nothing reads, and the
    /// document would be wrong in the direction a green tick hides.
    #[test]
    fn flatten_contributes_its_keys_at_the_parent_level() {
        assert_eq!(
            keys(
                r"
                #[derive(Deserialize)]
                struct Config { tags: TagIntakeConfig }
                #[derive(Deserialize)]
                struct TagIntakeConfig {
                    #[serde(flatten)] terms: TermBlocklistConfig,
                    #[serde(flatten)] adult: AdultTagConfig,
                }
                #[derive(Deserialize)]
                struct TermBlocklistConfig { blocklist: Vec<String> }
                #[derive(Deserialize)]
                struct AdultTagConfig { adult_tags: Vec<String> }
            "
            ),
            ["TANKOVAULT_TAGS__ADULT_TAGS", "TANKOVAULT_TAGS__BLOCKLIST"]
        );
    }

    /// The one `flatten` that still cannot be derived: over a map it answers to whatever keys
    /// the input carries, and a walk that treated it as contributing none would quietly shrink
    /// the surface.
    #[test]
    fn flatten_over_something_that_is_not_a_block_is_refused() {
        let err = walk(
            &table(
                r"
                #[derive(Deserialize)]
                struct Config { #[serde(flatten)] extra: HashMap<String, String> }
            ",
            ),
            &Table::default(),
            &External::default(),
            "Config",
        )
        .expect_err("a flattened map is not modelled");
        assert!(format!("{err:#}").contains("not a config block"), "{err:#}");
    }

    /// Likewise for a container-level `rename_all`, which rewrites every key at once.
    #[test]
    fn container_rename_all_is_refused() {
        let mut t = Table::default();
        let file = syn::parse_file(
            r#"
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct Config { bind_addr: String }
            "#,
        )
        .expect("parses");
        let err = super::collect(&file.items, "<test>", &[], &mut t.blocks)
            .expect_err("rename_all is not modelled");
        assert!(format!("{err:#}").contains("rename_all"), "{err:#}");
    }

    /// A name in both tables is an error instead of a silent pick. Local-first resolution is
    /// what lets an imported `DatabaseConfig` and a locally declared `AuthConfig` share a
    /// struct; it must not become a way for an unrelated DTO to shadow a shared block.
    #[test]
    fn a_name_in_both_tables_is_an_error() {
        let local = table(
            r"
            #[derive(Deserialize)]
            struct Config { security: SecurityConfig }
            #[derive(Deserialize)]
            struct SecurityConfig { unrelated: String }
        ",
        );
        let shared = table(
            r"
            #[derive(Deserialize)]
            struct SecurityConfig { hsts: bool }
        ",
        );
        let err = walk(&local, &shared, &External::default(), "Config")
            .expect_err("the collision is reported");
        assert!(format!("{err:#}").contains("qualified path"), "{err:#}");
    }

    /// A qualified `tankovault_config::X` names the shared crate, so it resolves there even
    /// when the service declares its own `X`.
    #[test]
    fn a_qualified_path_resolves_to_the_shared_crate() {
        let local = table(
            r"
            #[derive(Deserialize)]
            struct Config { security: tankovault_config::SecurityConfig }
            #[derive(Deserialize)]
            struct SecurityConfig { unrelated: String }
        ",
        );
        let shared = table(
            r"
            #[derive(Deserialize)]
            struct SecurityConfig { hsts: bool }
        ",
        );
        assert_eq!(
            walk(&local, &shared, &External::default(), "Config")
                .expect("resolves")
                .into_iter()
                .collect::<Vec<_>>(),
            ["TANKOVAULT_SECURITY__HSTS"]
        );
    }

    /// A config struct that contains itself would otherwise recurse forever.
    #[test]
    fn a_cycle_is_reported_not_followed() {
        let err = walk(
            &table(
                r"
                #[derive(Deserialize)]
                struct Config { inner: Inner }
                #[derive(Deserialize)]
                struct Inner { back: Config }
            ",
            ),
            &Table::default(),
            &External::default(),
            "Config",
        )
        .expect_err("the cycle is reported");
        assert!(format!("{err:#}").contains("contains itself"), "{err:#}");
    }

    /// A block declared in another crate is descended into, and a bare name inside it resolves
    /// in that crate instead of in this workspace.
    #[test]
    fn a_block_from_an_external_crate_is_walked_in_its_own_crate() {
        let local = table(
            r"
            #[derive(Deserialize)]
            struct Config { #[config(nested)] legal: terrace_legal::LegalConfig }
            #[derive(Deserialize)]
            struct Inner { shadow: String }
        ",
        );
        let mut external = External::default();
        external.insert(
            "terrace_legal",
            table(
                r"
                #[derive(Deserialize)]
                struct LegalConfig { default_locale: Option<String>, nested: Inner }
                #[derive(Deserialize)]
                struct Inner { limit: u32 }
            ",
            ),
        );
        assert_eq!(
            walk(&local, &Table::default(), &external, "Config")
                .expect("resolves")
                .into_iter()
                .collect::<Vec<_>>(),
            [
                "TANKOVAULT_LEGAL__DEFAULT_LOCALE",
                "TANKOVAULT_LEGAL__NESTED__LIMIT"
            ]
        );
    }

    /// A dependency's block behind `cfg_attr` (tessera's `serde` feature), named through a module
    /// of its crate, is walked like any other.
    ///
    /// The bug it pins: `tessera_core::dpop::DpopSettings` was looked up in a crate called `dpop`,
    /// and a block whose `Deserialize` sat in `cfg_attr` was not a block at all.
    #[test]
    fn a_feature_gated_block_in_a_module_of_an_external_crate_is_walked() {
        let local = table(
            r"
            #[derive(Deserialize)]
            struct Config { #[config(nested)] dpop: Option<tessera_core::dpop::DpopSettings> }
        ",
        );
        let mut external = External::default();
        external.insert(
            "tessera_core",
            table(
                r#"
                #[cfg_attr(feature = "serde", derive(serde::Deserialize), serde(deny_unknown_fields))]
                struct DpopSettings {
                    origin: Url,
                    #[cfg_attr(feature = "serde", serde(rename = "window"))]
                    iat_window: Duration,
                }
            "#,
            ),
        );
        assert_eq!(
            walk(&local, &Table::default(), &external, "Config")
                .expect("resolves")
                .into_iter()
                .collect::<Vec<_>>(),
            ["TANKOVAULT_DPOP__ORIGIN", "TANKOVAULT_DPOP__WINDOW"]
        );
    }

    /// An external block that names another of its crate's blocks as `crate::X` is walked into
    /// it.
    ///
    /// The bug it pins: tabula's `BlobStoreSettings.s3` is `Option<crate::S3Settings>`, and
    /// `crate` was looked up as a crate of its own, so the walk refused the whole section.
    #[test]
    fn a_crate_path_inside_an_external_block_stays_in_that_crate() {
        let local = table(
            r"
            #[derive(Deserialize)]
            struct Config { #[config(nested)] blob: tabula_blob::BlobStoreSettings }
        ",
        );
        let mut external = External::default();
        external.insert(
            "tabula_blob",
            table(
                r"
                #[derive(Deserialize)]
                struct BlobStoreSettings { #[config(nested)] s3: Option<crate::S3Settings> }
                #[derive(Deserialize)]
                struct S3Settings { bucket: String }
            ",
            ),
        );
        assert_eq!(
            walk(&local, &Table::default(), &external, "Config")
                .expect("resolves")
                .into_iter()
                .collect::<Vec<_>>(),
            ["TANKOVAULT_BLOB__S3__BUCKET"]
        );
    }

    /// A dependency's field behind a feature this workspace leaves off is no key.
    ///
    /// The bug it pins: tabula's `BlobStoreSettings.gcs` exists only with the `gcs` feature, and
    /// the walk derived `TANKOVAULT_PRIVACY__BLOB__GCS__*` keys that the build would refuse.
    #[test]
    fn a_field_behind_a_feature_left_off_is_skipped() {
        let mut off = Table::without_features(&["gcs"]);
        let file = syn::parse_file(
            r#"
            #[derive(Deserialize)]
            struct Config {
                root: String,
                #[cfg(feature = "gcs")]
                gcs: String,
                #[cfg(feature = "s3")]
                s3: String,
            }
        "#,
        )
        .expect("parses");
        let gated = off.off.clone();
        super::collect(&file.items, "<test>", &gated, &mut off.blocks).expect("modelled");
        assert_eq!(
            walk(&off, &Table::default(), &External::default(), "Config")
                .expect("resolves")
                .into_iter()
                .collect::<Vec<_>>(),
            ["TANKOVAULT_ROOT", "TANKOVAULT_S3"]
        );
    }

    /// A `#[config(nested)]` field whose block the walker cannot read is refused.
    ///
    /// The bug it pins: a block moved into a dependency became a leaf, so the gate derived one
    /// key, `TANKOVAULT_LEGAL`, in place of the section's real ones, and passed against a
    /// document that described neither.
    #[test]
    fn a_nested_block_the_walker_cannot_read_is_refused() {
        let err = walk(
            &table(
                r"
                #[derive(Deserialize)]
                struct Config { #[config(nested)] legal: terrace_legal::LegalConfig }
            ",
            ),
            &Table::default(),
            &External::default(),
            "Config",
        )
        .expect_err("an unreadable block is not a leaf");
        assert!(format!("{err:#}").contains("EXTERNAL"), "{err:#}");
    }
}
