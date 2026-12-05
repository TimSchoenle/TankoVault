// A browser client for the minimal example: DPoP proofs signed with WebCrypto, the access
// token held in memory, the refresh token in the HttpOnly cookie the page never sees.

const enc = new TextEncoder();
const $ = (id) => document.getElementById(id);

const b64url = (bytes) =>
  btoa(String.fromCharCode(...new Uint8Array(bytes)))
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");
const b64urlJson = (value) => b64url(enc.encode(JSON.stringify(value)));
const sha256 = (text) => crypto.subtle.digest("SHA-256", enc.encode(text));

// Not extractable: script on this page can sign with the key but never read it.
const keys = await crypto.subtle.generateKey(
  { name: "ECDSA", namedCurve: "P-256" },
  false,
  ["sign"],
);
// Only the public members: the server refuses a proof header carrying anything else.
const { kty, crv, x, y } = await crypto.subtle.exportKey("jwk", keys.publicKey);
const jwk = { kty, crv, x, y };
// RFC 7638: the required members, in lexicographic order.
const jkt = b64url(await sha256(JSON.stringify({ crv, kty, x, y })));

let nonce = null;
let accessToken = null;
let tokenType = null;
let lastProof = null;
// Advanced by sign-out and Forget, so a sign-in or refresh still in flight cannot restore a
// token they cleared.
let generation = 0;

async function proof(method, path, token) {
  const header = { typ: "dpop+jwt", alg: "ES256", jwk };
  const claims = {
    jti: crypto.randomUUID(),
    htm: method,
    htu: location.origin + path,
    iat: Math.floor(Date.now() / 1000),
  };
  if (nonce) claims.nonce = nonce;
  if (token) claims.ath = b64url(await sha256(token));
  const input = `${b64urlJson(header)}.${b64urlJson(claims)}`;
  // WebCrypto's ECDSA signature is already JWS's r || s.
  const signature = await crypto.subtle.sign(
    { name: "ECDSA", hash: "SHA-256" },
    keys.privateKey,
    enc.encode(input),
  );
  return `${input}.${b64url(signature)}`;
}

async function call(method, path, { body, token } = {}, retried = false) {
  const sent = await proof(method, path, token);
  lastProof = { request: `${method} ${path}`, jwt: sent };
  const headers = { DPoP: sent };
  if (token) headers.Authorization = `DPoP ${token}`;
  if (body !== undefined) headers["Content-Type"] = "application/json";
  const response = await fetch(path, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const fresh = response.headers.get("DPoP-Nonce");
  if (fresh) nonce = fresh;
  const challenge = response.headers.get("WWW-Authenticate");
  const text = await response.text();
  log(method, path, response.status, challenge, text);
  // The first proof cannot know the nonce; the refusal carries one, so retry once.
  if (response.status === 401 && !retried && challenge?.includes("use_dpop_nonce")) {
    return call(method, path, { body, token }, true);
  }
  render();
  return { status: response.status, text };
}

function log(method, path, status, challenge, text) {
  const item = document.createElement("li");
  item.className = status < 400 ? "ok" : "refused";
  const parts = [`${method} ${path} → ${status}`];
  if (challenge) parts.push(`WWW-Authenticate: ${challenge}`);
  if (text) parts.push(text.length > 200 ? `${text.slice(0, 200)}…` : text);
  item.textContent = parts.join("  ·  ");
  $("log").prepend(item);
}

function decodeSegment(segment) {
  const base64 = segment.replace(/-/g, "+").replace(/_/g, "/");
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  return JSON.stringify(JSON.parse(new TextDecoder().decode(bytes)), null, 2);
}

function render() {
  $("jkt").textContent = jkt;
  $("nonce").textContent = nonce ?? "none yet";
  $("token-type").textContent = tokenType ?? "none";
  $("token").textContent = accessToken ?? "none";
  const [header, claims] = accessToken ? accessToken.split(".") : [];
  $("token-header").textContent = header ? decodeSegment(header) : "";
  $("token-claims").textContent = claims ? decodeSegment(claims) : "";
  $("proof-request").textContent = lastProof?.request ?? "none yet";
  $("proof").textContent = lastProof?.jwt ?? "none yet";
  const [proofHeader, proofClaims] = lastProof ? lastProof.jwt.split(".") : [];
  $("proof-header").textContent = proofHeader ? decodeSegment(proofHeader) : "";
  $("proof-claims").textContent = proofClaims ? decodeSegment(proofClaims) : "";
}

// A failed renewal keeps the current token: it stays valid until it expires.
async function issue(path, body) {
  const started = generation;
  const { status, text } = await call("POST", path, { body });
  if (status !== 200 || started !== generation) return;
  const issued = JSON.parse(text);
  accessToken = issued.access_token;
  tokenType = issued.token_type;
  render();
}

function forget() {
  generation += 1;
  accessToken = null;
  tokenType = null;
  render();
}

$("sign-in").addEventListener("submit", (event) => {
  event.preventDefault();
  issue("/sign-in", { name: $("name").value });
});
$("refresh").addEventListener("click", () => issue("/refresh"));
$("me").addEventListener("click", () => call("GET", "/me", { token: accessToken ?? undefined }));
// A failed sign-out (503) leaves the session and its cookie in place, so the token stays too.
$("sign-out").addEventListener("click", async () => {
  const { status } = await call("POST", "/sign-out");
  if (status === 204) forget();
});
$("forget").addEventListener("click", forget);

render();
