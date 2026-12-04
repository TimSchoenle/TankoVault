//! The tower layer: authenticates each request once, for every handler, extractor and limiter
//! behind it to read.

use crate::authenticate::{Authenticator, Outcome};
use crate::challenge::DPOP_NONCE;
use http::{HeaderValue, Request, Response};
use serde::de::DeserializeOwned;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tessera_core::VersionedClaims;
use tessera_core::dpop::ReplayGuard;
use time::OffsetDateTime;
use tower::{Layer, Service};

/// Authenticates every request into its extensions as an [`Outcome<C>`], and gives every
/// response to a bound token a fresh `DPoP-Nonce`, so the client's next proof needs no retry.
///
/// It refuses nothing itself: whatever reads the outcome decides, so a public route behind the
/// same layer still answers an anonymous caller.
pub struct AuthLayer<C, G> {
    authenticator: Arc<Authenticator<G>>,
    claims: PhantomData<fn() -> C>,
}

impl<C, G> AuthLayer<C, G> {
    /// A layer authenticating with `authenticator`.
    #[must_use]
    pub fn new(authenticator: Arc<Authenticator<G>>) -> Self {
        Self {
            authenticator,
            claims: PhantomData,
        }
    }
}

impl<C, G> Clone for AuthLayer<C, G> {
    fn clone(&self) -> Self {
        Self::new(Arc::clone(&self.authenticator))
    }
}

impl<S, C, G> Layer<S> for AuthLayer<C, G> {
    type Service = AuthService<S, C, G>;

    fn layer(&self, inner: S) -> Self::Service {
        AuthService {
            inner,
            authenticator: Arc::clone(&self.authenticator),
            claims: PhantomData,
        }
    }
}

/// The service [`AuthLayer`] wraps around another.
pub struct AuthService<S, C, G> {
    inner: S,
    authenticator: Arc<Authenticator<G>>,
    claims: PhantomData<fn() -> C>,
}

impl<S: Clone, C, G> Clone for AuthService<S, C, G> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            authenticator: Arc::clone(&self.authenticator),
            claims: PhantomData,
        }
    }
}

impl<S, C, G, B, R> Service<Request<B>> for AuthService<S, C, G>
where
    G: ReplayGuard + 'static,
    S: Service<Request<B>, Response = Response<R>> + Clone + Send + 'static,
    S::Future: Send,
    B: Send + 'static,
    C: DeserializeOwned + VersionedClaims + Clone + Send + Sync + 'static,
{
    type Response = Response<R>;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, request: Request<B>) -> Self::Future {
        let (mut parts, body) = request.into_parts();
        // The clone polled ready is the one that is called; the fresh clone waits for the next
        // `poll_ready`.
        let fresh = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, fresh);
        let authenticator = Arc::clone(&self.authenticator);
        Box::pin(async move {
            let outcome = authenticator
                .authenticate::<C>(&parts, OffsetDateTime::now_utc())
                .await;
            let jkt = match &outcome {
                Outcome::Admitted(admitted) => {
                    admitted.claims.cnf.as_ref().map(|cnf| cnf.jkt.clone())
                }
                _ => None,
            };
            parts.extensions.insert(outcome);
            let mut response = inner.call(Request::from_parts(parts, body)).await?;
            if let Some(jkt) = jkt {
                // Issued at the response's time, not the request's: a handler that ran into the
                // next bucket would otherwise hand out a nonce the next proof is refused with.
                let nonce = authenticator
                    .dpop
                    .nonces
                    .issue(&jkt, OffsetDateTime::now_utc());
                if let Ok(value) = HeaderValue::from_str(&nonce) {
                    response.headers_mut().insert(DPOP_NONCE, value);
                }
            }
            Ok(response)
        })
    }
}
