//! Who is in the group: the people, their links and computers, and what admins
//! decide about them.

use aravan_protocol::{
    Body, DeviceId, DeviceLink, EventId, INVITE_TTL_MS, MAX_INVITE_PEERS, Rights, Role, Seen,
    Ticket, UserId, UserKey, invite_key,
};

use super::{Core, CoreError};
use crate::identity::{Identity, IdentityError, random};
use crate::journal::{Journal, RoleChange, Roles};
use crate::view::{Decision, OpenInvite};

/// What we are in the group, as far as this computer knows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Standing {
    Member,
    /// Nobody listens to us until an admin takes it back.
    Suspended,
    /// This computer is, not the person: they can come back with their words.
    CutOff,
    Out,
}

impl Core {
    /// A link for one new person. Whoever has it can come in, so it should be
    /// sent in private. It works through any friend who has heard of it.
    pub async fn invite(&self) -> Result<String, CoreError> {
        let secret = random()?;
        let key = invite_key(&secret);
        let expires_ms = self.node.now_ms() + INVITE_TTL_MS;
        let invite = self
            .write(None, Body::InviteCreate { key, expires_ms })
            .await?;
        let DeviceLink { group, peers } = self.whereabouts().await?;
        Ok(Ticket::new(group, invite, secret, peers)?.to_link())
    }

    /// Invites that nobody has used yet, whoever has made them.
    pub async fn invites(&self) -> Result<Vec<OpenInvite>, CoreError> {
        let now_ms = self.node.now_ms();
        self.read(move |journal| Ok(journal.open_invites(now_ms)))
            .await
    }

    /// Nobody can come in with this link any more. An admin may do it with any
    /// link, and whoever else may invite only with their own ones.
    pub async fn cancel_invite(&self, invite: EventId) -> Result<(), CoreError> {
        let invites = vec![(invite, None)];
        self.write(None, Body::InviteClose { invites }).await?;
        Ok(())
    }

    /// A link that tells a restored member where the group is.
    pub async fn device_link(&self) -> Result<String, CoreError> {
        Ok(self.whereabouts().await?.to_link())
    }

    /// Devices to ask: we ourselves, then whoever is online, then the others.
    async fn whereabouts(&self) -> Result<DeviceLink, CoreError> {
        let (own, mut online) = (self.node.device(), self.node.connected());
        let choose = move |journal: &mut Journal| {
            let mut peers = vec![own];
            online.retain(|device| journal.is_welcome(device));
            peers.append(&mut online);
            for device in journal.active_devices() {
                if !peers.contains(&device) {
                    peers.push(device);
                }
            }
            peers.truncate(MAX_INVITE_PEERS);
            DeviceLink {
                group: journal.group(),
                peers,
            }
        };
        Ok(self.node.journal(choose).await?)
    }

    /// Writes down how much of this person we have seen. What comes to light
    /// later counts as said after the decision, whatever its date is. A decision
    /// about ourselves takes our phrase: a thief who has a computer of ours could
    /// make it otherwise.
    async fn decide(
        &self,
        user: UserId,
        phrase: Option<&str>,
        decision: impl FnOnce(Seen) -> Body + Send + 'static,
    ) -> Result<(), CoreError> {
        let owner = (user == self.user()).then(|| self.owner(phrase));
        let decide = move |journal: &mut Journal| vec![decision(journal.seen(&user))];
        Ok(self.node.decide(owner.transpose()?, decide).await?)
    }

    fn owner(&self, phrase: Option<&str>) -> Result<UserKey, CoreError> {
        let owner = UserKey::from_phrase(phrase.ok_or(CoreError::PhraseNeeded)?);
        let owner = owner.map_err(|_| IdentityError::BadPhrase)?;
        match owner.id() == self.user() {
            true => Ok(owner),
            false => Err(CoreError::PhraseNeeded),
        }
    }

    pub async fn standing(&self) -> Result<Standing, CoreError> {
        let (me, device) = (self.user(), self.node.device());
        let find = move |journal: &mut Journal| {
            let timeline = journal.timeline();
            Ok(match timeline.members().get(&me) {
                None => Standing::Out,
                Some(_) if timeline.last_valid_seq(&me, &device).is_some() => Standing::CutOff,
                Some(member) if member.suspended => Standing::Suspended,
                Some(_) => Standing::Member,
            })
        };
        self.read(find).await
    }

    /// The members about whom we may decide.
    pub async fn juniors(&self) -> Result<Vec<UserId>, CoreError> {
        let me = self.user();
        let find = move |journal: &mut Journal| {
            let timeline = journal.timeline();
            let everyone = timeline.members().keys().copied();
            let juniors = everyone.filter(|user| timeline.may_decide_about(&me, user));
            Ok(juniors.collect())
        };
        self.read(find).await
    }

