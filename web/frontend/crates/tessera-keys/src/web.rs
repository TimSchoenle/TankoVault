//! A non-extractable `WebCrypto` key, persisted in `IndexedDB`.
//!
//! The private `CryptoKey` is generated with `extractable = false` and stored by structured
//! clone, so a script on the page can ask it to sign but can never read its bytes: an injected
//! script loses the key when it stops running. Neither API is governed by a CSP fetch directive,
//! so none of this needs a policy change.

use js_sys::{Array, Object, Promise, Reflect, Uint8Array};
use tessera_client::{KeyError, ProofSigner, PublicJwk};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Crypto, CryptoKey, CryptoKeyPair, EcKeyGenParams, EcdsaParams, IdbDatabase, IdbRequest,
    IdbTransaction, IdbTransactionMode, JsonWebKey,
};

/// The `IndexedDB` database the key lives in.
pub const DATABASE: &str = "tankovault-dpop";
const STORE: &str = "keys";
const ENTRY: &str = "current";

/// A browser proof key: the private half as an opaque `CryptoKey`, the public half as a JWK.
#[derive(Debug, Clone)]
pub struct WebKey {
    private: CryptoKey,
    jwk: PublicJwk,
}

impl WebKey {
    /// A new non-extractable ECDSA P-256 key. Not stored: see [`Self::store`].
    ///
    /// # Errors
    /// [`KeyError::Unsupported`] without `WebCrypto` (an insecure context), [`KeyError::Malformed`]
    /// if the browser exports a public key that is not P-256.
    pub async fn generate() -> Result<Self, KeyError> {
        let subtle = crypto()?.subtle();
        let params = EcKeyGenParams::new("ECDSA", "P-256");
        let usages = Array::of1(&JsValue::from_str("sign"));
        let pair: CryptoKeyPair = settle(subtle.generate_key_with_object(&params, false, &usages))
            .await
            .map_err(|_| KeyError::Unsupported)?
            .unchecked_into();
        let exported: JsonWebKey = settle(subtle.export_key("jwk", &pair.get_public_key()))
            .await
            .map_err(|_| KeyError::Unsupported)?
            .unchecked_into();
        let (Some(x), Some(y)) = (exported.get_x(), exported.get_y()) else {
            return Err(KeyError::Malformed);
        };
        Ok(Self {
            private: pair.get_private_key(),
            jwk: PublicJwk::from_base64(&x, &y)?,
        })
    }

    /// The stored key, or `None` when there is none.
    ///
    /// # Errors
    /// [`KeyError::Unsupported`] without `IndexedDB` (a private window may refuse it),
    /// [`KeyError::Storage`] if reading fails, [`KeyError::Malformed`] for an unreadable entry.
    pub async fn load() -> Result<Option<Self>, KeyError> {
        let db = open().await?;
        let result = read(&db).await;
        db.close();
        from_entry(&result?)
    }

    /// Persists this key, replacing any stored one.
    ///
    /// # Errors
    /// [`KeyError::Unsupported`] without `IndexedDB`, [`KeyError::Storage`] if the write fails.
    /// Either way the key still signs; it just does not outlive the tab.
    pub async fn store(&self) -> Result<(), KeyError> {
        let entry = self.entry()?;
        let db = open().await?;
        let result = write(&db, |store| {
            store.put_with_key(&entry, &JsValue::from_str(ENTRY))
        })
        .await;
        db.close();
        result
    }

    /// Stores this key unless another is already stored, in one transaction: two tabs signing
    /// in at once each make a key, and the second `put` used to replace the first, ending the
    /// first tab's session at its next reload. Returns the key already stored, if there was one,
    /// which the caller uses instead of this one.
    ///
    /// # Errors
    /// [`KeyError::Unsupported`] without `IndexedDB`, [`KeyError::Storage`] if the write fails.
    pub async fn store_unless_present(&self) -> Result<Option<Self>, KeyError> {
        let entry = self.entry()?;
        let db = open().await?;
        let result = store_unless_present(&db, &entry).await;
        db.close();
        result
    }

    fn entry(&self) -> Result<Object, KeyError> {
        let entry = Object::new();
        let set = |name: &str, value: &JsValue| {
            Reflect::set(&entry, &JsValue::from_str(name), value).map_err(|_| KeyError::Storage)
        };
        set("privateKey", &self.private)?;
        set("x", &JsValue::from_str(self.jwk.x()))?;
        set("y", &JsValue::from_str(self.jwk.y()))?;
        Ok(entry)
    }

