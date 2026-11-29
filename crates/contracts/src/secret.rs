//! Serialises a secret onto the wire, deliberately and in one place. Mirrors
//! `services/api/src/secret.rs`: a field opts in with `serialize_with`, so a secret never
//! reaches a JSON body by riding along in a struct someone serialised.

use secrecy::{ExposeSecret as _, SecretString};
use serde::Serializer;

/// Serialises a [`SecretString`] as the plain string it wraps.
///
/// # Errors
/// Returns whatever the underlying [`Serializer`] returns.
pub(crate) fn expose_onto_wire<S: Serializer>(
    secret: &SecretString,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(secret.expose_secret())
}

#[cfg(test)]
mod tests {
    use secrecy::SecretString;
    use serde::Serialize;

    #[derive(Serialize)]
    struct Body {
        #[serde(serialize_with = "super::expose_onto_wire")]
        code: SecretString,
    }

    /// The opt-in lands on the wire as a plain string, the form the receiving service
    /// deserialises back into a `SecretString`.
    #[test]
    fn an_opted_in_field_serialises_as_a_plain_string() {
        let json = serde_json::to_string(&Body {
            code: SecretString::from("the-code"),
        })
        .expect("serialises");
        assert_eq!(json, r#"{"code":"the-code"}"#);
    }
}
