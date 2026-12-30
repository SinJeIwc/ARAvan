mod homes;
mod quiet;

use std::time::Duration;

use homes::Kind::{Strict, Usual};
use homes::{Kind, meet};

const PAIRS: u64 = 20;

/// How many of the pairs got a direct way, and how long the slowest waited.
async fn met(kinds: [Kind; 2], guess: bool, patience: u64) -> (usize, Duration) {
    let patience = Duration::from_secs(patience);
    let mut times = vec![];
    for chance in 0..PAIRS {
        times.extend(meet(kinds, chance, guess, patience).await);
    }
    (times.len(), times.into_iter().max().unwrap_or_default())
}

#[tokio::test(start_paused = true)]
async fn usual_routers_need_no_guess() {
    let (met, slowest) = met([Usual, Usual], false, 10).await;
    assert_eq!(met, 20);
    assert!(slowest < Duration::from_secs(1), "{slowest:?}");
}

#[tokio::test(start_paused = true)]
async fn strict_router_meets_a_usual_one() {
    for kinds in [[Strict, Usual], [Usual, Strict]] {
        assert_eq!(
            met(kinds, false, 30).await.0,
            0,
            "there is nothing to guess"
        );
        let (met, slowest) = met(kinds, true, 30).await;
        assert!(met > 10, "{met} of 20, the slowest in {slowest:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn two_strict_routers_meet() {
    assert_eq!(
        met([Strict; 2], false, 150).await.0,
        0,
        "there is nothing to guess"
    );
    let (met, slowest) = met([Strict; 2], true, 150).await;
    assert!(met > 10, "{met} of 20, the slowest in {slowest:?}");
}