    /// An admin decides about those who became admins later, and about everyone
    /// who is not one.
    pub async fn set_role(&self, user: UserId, role: Role) -> Result<(), CoreError> {
        self.change_role(user, role, None).await
    }

    /// Stops being an admin.
    pub async fn step_down(&self, phrase: &str) -> Result<(), CoreError> {
        self.change_role(self.user(), Role::Member, Some(phrase))
            .await
    }

    async fn change_role(
        &self,
        user: UserId,
        role: Role,
        phrase: Option<&str>,
    ) -> Result<(), CoreError> {
        let decision = move |seen| Body::MemberRole {
            user,
            role,
            seen,
            owner_sig: None,
        };
        self.decide(user, phrase, decision).await
    }

    /// What we may do. An event of ours that takes more than this is refused.
    pub async fn rights(&self) -> Result<Rights, CoreError> {
        let me = self.user();
        self.read(move |journal| Ok(journal.own_rights(&me))).await
    }

    pub async fn roles(&self) -> Result<Roles, CoreError> {
        self.read(|journal| Ok(journal.roles())).await
    }

    /// All of it in one step, see [`Journal::change_roles`].
    pub async fn change_roles(&self, changes: Vec<RoleChange>) -> Result<(), CoreError> {
        let change = move |journal: &mut Journal, identity: &Identity, now_ms| {
            journal.change_roles(identity, changes, now_ms)
        };
        self.node.write_with(change).await?;
        Ok(())
    }

    /// Removes a person. Those who have left can be removed too: that puts an end
    /// to what may still come from them.
    pub async fn remove(&self, user: UserId) -> Result<(), CoreError> {
        self.take_out(user, None).await
    }

    /// Leaves the group.
    pub async fn leave(&self, phrase: &str) -> Result<(), CoreError> {
        self.take_out(self.user(), Some(phrase)).await
    }

    async fn take_out(&self, user: UserId, phrase: Option<&str>) -> Result<(), CoreError> {
        let decision = move |seen| Body::MemberRemove {
            user,
            seen,
            owner_sig: None,
        };
        self.decide(user, phrase, decision).await
    }

    /// Until this is taken back, nobody accepts anything from the person, and
    /// voice rooms are closed to them. An admin stops being one.
    pub async fn suspend(&self, user: UserId, suspended: bool) -> Result<(), CoreError> {
        let decision = move |journal: &mut Journal| {
            let seen = journal.seen(&user);
            vec![Body::MemberSuspend {
                user,
                suspended,
                seen,
            }]
        };
        Ok(self.node.decide(None, decision).await?)
    }

    /// What this person has decided about the group and what still holds, from the
    /// oldest to the newest. Of our own decisions, only those from our other
    /// computers.
    pub async fn decisions_of(&self, user: UserId) -> Result<Vec<Decision>, CoreError> {
        self.read(move |journal| journal.decisions_of(&user)).await
    }

    /// It was not the person who decided this, but the thief of that computer. So
    /// neither this nor anything that was written there later counts. If we are
    /// that person, this takes our phrase, otherwise it takes an admin.
    pub async fn disown(&self, decision: &Decision, phrase: Option<&str>) -> Result<(), CoreError> {
        let (id, last_valid_seq) = (decision.id, decision.seq.saturating_sub(1));
        self.cut_off(
            decision.author,
            decision.device,
            Some(last_valid_seq),
            phrase,
        )
        .await?;
        let stands =
            move |journal: &mut Journal| journal.timeline().control_verdict(&id) == Some(Ok(()));
        match self.node.journal(stands).await? {
            true => Err(CoreError::StillStands),
            false => Ok(()),
        }
    }

    /// Cuts off a device after the last event that we have from it. If it is
    /// ours, this takes our phrase.
    pub async fn revoke(&self, device: DeviceId, phrase: Option<&str>) -> Result<(), CoreError> {
        let me = self.user();
        let find = move |journal: &mut Journal| {
            let owners: Vec<_> = journal.timeline().owners(&device).collect();
            let ours = owners.iter().find(|owner| **owner == me);
            ours.or(owners.first()).copied()
        };
        let user = self.node.journal(find).await?.ok_or(CoreError::Unknown)?;
        self.cut_off(user, device, None, phrase).await
    }

    async fn cut_off(
        &self,
        user: UserId,
        device: DeviceId,
        last_valid_seq: Option<u64>,
        phrase: Option<&str>,
    ) -> Result<(), CoreError> {
        let is_ours = user == self.user();
        let owner = is_ours.then(|| self.owner(phrase)).transpose()?;
        let revoke = move |journal: &mut Journal| {
            let last_seq = || journal.last_seq(&user, &device);
            vec![Body::DeviceRevoke {
                user,
                device,
                last_valid_seq: last_valid_seq.unwrap_or_else(last_seq),
                owner_sig: None,
            }]
        };
        Ok(self.node.decide(owner, revoke).await?)
    }
}
