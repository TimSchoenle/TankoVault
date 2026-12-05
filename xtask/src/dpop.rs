//! `xtask dpop`: an operator's command-line client for an API that refuses bearer tokens.
//!
//! `session start` signs in with a `DPoP` key from a PKCS#8 DER file and keeps the session in a
//! file under the user's configuration directory; `curl` sends one request with a fresh proof,
//! fetching a nonce or refreshing the token when the API asks; `session end` signs out and deletes
//! the file. The session file holds a refresh token: it is a credential, written owner-only.

use std::io::BufRead as _;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use secrecy::{ExposeSecret as _, SecretString};
use serde::{Deserialize, Serialize};
use tessera_core::dpop::ProofKey;
use time::OffsetDateTime;

/// The usage line every misuse prints.
const USAGE: &str = "usage: xtask dpop session start --origin <url> --key <key.der> --user <name>\n\
                     \x20      xtask dpop curl <METHOD> <path> [--data <json>|@<file>] [--step-up <grant>]\n\
                     \x20      xtask dpop session end";

/// The access token in a token response, refused unless `token_type` says it is bound to the
/// proof key: a `Bearer` answer is a downgrade (RFC 9449 §5).
fn bound_token<'a>(json: &'a serde_json::Value, what: &str) -> anyhow::Result<&'a str> {
    let token_type = json["token_type"].as_str().unwrap_or_default();
    anyhow::ensure!(
        token_type.eq_ignore_ascii_case("DPoP"),
        "the {what} answer is not bound to the key (token_type {token_type:?}); refusing it"
    );
    json["access_token"]
        .as_str()
        .with_context(|| format!("the {what} answer carries no access token"))
}

/// A signed-in session as the file keeps it.
#[derive(Serialize, Deserialize)]
struct Session {
    origin: String,
    key: PathBuf,
    /// `name=value` of the refresh cookie.
    #[serde(with = "secret_string")]
    cookie: SecretString,
    #[serde(with = "secret_string")]
    access_token: SecretString,
    /// The last nonce the API handed out, so the next proof needs no retry.
    nonce: Option<String>,
}

/// Serialises a [`SecretString`] as its value: the session file is where it is kept.
mod secret_string {
    use secrecy::{ExposeSecret as _, SecretString};
    use serde::{Deserialize as _, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(value: &SecretString, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(value.expose_secret())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<SecretString, D::Error> {
        String::deserialize(d).map(SecretString::from)
    }
}

/// Runs `xtask dpop` with the arguments after `dpop`.
///
/// # Errors
/// A misuse, an unreadable key or session file, a request that fails, or a refusal the client
/// cannot repair.
pub(crate) async fn run(args: &[String]) -> anyhow::Result<()> {
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["session", "start", rest @ ..] => start(rest).await,
        ["session", "end"] => end().await,
        ["curl", method, path, rest @ ..] => curl(method, path, rest).await,
        _ => anyhow::bail!("{USAGE}"),
    }
}

/// The value after `flag` in `args`.
fn flag<'a>(args: &[&'a str], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| *a == flag)
        .and_then(|i| args.get(i + 1).copied())
}

async fn start(args: &[&str]) -> anyhow::Result<()> {
    let origin = flag(args, "--origin").context(USAGE)?.trim_end_matches('/');
    let key_path = PathBuf::from(flag(args, "--key").context(USAGE)?);
    let user = flag(args, "--user").context(USAGE)?;
    let key = load_key(&key_path)?;
    let mut lines = std::io::stdin().lock().lines();
    let password = secret_from_env_or_stdin("TANKOVAULT_PASSWORD", &mut lines)?;

    let client = http_client()?;
    // Deliberate unwrapping: the password goes into the sign-in body, its one destination.
    let body = serde_json::json!({ "login": user, "password": password.expose_secret() });
    let (response, nonce) =
        post_proven(&client, origin, &key, "/v1/auth/login", None, &body).await?;
    let cookie = refresh_cookie(&response);
    let status = response.status();
    let json: serde_json::Value = response
        .json()
        .await
        .context("reading the sign-in answer")?;
    anyhow::ensure!(status.is_success(), "sign-in refused ({status}): {json}");

    let (json, cookie) = if json["status"] == "mfa_required" {
        let code = secret_from_env_or_stdin("TANKOVAULT_TOTP", &mut lines)?;
        let challenge = json["mfa"]["challenge_token"]
            .as_str()
            .context("the sign-in asked for a second factor without a challenge")?;
        let body = serde_json::json!({
            "challenge_token": challenge,
            "totp_code": code.expose_secret(),
        });
        let (response, _) = post_proven(
            &client,
            origin,
            &key,
            "/v1/auth/mfa/verify",
            nonce.as_deref(),
            &body,
        )
        .await?;
        let cookie = refresh_cookie(&response);
        let status = response.status();
        let json: serde_json::Value = response.json().await.context("reading the answer")?;
        anyhow::ensure!(
            status.is_success(),
            "second factor refused ({status}): {json}"
        );
        (json, cookie)
    } else {
        (json["session"].clone(), cookie)
    };
    let access_token = bound_token(&json, "sign-in")?;
    let session = Session {
        origin: origin.to_owned(),
        key: key_path,
        cookie: cookie.context("the sign-in answer set no refresh cookie")?,
        access_token: SecretString::from(access_token),
        nonce: None,
    };
    save(&session)?;
    eprintln!(
        "signed in; session kept in {}",
        session_path(origin)?.display()
    );
    Ok(())
}

