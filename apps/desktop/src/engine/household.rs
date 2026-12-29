//! Who is in the group, what they may do, and who can still come in.

use aravan_core::{Core, CoreError, journal, view};
use aravan_protocol::{EventId, UserId};
use aravan_ui::link::{Decision, Deed, Invite, RoleChange, Standing, Update};
use aravan_words::{decision, explain};

use super::Worker;

/// The screens know nothing about the core, so they have a word of their own
/// for the same.
pub(super) fn role_change(change: RoleChange) -> journal::RoleChange {
    match change {
        RoleChange::Create { card, holders } => journal::RoleChange::Create { card, holders },
        RoleChange::Edit { role, card } => journal::RoleChange::Edit { role, card },
        RoleChange::Delete(role) => journal::RoleChange::Delete(role),
        RoleChange::Give { user, role } => journal::RoleChange::Give { user, role },
    }
}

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

    /// The words come from the person and go nowhere but to the core.
    pub(super) async fn swear(&self, core: &Core, deed: Deed, words: &str) {
        let done = match deed {
            Deed::StepDown => core.step_down(words).await,
            Deed::Leave => core.leave(words).await,
            Deed::CutOffThisComputer => core.revoke(core.node().device(), Some(words)).await,
            Deed::Disown(decision) => disown(core, core.user(), decision, Some(words)).await,
        };
        let trouble = done.err().map(|e| explain(&e));
        self.tell(Update::Sworn { trouble });
    }

    /// To the first screen. The history stays where it is.
    pub(super) async fn start_over(&mut self) {
        // Files that are being sent hold the group for a while.
        self.tell(Update::Busy);
        self.leave().await;
        self.words_wait = false;
        self.typing = vec![];
        self.look_for_a_group().await;
        self.tell_everything().await;
    }

    /// There may be one, although the person is not in it now.
    pub(super) async fn look_for_a_group(&mut self) {
        self.has_group = Core::has_group(&self.config).await.unwrap_or(false);
    }

    /// Nobody tells the person that they were removed. All who are here just
    /// refuse to talk. But somebody who has not heard of a newcomer does so too.
    pub(super) async fn standing(&self, core: &Core) -> Result<Standing, CoreError> {
        use aravan_core::Standing as Own;
        let unwelcome = !self.refused_by.is_empty() && core.peers().await?.is_empty();
        Ok(match core.standing().await? {
            Own::Member | Own::Suspended if unwelcome => Standing::Unwelcome,
            Own::Member => Standing::Member,
            Own::Suspended => Standing::Suspended,
            Own::CutOff => Standing::CutOff,
            Own::Out => Standing::Out,
        })
    }
}

/// Our own decisions cannot be undone without the words.
pub(super) async fn disown(
    core: &Core,
    by: UserId,
    decision: EventId,
    words: Option<&str>,
) -> Result<(), CoreError> {
    let made: Vec<view::Decision> = core.decisions_of(by).await?;
    let made = made.into_iter().find(|made| made.id == decision);
    core.disown(&made.ok_or(CoreError::Unknown)?, words).await
}

/// Whoever has been in the group and is not there any more.
pub(super) async fn gone(core: &Core) -> Result<Vec<(UserId, String)>, CoreError> {
    let people = core.people().await?;
    let mut everyone = core.everyone().await?;
    everyone.retain(|(user, _)| people.iter().all(|person| person.user != *user));
    Ok(everyone)
}
