//! How the friends are connected with us, how the internet is doing, and what
//! the program has been doing.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use aravan_core::{Core, CoreError, Peer};
use aravan_ui::link::{self, Check, Update};
use aravan_ui::words::household;
use aravan_words::{Network, network};
use tokio::time::timeout;

use super::Worker;
use crate::diary::{Diary, last_crash};
use crate::firewall::{Firewall, Passed};

/// The answer is there already, unless the program has only just started or
/// there is no internet.
const SOON: Duration = Duration::from_secs(3);

impl Worker {
    pub(super) async fn tell_paths(&self, core: &Core) -> Result<(), CoreError> {
        let mut peers = core.peers().await?;
        // A friend with two computers is still one, and is heard the best way.
        let worth = |peer: &Peer| (peer.user, !peer.direct, peer.rtt_ms.unwrap_or(u32::MAX));
        peers.sort_by_key(worth);
        peers.dedup_by_key(|peer| peer.user);
        let paths = peers.into_iter().map(|peer| link::Path {
            user: peer.user,
            direct: peer.direct,
            rtt_ms: peer.rtt_ms,
        });
        self.tell(Update::Paths(paths.collect()));
        Ok(())
    }

    pub(super) fn look_at_the_firewall(&self) {
        self.ask_the_firewall(|_| None);
    }

    pub(super) fn pass_the_firewall(&self) {
        self.ask_the_firewall(|firewall| match firewall.pass() {
            Passed::Failed => Some(household::NOT_PASSED),
            // They know themselves that they have said no.
            Passed::Yes | Passed::Refused => None,
        });
    }

    /// On a thread that nobody waits for: the window of the system may stay
    /// open for minutes, and the program can be closed meanwhile.
    fn ask_the_firewall(&self, first: fn(&dyn Firewall) -> Option<&'static str>) {
        let Some(asker) = self.asker() else { return };
        let firewall = self.firewall.clone();
        std::thread::spawn(move || {
            if let Some(trouble) = first(&*firewall) {
                let _ = asker.send(Update::Trouble(trouble.into()));
            }
            let _ = asker.send(Update::Firewall(match firewall.is_shut() {
                true => link::Firewall::TurnsAway,
                false => link::Firewall::LetsIn,
            }));
        });
    }

    pub(super) fn check_network(&mut self, core: Arc<Core>) {
        let Some(asker) = self.asker() else { return };
        self.checks.spawn(async move {
            let Network {
                verdict,
                about,
                fits_a_node,
                details,
            } = network(&core.surroundings().await);
            let details = details.into_iter();
            let _ = asker.send(Update::Network(Check {
                verdict: verdict.into(),
                about: about.into(),
                fits_a_node,
                details: details.map(|(what, value)| (what.into(), value)).collect(),
            }));
        });
    }
}

/// For whoever repairs the program. Friends have no names there.
pub(super) async fn story(core: &Core, diary: &Diary, data: &Path) -> String {
    let (version, os, cpu) = (
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    let mut story = format!("ARAvan {version}, {os} {cpu}\n\n");
    match timeout(SOON, core.surroundings()).await {
        Ok(around) => {
            let network = network(&around);
            let _ = writeln!(story, "Интернет: {}", network.verdict);
            for (what, value) in network.details {
                let _ = writeln!(story, "{what}: {value}");
            }
        }
        Err(_) => story += "Интернет: не отвечает\n",
    }
    let peers = core.peers().await.unwrap_or_default();
    let _ = writeln!(story, "\nНа связи: {}", peers.len());
    for (number, peer) in peers.iter().enumerate() {
        let way = match peer.direct {
            true => "напрямую",
            false => "через ретранслятор",
        };
        let rtt = peer.rtt_ms.map(|ms| format!(", {ms} мс"));
        let _ = writeln!(story, "{}. {way}{}", number + 1, rtt.unwrap_or_default());
    }
    if let Some(crash) = last_crash(data) {
        let _ = writeln!(story, "\nКак программа сломалась в прошлый раз\n{crash}");
    }
    let _ = write!(story, "\nЧто она делала сейчас\n{}", diary.text());
    story
}