async fn curl(method: &str, path: &str, args: &[&str]) -> anyhow::Result<()> {
    let mut session = load_session()?;
    let key = load_key(&session.key)?;
    let method = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes())
        .context("not an HTTP method")?;
    let body = match flag(args, "--data") {
        Some(data) => Some(match data.strip_prefix('@') {
            Some(file) => {
                std::fs::read_to_string(file).with_context(|| format!("reading {file}"))?
            }
            None => data.to_owned(),
        }),
        None => None,
    };
    let step_up = flag(args, "--step-up");
    let client = http_client()?;

    // At most: one retry for a nonce, one for a refresh, one more for the refreshed token's nonce.
    for _ in 0..4 {
        let htu = format!(
            "{}{}",
            session.origin,
            path.split('?').next().unwrap_or(path)
        );
        let proof = key.sign(
            method.as_str(),
            &htu,
            Some(session.access_token.expose_secret()),
            session.nonce.as_deref(),
            OffsetDateTime::now_utc(),
        )?;
        let mut request = client
            .request(method.clone(), format!("{}{path}", session.origin))
            .header(
                "authorization",
                format!("DPoP {}", session.access_token.expose_secret()),
            )
            .header("dpop", proof);
        if let Some(grant) = step_up {
            request = request.header(tankovault_api::STEP_UP_HEADER, grant);
        }
        if let Some(body) = &body {
            request = request
                .header("content-type", "application/json")
                .body(body.clone());
        }
        let response = request.send().await.context("sending the request")?;
        if let Some(nonce) = nonce_of(&response) {
            session.nonce = Some(nonce);
        }
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            let title = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v["title"].as_str().map(str::to_owned));
            match title.as_deref() {
                Some("use_dpop_nonce") => continue,
                Some("token_stale") => {
                    refresh(&client, &key, &mut session).await?;
                    continue;
                }
                _ => {}
            }
        }
        save(&session)?;
        eprintln!("{status}");
        println!("{text}");
        return Ok(());
    }
    anyhow::bail!("the API kept refusing the proof; sign in again with `xtask dpop session start`")
}

/// Renews the session's access token with a proof by its key.
async fn refresh(
    client: &reqwest::Client,
    key: &ProofKey,
    session: &mut Session,
) -> anyhow::Result<()> {
    let mut nonce = session.nonce.clone();
    for _ in 0..2 {
        let proof = key.sign(
            "POST",
            &format!("{}/v1/auth/refresh", session.origin),
            None,
            nonce.as_deref(),
            OffsetDateTime::now_utc(),
        )?;
        let response = client
            .post(format!("{}/v1/auth/refresh", session.origin))
            .header("cookie", session.cookie.expose_secret())
            .header("dpop", proof)
            .send()
            .await
            .context("refreshing the session")?;
        if let Some(fresh) = nonce_of(&response) {
            nonce = Some(fresh);
        }
        let cookie = refresh_cookie(&response);
        let status = response.status();
        let json: serde_json::Value = response.json().await.unwrap_or_default();
        if status == reqwest::StatusCode::UNAUTHORIZED && json["title"] == "use_dpop_nonce" {
            continue;
        }
        anyhow::ensure!(
            status.is_success(),
            "the session ended ({status}); sign in again with `xtask dpop session start`"
        );
        session.access_token = SecretString::from(bound_token(&json, "refresh")?);
        if let Some(cookie) = cookie {
            session.cookie = cookie;
        }
        session.nonce = nonce;
        return Ok(());
    }
    anyhow::bail!("the API kept refusing the refresh proof")
}

async fn end() -> anyhow::Result<()> {
    let session = load_session()?;
    let response = http_client()?
        .post(format!("{}/v1/auth/logout", session.origin))
        .header("cookie", session.cookie.expose_secret())
        .send()
        .await
        .context("signing out")?;
    let path = session_path(&session.origin)?;
    std::fs::remove_file(&path).with_context(|| format!("deleting {}", path.display()))?;
    eprintln!(
        "signed out ({}); deleted {}",
        response.status(),
        path.display()
    );
    Ok(())
}

/// A client with the timeouts every outbound call here carries.
fn http_client() -> anyhow::Result<reqwest::Client> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .context("building the HTTP client")
}

