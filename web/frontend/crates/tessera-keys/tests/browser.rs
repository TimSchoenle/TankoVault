//! The web key's `IndexedDB` round trip, in a real browser (CI's `frontend-browser` job, headless
//! Chrome and Firefox). A page reload cannot be scripted inside `wasm-bindgen-test`; a closed and
//! reopened connection is what a reload depends on, so every step below opens its own.
#![cfg(target_arch = "wasm32")]
#![cfg(feature = "web")]

use tessera_client::ProofState;
use tessera_keys::{ProofSigner, WebKey};
use wasm_bindgen::JsCast as _;
use wasm_bindgen_futures::JsFuture;
use wasm_bindgen_test::{wasm_bindgen_test, wasm_bindgen_test_configure};

wasm_bindgen_test_configure!(run_in_browser);

/// The bug this guards against is a reload that comes back with a different key, or none: the
/// refresh `jkt` then mismatches and the server ends the session as key loss. Also pins that the
/// private key cannot be exported, which is the whole point of holding it in `WebCrypto`.
#[wasm_bindgen_test]
async fn a_stored_key_survives_a_reopened_database_and_still_signs() {
    WebKey::delete().await.expect("starts empty");
    assert!(WebKey::load().await.expect("loads").is_none());

    let generated = WebKey::generate().await.expect("generates");
    assert!(!generated.private_key().extractable());
    generated.store().await.expect("stores");
    let thumbprint = generated.public_jwk().thumbprint();
    drop(generated);

    let loaded = WebKey::load()
        .await
        .expect("loads")
        .expect("the stored key is there");
    assert_eq!(loaded.public_jwk().thumbprint(), thumbprint);

    let proof = ProofState::new()
        .sign(
            &loaded,
            "GET",
            "https://reader.example/v1/me",
            Some("token"),
            0,
        )
        .await
        .expect("a loaded key signs");
    verify(&proof, &loaded).await;

    let subtle = web_sys::window()
        .expect("a window")
        .crypto()
        .expect("WebCrypto")
        .subtle();
    let export = subtle
        .export_key("jwk", loaded.private_key())
        .expect("export is callable");
    assert!(
        JsFuture::from(export).await.is_err(),
        "the private key must not be exportable"
    );

    WebKey::delete().await.expect("deletes");
    assert!(
        WebKey::load().await.expect("loads").is_none(),
        "sign-out deletes the key"
    );
}

/// Verifies `proof` with the browser's own ECDSA against the public JWK the key reports.
async fn verify(proof: &str, key: &WebKey) {
    use base64::Engine as _;
    use js_sys::{Array, Uint8Array};
    use wasm_bindgen::{JsCast as _, JsValue};
    use web_sys::{CryptoKey, EcKeyImportParams, EcdsaParams, JsonWebKey};

    let subtle = web_sys::window()
        .expect("a window")
        .crypto()
        .expect("WebCrypto")
        .subtle();
    let jwk = JsonWebKey::new("EC");
    jwk.set_crv("P-256");
    jwk.set_x(key.public_jwk().x());
    jwk.set_y(key.public_jwk().y());
    let params = EcKeyImportParams::new("ECDSA");
    params.set_named_curve("P-256");
    let public: CryptoKey = JsFuture::from(
        subtle
            .import_key_with_object(
                "jwk",
                &jwk,
                &params,
                true,
                &Array::of1(&JsValue::from_str("verify")),
            )
            .expect("import is callable"),
    )
    .await
    .expect("the public JWK imports")
    .unchecked_into();

    let (input, signature) = proof.rsplit_once('.').expect("three segments");
    let signature = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(signature)
        .expect("base64url");
    let verified = JsFuture::from(
        subtle
            .verify_with_object_and_buffer_source_and_buffer_source(
                &EcdsaParams::new_with_str("ECDSA", "SHA-256"),
                &public,
                &Uint8Array::from(signature.as_slice()),
                &Uint8Array::from(input.as_bytes()),
            )
            .expect("verify is callable"),
    )
    .await
    .expect("verification runs");
    assert_eq!(verified.as_bool(), Some(true), "the proof verifies");
}

/// The review caught it: two tabs signing in at once each made a key, and the second `put`
/// replaced the first, ending the first tab's session at its next reload. The second store now
/// finds the first key and hands it back instead.
#[wasm_bindgen_test]
async fn a_second_key_stored_concurrently_adopts_the_first() {
    WebKey::delete().await.expect("starts empty");
    let first = WebKey::generate().await.expect("generates");
    let second = WebKey::generate().await.expect("generates");
    assert!(first
        .store_unless_present()
        .await
        .expect("stores")
        .is_none());
    let adopted = second
        .store_unless_present()
        .await
        .expect("stores")
        .expect("the first key was there");
    assert_eq!(adopted.public_jwk(), first.public_jwk());
    let stored = WebKey::load().await.expect("loads").expect("a key");
    assert_eq!(stored.public_jwk(), first.public_jwk());
    WebKey::delete().await.expect("deletes");
}