    /// Deletes the stored key, if any.
    ///
    /// # Errors
    /// [`KeyError::Unsupported`] without `IndexedDB`, [`KeyError::Storage`] if the delete fails.
    pub async fn delete() -> Result<(), KeyError> {
        let db = open().await?;
        let result = write(&db, |store| store.delete(&JsValue::from_str(ENTRY))).await;
        db.close();
        result
    }

    /// The private key handle, for tests that check it cannot be exported.
    pub fn private_key(&self) -> &CryptoKey {
        &self.private
    }
}

impl ProofSigner for WebKey {
    fn public_jwk(&self) -> &PublicJwk {
        &self.jwk
    }

    async fn sign(&self, message: &[u8]) -> Result<[u8; 64], KeyError> {
        let params = EcdsaParams::new_with_str("ECDSA", "SHA-256");
        let data = Uint8Array::from(message);
        let signature = settle(crypto()?.subtle().sign_with_object_and_buffer_source(
            &params,
            &self.private,
            &data,
        ))
        .await
        .map_err(|_| KeyError::Lost)?;
        // WebCrypto's ECDSA signature is already the raw `r‖s` a JWS carries.
        Uint8Array::new(&signature)
            .to_vec()
            .try_into()
            .map_err(|_| KeyError::Lost)
    }

    fn random_id(&self) -> Result<[u8; 16], KeyError> {
        let mut id = [0u8; 16];
        crypto()?
            .get_random_values_with_u8_array(&mut id)
            .map_err(|_| KeyError::Random)?;
        Ok(id)
    }
}

/// The key an entry holds; `None` for no entry.
fn from_entry(entry: &JsValue) -> Result<Option<WebKey>, KeyError> {
    if entry.is_undefined() || entry.is_null() {
        return Ok(None);
    }
    let field = |name: &str| Reflect::get(entry, &JsValue::from_str(name)).ok();
    let private = field("privateKey")
        .and_then(|key| key.dyn_into::<CryptoKey>().ok())
        .ok_or(KeyError::Malformed)?;
    let (Some(x), Some(y)) = (
        field("x").and_then(|x| x.as_string()),
        field("y").and_then(|y| y.as_string()),
    ) else {
        return Err(KeyError::Malformed);
    };
    Ok(Some(WebKey {
        private,
        jwk: PublicJwk::from_base64(&x, &y)?,
    }))
}

fn crypto() -> Result<Crypto, KeyError> {
    web_sys::window()
        .ok_or(KeyError::Unsupported)?
        .crypto()
        .map_err(|_| KeyError::Unsupported)
}

/// Awaits a promise-returning call, folding a synchronous throw into the rejection.
async fn settle(call: Result<Promise, JsValue>) -> Result<JsValue, JsValue> {
    JsFuture::from(call?).await
}

/// Resolves when `request` succeeds, rejects when it fails.
async fn completion(request: &IdbRequest) -> Result<JsValue, KeyError> {
    let done = Promise::new(&mut |resolve, reject| {
        request.set_onsuccess(Some(&resolve));
        request.set_onerror(Some(&reject));
    });
    JsFuture::from(done).await.map_err(|_| KeyError::Storage)?;
    request.result().map_err(|_| KeyError::Storage)
}

/// A promise that resolves when `transaction` commits and rejects when it fails or aborts.
///
/// Created before the transaction's request is issued: attached after, the `complete` event
/// could already have fired.
fn commit_of(transaction: &IdbTransaction) -> Promise {
    Promise::new(&mut |resolve, reject| {
        transaction.set_oncomplete(Some(&resolve));
        transaction.set_onerror(Some(&reject));
        transaction.set_onabort(Some(&reject));
    })
}

/// The upgrade handler of an [`open`] in flight.
///
/// A caller's deadline can drop `open` mid-await while the browser goes on with the request.
/// Freed then, the closure would throw when the upgrade arrived; detached, the upgrade would
/// commit version 1 with no store, and no later open would run it again. So a cancelled open
/// leaves the handler attached and leaks its (small) closure, and the upgrade completes; and it
/// closes the connection the open then yields, which would otherwise hold off a later deletion or
/// upgrade of the database.
struct Upgrade<'a> {
    request: &'a web_sys::IdbOpenDbRequest,
    handler: Option<Closure<dyn FnMut()>>,
    settled: bool,
}

