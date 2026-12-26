//! Who is in the group, what they may do, and who can still come in.

use aravan_core::view;
use aravan_core::{Core, CoreError};
use aravan_protocol::{EventId, UserId};
use aravan_ui::link::{Decision, Invite, Standing, Update};
use aravan_words::decision;

use super::Worker;

impl Worker {
    pub(super) async fn tell_invites(&self, core: &Core) -> Result<(), CoreError> {
        let now = core.node().now_ms();
        let invites = core.invites().await?.into_iter().map(|invite| Invite {
            id: invite.id,
            by: invite.author,
            left_ms: invite.expires_ms.saturating_sub(now),
        });
        self.tell(Update::Invites(invites.collect()));
        Ok(())
    }

    pub(super) async fn tell_decisions(&self, core: &Core, by: UserId) -> Result<(), CoreError> {
        let now = core.node().now_ms();
        let decisions = core.decisions_of(by).await?;
        let decisions = decisions.iter().map(|made| Decision {
            id: made.id,
            ago_ms: now.saturating_sub(made.at_ms),
            what: decision(made),
        });
        let decisions = decisions.collect();
        self.tell(Update::Decisions { by, decisions });
        Ok(())
    }

    pub(super) async fn disown(
        &self,
        core: &Core,
        by: UserId,
        decision: EventId,
    ) -> Result<(), CoreError> {
        let made: Vec<view::Decision> = core.decisions_of(by).await?;
        let made = made.into_iter().find(|made| made.id == decision);
        core.disown(&made.ok_or(CoreError::Unknown)?, None).await
    }
}

/// Whoever has been in the group and is not there any more.
pub(super) async fn gone(core: &Core) -> Result<Vec<(UserId, String)>, CoreError> {
    let people = core.people().await?;
    let mut everyone = core.everyone().await?;
    everyone.retain(|(user, _)| people.iter().all(|person| person.user != *user));
    Ok(everyone)
}

pub(super) async fn standing(core: &Core) -> Result<Standing, CoreError> {
    use aravan_core::Standing as Own;
    Ok(match core.standing().await? {
        Own::Member => Standing::Member,
        Own::Suspended => Standing::Suspended,
        Own::CutOff => Standing::CutOff,
        Own::Out => Standing::Out,
    })
}
