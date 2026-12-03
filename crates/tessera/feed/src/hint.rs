//! The wire form of a change hint, shared by every channel that carries one.
//!
//! Postgres `NOTIFY` and Redis pub/sub carry the same small JSON object: `k` names the kind and
//! `t` is the change's time in seconds since the Unix epoch.

use tessera_core::Event;
use time::OffsetDateTime;

/// The payload of a heartbeat, which carries no change.
pub const HEARTBEAT: &str = r#"{"k":"hb"}"#;

/// `event` as a hint payload.
#[must_use]
pub fn encode(event: &Event) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a hint's time is a hint: the store's own record, read on confirmation, is exact"
    )]
    let seconds = |at: &OffsetDateTime| at.unix_timestamp_nanos() as f64 / 1e9;
    match event {
        Event::Epoch { subject, epoch, at } => {
            serde_json::json!({ "k": "epoch", "s": subject, "e": epoch, "t": seconds(at) })
        }
        Event::SubjectGone { subject, at } => {
            serde_json::json!({ "k": "gone", "s": subject, "t": seconds(at) })
        }
        Event::SessionEnded { session, at } => {
            serde_json::json!({ "k": "session", "id": session.to_string(), "t": seconds(at) })
        }
    }
    .to_string()
}

/// The change a payload announces; `None` for a heartbeat or anything unrecognised.
#[must_use]
pub fn decode(payload: &str) -> Option<Event> {
    let value: serde_json::Value = serde_json::from_str(payload).ok()?;
    let at = at(value.get("t")?.as_f64()?)?;
    match value.get("k")?.as_str()? {
        "epoch" => Some(Event::Epoch {
            subject: value.get("s")?.as_str()?.to_owned(),
            epoch: value.get("e")?.as_i64()?,
            at,
        }),
        "gone" => Some(Event::SubjectGone {
            subject: value.get("s")?.as_str()?.to_owned(),
            at,
        }),
        "session" => Some(Event::SessionEnded {
            session: value.get("id")?.as_str()?.parse().ok()?,
            at,
        }),
        _ => None,
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "seconds since the epoch, as Postgres's `extract(epoch …)` gives them, fit i128 \
              nanoseconds with room to spare; sub-nanosecond digits are noise"
)]
fn at(seconds: f64) -> Option<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos((seconds * 1e9) as i128).ok()
}

#[cfg(test)]
mod tests {
    use super::{HEARTBEAT, decode, encode};
    use tessera_core::Event;
    use time::OffsetDateTime;
    use uuid::Uuid;

    #[test]
    fn notifications_parse_into_events_and_heartbeats_into_nothing() {
        let epoch =
            decode(r#"{"k":"epoch","s":"u-1","e":3,"r":"admin_revoked","t":1800000000.25}"#);
        assert!(
            matches!(epoch, Some(Event::Epoch { ref subject, epoch: 3, .. }) if subject == "u-1")
        );
        let id = Uuid::now_v7();
        let ended = decode(&format!(r#"{{"k":"session","id":"{id}","t":1800000000}}"#));
        assert!(matches!(ended, Some(Event::SessionEnded { session, .. }) if session == id));
        assert!(matches!(
            decode(r#"{"k":"gone","s":"u-1","t":1800000000}"#),
            Some(Event::SubjectGone { .. })
        ));
        assert_eq!(decode(HEARTBEAT), None);
        assert_eq!(decode("not json"), None);
    }

    #[test]
    fn every_event_round_trips_through_its_payload() {
        let at = OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp");
        for event in [
            Event::Epoch {
                subject: "u-1".to_owned(),
                epoch: 4,
                at,
            },
            Event::SubjectGone {
                subject: "u-1".to_owned(),
                at,
            },
            Event::SessionEnded {
                session: Uuid::now_v7(),
                at,
            },
        ] {
            assert_eq!(decode(&encode(&event)), Some(event));
        }
    }
}
