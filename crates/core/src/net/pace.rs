//! Keeps the originals of the album from taking the whole connection.

use std::time::Duration;

use tokio::sync::{Mutex, MutexGuard};
use tokio::time::{Instant, sleep_until};

pub(crate) struct Pace {
    /// Bytes in a second.
    speed: u64,
    free_at: Mutex<Instant>,
}

/// Nobody else may take anything while somebody has it.
pub(crate) struct Turn<'a> {
    speed: u64,
    free_at: MutexGuard<'a, Instant>,
}

impl Pace {
    pub fn new(speed: u64) -> Pace {
        Pace {
            speed: speed.max(1),
            free_at: Mutex::new(Instant::now()),
        }
    }

    /// Waits as long as everything that was taken before should have needed.
    pub async fn turn(&self) -> Turn<'_> {
        let free_at = self.free_at.lock().await;
        sleep_until(*free_at).await;
        let speed = self.speed;
        Turn { speed, free_at }
    }
}

impl Turn<'_> {
    pub fn take(mut self, bytes: u64) {
        let needs = Duration::from_secs_f64(bytes as f64 / self.speed as f64);
        *self.free_at = Instant::now() + needs;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn many_together_are_not_faster_than_one() {
        let pace = Arc::new(Pace::new(100));
        let start = Instant::now();
        let mut lanes = tokio::task::JoinSet::new();
        for _ in 0..4 {
            let pace = pace.clone();
            lanes.spawn(async move {
                for _ in 0..5 {
                    pace.turn().await.take(50);
                }
            });
        }
        lanes.join_all().await;
        // The last one does not wait for itself.
        assert_eq!(start.elapsed().as_millis(), 19 * 500);
    }

    /// Whoever has waited in vain, or has found nothing to take.
    #[tokio::test(start_paused = true)]
    async fn unused_turn_costs_nothing() {
        let pace = Pace::new(100);
        pace.turn().await.take(100);
        let start = Instant::now();
        let hurry = Duration::from_millis(300);
        assert!(tokio::time::timeout(hurry, pace.turn()).await.is_err());
        drop(pace.turn().await);
        drop(pace.turn().await);
        assert_eq!(start.elapsed().as_millis(), 1000);
    }
}
