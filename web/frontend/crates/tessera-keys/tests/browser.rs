//! The web key's `IndexedDB` round trip, in a real browser (CI's `frontend-browser` job, headless
//! Chrome and Firefox). A page reload cannot be scripted inside `wasm-bindgen-test`; a closed and
//! reopened connection is what a reload depends on, so every step below opens its own.
#![cfg(target_arch = "wasm32")]
#![cfg(feature = "web")]

use tessera_client::ProofState;
use tessera_keys::{ProofSigner, WebKey};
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