/// The review caught it: the overwrite fix was tested with one store after another, which a
/// read-then-write in two transactions would also pass. Here both stores run at once, on
/// separate connections, and both tabs must end up with the one stored key.
#[wasm_bindgen_test]
async fn overlapping_stores_on_two_connections_agree_on_one_key() {
    WebKey::delete().await.expect("starts empty");
    let (a, b) = (
        WebKey::generate().await.expect("generates"),
        WebKey::generate().await.expect("generates"),
    );
    let (stored_a, stored_b) =
        futures_util::future::join(a.store_unless_present(), b.store_unless_present()).await;
    let kept_a = stored_a.expect("stores").unwrap_or_else(|| a.clone());
    let kept_b = stored_b.expect("stores").unwrap_or_else(|| b.clone());
    assert_eq!(
        kept_a.public_jwk(),
        kept_b.public_jwk(),
        "two tabs, two keys"
    );
    let stored = WebKey::load().await.expect("loads").expect("a key");
    assert_eq!(stored.public_jwk(), kept_a.public_jwk());
    WebKey::delete().await.expect("deletes");
}

/// The review caught it: an open dropped by its caller's deadline detached the upgrade handler,
/// so the browser committed version 1 with no `keys` store and every later open failed; then,
/// that the abandoned open's connection stayed open and held off deleting the database. A
/// cancelled first open must leave a usable store and no connection behind.
#[wasm_bindgen_test]
async fn a_cancelled_first_open_still_creates_the_store() {
    delete_database().await;
    // Polled once, so the open request is issued, then dropped as a deadline would drop it.
    let _ = futures_util::FutureExt::now_or_never(WebKey::load());
    let key = WebKey::generate().await.expect("generates");
    key.store()
        .await
        .expect("the store exists and takes the key");
    WebKey::delete().await.expect("deletes");
    delete_database().await;
}

/// The review caught it: when `success` fired before the cancelled open was polled again, the
/// guard set its closing handler after the event, so that connection stayed open and held off
/// deleting the database. An open whose success is already in when it is dropped closes it too.
#[wasm_bindgen_test]
async fn an_open_cancelled_after_it_succeeded_closes_its_connection() {
    WebKey::delete().await.expect("the store exists");
    let mut first = Box::pin(WebKey::load());
    assert!(
        futures_util::FutureExt::now_or_never(&mut first).is_none(),
        "the open is issued"
    );
    // Opens of one database settle in order: once this one is done, the first has succeeded.
    WebKey::load().await.expect("loads");
    drop(first);
    delete_database().await;
}

/// The review caught it: after a failed open, `result` is `undefined` rather than a thrown
/// error, so the guard called `close` on `undefined`, which throws and aborts the WASM instance.
/// An open that fails before its cancellation is noticed is now left alone.
#[wasm_bindgen_test]
async fn an_open_cancelled_after_it_failed_is_left_alone() {
    delete_database().await;
    // A newer version on disk makes every version-1 open fail with a `VersionError`.
    let factory = web_sys::window()
        .expect("a window")
        .indexed_db()
        .expect("IndexedDB")
        .expect("IndexedDB");
    let newer = factory
        .open_with_u32(tessera_keys::DATABASE, 2)
        .expect("open is callable");
    let opened = js_sys::Promise::new(&mut |resolve, reject| {
        newer.set_onsuccess(Some(&resolve));
        newer.set_onerror(Some(&reject));
    });
    JsFuture::from(opened).await.expect("version 2 opens");
    newer
        .result()
        .expect("a database")
        .unchecked_into::<web_sys::IdbDatabase>()
        .close();

    let mut first = Box::pin(WebKey::load());
    assert!(
        futures_util::FutureExt::now_or_never(&mut first).is_none(),
        "the open is issued"
    );
    assert!(WebKey::load().await.is_err(), "a version-1 open fails");
    drop(first);
    delete_database().await;
}

/// Deletes the whole database, so the next open runs the upgrade.
///
/// Waits for `success`, not `blocked`: a cancelled open may still be settling when the delete
/// starts, and closes once it does. A connection never closed holds the delete off for good,
/// which the deadline turns into a failure.
async fn delete_database() {
    use js_sys::Promise;
    let window = web_sys::window().expect("a window");
    let request = window
        .indexed_db()
        .expect("IndexedDB")
        .expect("IndexedDB")
        .delete_database(tessera_keys::DATABASE)
        .expect("delete is callable");
    let done = Promise::new(&mut |resolve, reject| {
        request.set_onsuccess(Some(&resolve));
        request.set_onerror(Some(&reject));
        window
            .set_timeout_with_callback_and_timeout_and_arguments_0(&reject, 5_000)
            .expect("a timer");
    });
    JsFuture::from(done)
        .await
        .expect("the database is deleted, with no connection left open to hold it off");
}
