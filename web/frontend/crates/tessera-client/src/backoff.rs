//! Exponential backoff for transient refresh failures.

/// Doubling delays between a floor and a ceiling, reset by any definitive answer. All three
/// values are milliseconds.
#[derive(Debug, Clone)]
pub struct Backoff {
    floor: u32,
    ceiling: u32,
    next: u32,
}

impl Backoff {
    /// A backoff that starts at `start_ms` and never exceeds `max_ms`.
    pub fn new(start_ms: u32, max_ms: u32) -> Self {
        Self {
            floor: start_ms,
            ceiling: max_ms,
            next: start_ms.min(max_ms),
        }
    }

    /// The delay to wait now; the following one doubles, up to the ceiling.
    pub fn next_delay(&mut self) -> u32 {
        let delay = self.next;
        self.next = self.next.saturating_mul(2).min(self.ceiling);
        delay
    }

    /// Back to the floor, after an answer that was not a transient failure.
    pub fn reset(&mut self) {
        self.next = self.floor.min(self.ceiling);
    }
}

#[cfg(test)]
mod tests {
    use super::Backoff;

    #[test]
    fn doubles_up_to_the_ceiling_and_resets_to_the_floor() {
        let mut backoff = Backoff::new(2_000, 60_000);
        let delays: Vec<u32> = (0..7).map(|_| backoff.next_delay()).collect();
        assert_eq!(
            delays,
            [2_000, 4_000, 8_000, 16_000, 32_000, 60_000, 60_000]
        );
        backoff.reset();
        assert_eq!(backoff.next_delay(), 2_000);
    }
}
