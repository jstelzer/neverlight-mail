//! How long to wait before reconnecting an account.

use std::time::Duration;

/// The wait before reconnecting after `failures` consecutive failures,
/// counting the one just seen: 5 s after the first, 15 s, 30 s, then 60 s
/// for every one after. Count the failure, then ask.
pub fn reconnect_delay(failures: u32) -> Duration {
    Duration::from_secs(match failures {
        0 | 1 => 5,
        2 => 15,
        3 => 30,
        _ => 60,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backs_off_to_a_minute() {
        let secs: Vec<u64> = (1..7).map(|n| reconnect_delay(n).as_secs()).collect();
        assert_eq!(secs, [5, 15, 30, 60, 60, 60]);
        assert_eq!(reconnect_delay(0).as_secs(), 5);
        assert_eq!(reconnect_delay(u32::MAX).as_secs(), 60);
    }
}