/// POSTs `body` to `path` with a proof by `key` and no access token, fetching a nonce first if
/// the API asks for one. Returns the answer and the last nonce seen.
async fn post_proven(
    client: &reqwest::Client,
    origin: &str,
    key: &ProofKey,
    path: &str,
    nonce: Option<&str>,
    body: &serde_json::Value,
) -> anyhow::Result<(reqwest::Response, Option<String>)> {
    let mut nonce = nonce.map(str::to_owned);
    for _ in 0..2 {
        let proof = key.sign(
            "POST",
            &format!("{origin}{path}"),
            None,
            nonce.as_deref(),
            OffsetDateTime::now_utc(),
        )?;
        let response = client
            .post(format!("{origin}{path}"))
            .header("dpop", proof)
            .json(body)
            .send()
            .await
            .with_context(|| format!("POST {path}"))?;
        let fresh = nonce_of(&response);
        if response.status() == reqwest::StatusCode::UNAUTHORIZED
            && fresh.is_some()
            && nonce != fresh
        {
            nonce = fresh;
            continue;
        }
        return Ok((response, fresh.or(nonce)));
    }
    anyhow::bail!("the API kept refusing the proof's nonce")
}

/// The `DPoP-Nonce` a response carries.
fn nonce_of(response: &reqwest::Response) -> Option<String> {
    response
        .headers()
        .get("dpop-nonce")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

/// The refresh cookie a response sets, as `name=value`.
fn refresh_cookie(response: &reqwest::Response) -> Option<SecretString> {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|v| v.split(';').next())
        .find(|pair| {
            pair.split_once('=').is_some_and(|(name, value)| {
                name.trim().ends_with("refresh_token") && !value.is_empty()
            })
        })
        .map(SecretString::from)
}

/// `name` from the environment, else the next line of standard input.
fn secret_from_env_or_stdin(
    name: &str,
    lines: &mut impl Iterator<Item = std::io::Result<String>>,
) -> anyhow::Result<SecretString> {
    if let Ok(value) = std::env::var(name) {
        return Ok(SecretString::from(value));
    }
    eprintln!("{name} is unset; reading it from standard input");
    let line = lines
        .next()
        .with_context(|| format!("no {name} on standard input"))??;
    Ok(SecretString::from(line.trim_end().to_owned()))
}

fn load_key(path: &Path) -> anyhow::Result<ProofKey> {
    let der = std::fs::read(path).with_context(|| format!("reading the key {}", path.display()))?;
    ProofKey::from_pkcs8_der(&der).map_err(|e| anyhow::anyhow!("{}: {e}", path.display()))
}

/// `<config dir>/tankovault-dpop/<origin>/session.json`.
fn session_path(origin: &str) -> anyhow::Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .context("no configuration directory: set XDG_CONFIG_HOME")?;
    let origin: String = origin
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok(base
        .join("tankovault-dpop")
        .join(origin)
        .join("session.json"))
}

/// The one session file there is, under whichever origin it was started for.
fn load_session() -> anyhow::Result<Session> {
    let root = session_path("x")?
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .context("no session directory")?;
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&root).with_context(|| {
        format!(
            "no session in {}; run `xtask dpop session start`",
            root.display()
        )
    })? {
        let path = entry?.path().join("session.json");
        if path.is_file() {
            found.push(path);
        }
    }
    let [path] = found.as_slice() else {
        anyhow::bail!(
            "{} sessions in {}; end the others with `xtask dpop session end`",
            found.len(),
            root.display()
        );
    };
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

/// Writes `session` owner-only: it holds a refresh token.
fn save(session: &Session) -> anyhow::Result<()> {
    let path = session_path(&session.origin)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options
        .open(&path)
        .with_context(|| format!("writing {}", path.display()))?;
    serde_json::to_writer_pretty(file, session)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{bound_token, flag, session_path};

    /// A `Bearer` token response is refused, not saved as the session's token.
    #[test]
    fn an_unbound_token_response_is_refused() {
        let bound = serde_json::json!({ "access_token": "t", "token_type": "DPoP" });
        assert_eq!(bound_token(&bound, "refresh").expect("bound"), "t");
        let unbound = serde_json::json!({ "access_token": "t", "token_type": "Bearer" });
        assert!(bound_token(&unbound, "refresh").is_err());
    }

    #[test]
    fn a_flag_reads_the_value_after_it() {
        let args = ["--origin", "https://tanko.example", "--user", "ops"];
        assert_eq!(flag(&args, "--user"), Some("ops"));
        assert_eq!(flag(&args, "--key"), None);
    }

    /// An origin cannot climb out of the session directory: everything but letters, digits and
    /// dots becomes `_`.
    #[test]
    fn the_session_path_keeps_the_origin_inside_its_directory() {
        let path = session_path("https://../../etc").expect("a configuration directory");
        let name = path
            .parent()
            .and_then(|dir| dir.file_name())
            .and_then(|name| name.to_str())
            .expect("an origin directory");
        assert!(!name.contains('/') && !name.contains('\\'), "{name}");
        assert!(path.ends_with("session.json"));
    }
}
