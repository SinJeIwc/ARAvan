mod homes;
mod quiet;

use std::time::Duration;

use homes::Kind::{Strict, Usual};
use homes::{Distances, Kind, meet};

const PAIRS: u64 = 40;

/// The relay may be on another continent, but the server that tells our port
/// is always near.
const FAR: Distances = distances(30, 240);

const fn distances(server: u64, relay: u64) -> Distances {
    Distances {
        server: Duration::from_millis(server),
        relay: Duration::from_millis(relay),
    }
}

/// How many pairs of a hundred have got a direct way.
async fn met(kinds: [Kind; 2], distances: Distances, guess: bool, patience: u64) -> u64 {
    let patience = Duration::from_secs(patience);
    let mut met = 0;
    for chance in 0..PAIRS {
        let way = meet(kinds, chance, distances, guess, patience).await;
        met += u64::from(way.is_some());
    }
    met * 100 / PAIRS
}

#[tokio::test(start_paused = true)]
async fn usual_routers_need_no_guess() {
    assert_eq!(met([Usual, Usual], FAR, false, 2).await, 100);
}

#[tokio::test(start_paused = true)]
async fn strict_router_meets_a_usual_one() {
    for kinds in [[Strict, Usual], [Usual, Strict]] {
        let met = async |guess| met(kinds, FAR, guess, 30).await;
        assert_eq!(met(false).await, 0, "there is nothing to guess");
        let met = met(true).await;
        assert!(met > 70, "{met}%");
    }
}

#[tokio::test(start_paused = true)]
async fn two_strict_routers_meet() {
    let met = async |guess, patience| met([Strict; 2], FAR, guess, patience).await;
    assert_eq!(met(false, 150).await, 0, "there is nothing to guess");
    let (soon, later) = (met(true, 30).await, met(true, 150).await);
    assert!(soon > 60 && later > 90, "{soon}% and {later}%");
}

/// They take each other's ports: when one of them asks, the guess of the other
/// one is gone.
#[tokio::test(start_paused = true)]
async fn neighbours_behind_one_address_meet() {
    for distances in [FAR, distances(30, 60)] {
        let mut met = 0;
        for chance in 0..PAIRS {
            let way = homes::neighbours_meet(chance, distances, Duration::from_secs(150)).await;
            met += u64::from(way.is_some());
        }
        assert!(met * 100 / PAIRS > 80, "{met} of {PAIRS}, {distances:?}");
    }
}

/// Why it matters whom we ask.
#[tokio::test(start_paused = true)]
async fn late_answer_is_a_worse_guess() {
    let met = async |server| met([Strict; 2], distances(server, 240), true, 30).await;
    let (quick, slow) = (met(30).await, met(600).await);
    assert!(quick > slow + 20, "{quick}% and {slow}%");
}

/// Not a model: the router and the provider of this computer. It takes a few
/// minutes.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the internet and a strict router"]
async fn two_friends_meet_here() {
    let mut met = 0;
    for _ in 0..4 {
        let way = homes::meet_here(FAR, Duration::from_secs(270)).await;
        println!("a direct way is found after {way:?}");
        met += u32::from(way.is_some());
    }
    assert!(met > 0);
}