impl Drop for Upgrade<'_> {
    fn drop(&mut self) {
        if self.settled {
            self.request.set_onupgradeneeded(None);
        } else if let Some(handler) = self.handler.take() {
            handler.forget();
            // `success` may have fired already, with the open's future not yet polled again: then
            // the connection is here to close, and a handler set now would never run.
            if close_opened(self.request) {
                return;
            }
            let request = self.request.clone();
            let close = Closure::<dyn FnMut()>::new(move || {
                close_opened(&request);
            });
            self.request
                .set_onsuccess(Some(close.as_ref().unchecked_ref()));
            close.forget();
        }
    }
}

/// Closes the connection `request` yielded, if it has one; `false` while it is pending or after
/// it failed, when its result is an error or `undefined` rather than a database.
fn close_opened(request: &web_sys::IdbOpenDbRequest) -> bool {
    match request
        .result()
        .map(wasm_bindgen::JsCast::dyn_into::<IdbDatabase>)
    {
        Ok(Ok(db)) => {
            db.close();
            true
        }
        _ => false,
    }
}

/// Opens the database, creating its one store on first use.
async fn open() -> Result<IdbDatabase, KeyError> {
    let factory = web_sys::window()
        .and_then(|window| window.indexed_db().ok().flatten())
        .ok_or(KeyError::Unsupported)?;
    let request = factory
        .open_with_u32(DATABASE, 1)
        .map_err(|_| KeyError::Unsupported)?;
    let creating = request.clone();
    let upgrade = Closure::<dyn FnMut()>::new(move || {
        if let Ok(db) = creating.result() {
            // A failure here aborts the upgrade, which rejects the open below.
            let _created = db
                .unchecked_into::<IdbDatabase>()
                .create_object_store(STORE);
        }
    });
    request.set_onupgradeneeded(Some(upgrade.as_ref().unchecked_ref()));
    let mut attached = Upgrade {
        request: &request,
        handler: Some(upgrade),
        settled: false,
    };
    let opened = completion(&request).await;
    attached.settled = true;
    opened?.dyn_into().map_err(|_| KeyError::Storage)
}

async fn read(db: &IdbDatabase) -> Result<JsValue, KeyError> {
    let store = db
        .transaction_with_str(STORE)
        .and_then(|transaction| transaction.object_store(STORE))
        .map_err(|_| KeyError::Storage)?;
    let request = store
        .get(&JsValue::from_str(ENTRY))
        .map_err(|_| KeyError::Storage)?;
    completion(&request).await
}

/// Reads the entry and, only when there is none, writes `entry`, in one read-write transaction,
/// which `IndexedDB` runs alone on the store across every tab.
async fn store_unless_present(
    db: &IdbDatabase,
    entry: &Object,
) -> Result<Option<WebKey>, KeyError> {
    let transaction = db
        .transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite)
        .map_err(|_| KeyError::Storage)?;
    let commit = commit_of(&transaction);
    let store = transaction
        .object_store(STORE)
        .map_err(|_| KeyError::Storage)?;
    let found = store
        .get(&JsValue::from_str(ENTRY))
        .map_err(|_| KeyError::Storage)?;
    let existing = from_entry(&completion(&found).await?)?;
    if existing.is_none() {
        let put = store
            .put_with_key(entry, &JsValue::from_str(ENTRY))
            .map_err(|_| KeyError::Storage)?;
        completion(&put).await?;
    }
    JsFuture::from(commit)
        .await
        .map_err(|_| KeyError::Storage)?;
    Ok(existing)
}

async fn write(
    db: &IdbDatabase,
    change: impl FnOnce(&web_sys::IdbObjectStore) -> Result<IdbRequest, JsValue>,
) -> Result<(), KeyError> {
    let transaction = db
        .transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite)
        .map_err(|_| KeyError::Storage)?;
    let commit = commit_of(&transaction);
    let store = transaction
        .object_store(STORE)
        .map_err(|_| KeyError::Storage)?;
    let request = change(&store).map_err(|_| KeyError::Storage)?;
    completion(&request).await?;
    JsFuture::from(commit)
        .await
        .map(drop)
        .map_err(|_| KeyError::Storage)
}
