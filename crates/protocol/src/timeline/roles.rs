//! Which roles there are, and what everybody may do.
//!
//! What a role allows changes over time, and every event is judged by what was
//! allowed at its place.

use std::collections::BTreeMap;

use super::{Place, Reject, Status, Timeline};
use crate::body::Role;
use crate::ids::{RoleId, UserId};
use crate::rights::{Right, Rights, RoleCard};

/// What something was from which place on.
type History<T> = Vec<(Place, T)>;

#[derive(Clone, PartialEq, Debug, Default)]
pub(super) struct Roles {
    everyone: History<Rights>,
    /// `None` after the role was deleted.
    own: BTreeMap<RoleId, History<Option<RoleCard>>>,
}

impl Roles {
    pub fn allow_everyone(&mut self, at: &Place, rights: Rights) {
        self.everyone.push((at.clone(), without_judge(rights)));
    }

    pub fn create(&mut self, at: &Place, role: RoleId, card: &RoleCard) {
        self.own
            .insert(role, vec![(at.clone(), Some(as_it_counts(card)))]);
    }

    /// A deleted role does not come back: another admin may have wanted to change
    /// it without having heard of that.
    pub fn change(
        &mut self,
        at: &Place,
        role: RoleId,
        card: Option<&RoleCard>,
    ) -> Result<(), Reject> {
        let cards = self.own.get_mut(&role).ok_or(Reject::UnknownRole)?;
        if let Some((_, None)) = cards.last() {
            return Err(Reject::UnknownRole);
        }
        cards.push((at.clone(), card.map(as_it_counts)));
        Ok(())
    }

    /// What this role allows at this place, or now.
    pub fn rights(&self, role: Role, at: Option<&Place>) -> Rights {
        let everyone = before(&self.everyone, at).copied();
        let everyone = everyone.unwrap_or(Rights::OF_EVERYONE);
        match role {
            Role::Admin => Rights::ALL,
            Role::Member => everyone,
            Role::Own(role) => {
                let cards = self.own.get(&role).and_then(|cards| before(cards, at));
                let card = cards.and_then(Option::as_ref);
                everyone.and(card.map_or(Rights::NONE, |card| card.rights))
            }
        }
    }
}

fn as_it_counts(card: &RoleCard) -> RoleCard {
    RoleCard {
        rights: without_judge(card.rights),
        ..card.clone()
    }
}

fn without_judge(rights: Rights) -> Rights {
    rights.with(Right::Judge, false)
}

/// The last one before this place, or of all.
fn before<'a, T>(history: &'a History<T>, at: Option<&Place>) -> Option<&'a T> {
    let known = at.map_or(history.len(), |at| {
        history.partition_point(|(place, _)| place < at)
    });
    history[..known].last().map(|(_, value)| value)
}

impl Timeline {
    /// What this person may do now.
    pub fn rights(&self, user: &UserId) -> Rights {
        let member = self.members.get(user).filter(|member| !member.suspended);
        member.map_or(Rights::NONE, |member| self.roles.rights(member.role, None))
    }

    /// What they may do at this place.
    pub fn rights_at(&self, user: &UserId, at: &Place) -> Rights {
        match self.status_at(user, at) {
            Status::Active(role) => self.roles.rights(role, Some(at)),
            Status::Suspended(_) | Status::NotMember => Rights::NONE,
        }
    }

    /// What everybody may do now.
    pub fn everyone(&self) -> Rights {
        self.roles.rights(Role::Member, None)
    }

    /// The roles that the group has made for itself, from the oldest.
    pub fn roles(&self) -> Vec<(RoleId, RoleCard)> {
        let own = self.roles.own.iter();
        let mut roles: Vec<_> = own
            .filter_map(|(id, cards)| {
                let (created, _) = cards.first()?;
                let (_, card) = cards.last()?;
                Some((created, *id, card.clone()?))
            })
            .collect();
        roles.sort_by_key(|(created, ..)| *created);
        let roles = roles.into_iter().map(|(_, id, card)| (id, card));
        roles.collect()
    }

    /// Who has created the group, as long as nobody is senior to them.
    pub fn founder(&self) -> Option<UserId> {
        let (user, since) = self.genesis.as_ref()?;
        (self.ranks.get(user) == Some(since)).then_some(*user)
    }

    /// When the rights of this person have changed, and to what.
    pub(super) fn rights_over_time(&self, user: &UserId) -> History<Rights> {
        let changes = self.changes.get(user).map_or(&[][..], Vec::as_slice);
        let roles = changes.iter().filter_map(|(_, status)| match status {
            Status::Active(Role::Own(role)) => self.roles.own.get(role),
            _ => None,
        });
        let mut places: Vec<_> = changes.iter().map(|(place, _)| place).collect();
        places.extend(self.roles.everyone.iter().map(|(place, _)| place));
        places.extend(roles.flatten().map(|(place, _)| place));
        places.sort();
        places.dedup();
        let mut history: History<Rights> = vec![];
        for (n, place) in places.iter().enumerate() {
            let rights = match places.get(n + 1) {
                Some(next) => self.rights_at(user, next),
                None => self.rights(user),
            };
            let last = history.last().map_or(Rights::NONE, |(_, rights)| *rights);
            if rights != last {
                history.push(((*place).clone(), rights));
            }
        }
        history
    }
}

#[cfg(test)]
mod tests {
    use crate::hlc::Hlc;
    use crate::testkit::{Actor, two_member_group};
    use crate::*;

    const CHANNEL: Option<ChannelId> = Some(ChannelId(EventId([7; 32])));
    const TARGET: EventId = EventId([8; 32]);

    fn card(rights: &[Right]) -> RoleCard {
        RoleCard {
            name: "проводник".into(),
            colour: 3,
            rights: Rights::of(rights),
        }
    }

    fn edit(role: Option<RoleId>, rights: &[Right]) -> Body {
        Body::RoleEdit {
            role,
            card: card(rights),
        }
    }

    fn give(user: &Actor, role: Role) -> Body {
        Body::MemberRole {
            user: user.user.id(),
            role,
            seen: user.seen(),
            owner_sig: None,
        }
    }

    fn suspend(user: &Actor, suspended: bool) -> Body {
        Body::MemberSuspend {
            user: user.user.id(),
            suspended,
            seen: user.seen(),
        }
    }

    fn seen(user: &Actor) -> Body {
        Body::MemberSeen {
            user: user.user.id(),
            seen: user.seen(),
        }
    }

    fn channel() -> Body {
        Body::ChannelCreate {
            name: "игры".into(),
            kind: ChannelKind::Text,
        }
    }

    fn message() -> Body {
        Body::MessageCreate {
            text: "привет".into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        }
    }

    /// Of a message that somebody else has written.
    fn clean() -> Body {
        Body::MessageDelete { target: TARGET }
    }

    fn judge(t: &Timeline, event: &VerifiedEvent) -> Verdict {
        let author = UserId([9; 32]);
        t.verdict(event, Some(&TargetInfo { author }))
    }

    fn with(events: &[VerifiedEvent], more: &[&VerifiedEvent]) -> Vec<VerifiedEvent> {
        let more = more.iter().map(|event| (*event).clone());
        events.iter().cloned().chain(more).collect()
    }

    /// Borya has a role with these rights since 5000 ms.
    fn with_role(rights: &[Right]) -> (GroupId, Actor, Actor, Vec<VerifiedEvent>, RoleId) {
        let (g, mut anya, borya, mut events) = two_member_group();
        let created = anya.emit(g, None, Body::RoleCreate(card(rights)), 4_000);
        let role = RoleId(created.id);
        let given = anya.emit(g, None, give(&borya, Role::Own(role)), 5_000);
        events.extend([created, given]);
        (g, anya, borya, events, role)
    }

    #[test]
    fn everyone_can_make_channels_until_it_is_forbidden() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let early = borya.emit(g, None, channel(), 4_000);
        let t = Timeline::build(g, &events);
        assert_eq!(t.everyone(), Rights::OF_EVERYONE);
        assert_eq!(judge(&t, &early), Verdict::Accept);

        events.push(anya.emit(g, None, edit(None, &[Right::MakeStories]), 5_000));
        let late = borya.emit(g, None, channel(), 6_000);
        let t = Timeline::build(g, &events);
        assert_eq!(t.everyone(), Rights::of(&[Right::MakeStories]));
        assert_eq!(t.rights(&borya.user.id()), t.everyone());
        assert_eq!(judge(&t, &early), Verdict::Accept);
        assert_eq!(judge(&t, &late), Verdict::Reject(Reject::NotAllowed));
    }

    #[test]
    fn admin_can_do_everything_whatever_the_roles_say() {
        let (g, mut anya, _, mut events) = two_member_group();
        events.push(anya.emit(g, None, edit(None, &[]), 4_000));
        let t = Timeline::build(g, &events);
        assert_eq!(t.rights(&anya.user.id()), Rights::ALL);
        for (channel, body) in [(None, channel()), (CHANNEL, clean())] {
            let event = anya.emit(g, channel, body, 5_000);
            assert_eq!(judge(&t, &event), Verdict::Accept);
        }
    }

    #[test]
    fn own_role_adds_to_everyone() {
        let rename = Body::ChannelRename {
            name: "кино".into(),
        };
        let block = Body::FileBlock {
            hash: BlobHash([4; 32]),
        };
        for (right, channel, body, refusal) in [
            (Right::MakePlaces, None, channel(), Reject::NotAllowed),
            (Right::MakePlaces, CHANNEL, rename, Reject::NotAllowed),
            (
                Right::DropPlaces,
                CHANNEL,
                Body::ChannelDelete,
                Reject::NotAllowed,
            ),
            (Right::Clean, CHANNEL, clean(), Reject::NotAuthor),
            (Right::BlockFiles, None, block, Reject::NotAllowed),
        ] {
            let (g, mut anya, mut borya, mut events, role) = with_role(&[]);
            events.push(anya.emit(g, None, edit(None, &[Right::MakeStories]), 6_000));
            let event = borya.emit(g, channel, body, 8_000);
            let without = Timeline::build(g, &events);
            assert_eq!(judge(&without, &event), Verdict::Reject(refusal));

            events.push(anya.emit(g, None, edit(Some(role), &[right]), 7_000));
            let t = Timeline::build(g, &events);
            assert_eq!(judge(&t, &event), Verdict::Accept, "{right:?}");
            let both = Rights::of(&[Right::MakeStories, right]);
            assert_eq!(t.rights(&borya.user.id()), both);
        }
    }

    #[test]
    fn rights_count_where_the_event_stands() {
        let (g, mut anya, mut borya, mut events, role) = with_role(&[Right::DropPlaces]);
        let mut drop_at = |ms| borya.emit(g, CHANNEL, Body::ChannelDelete, ms);
        let written = [5_500, 6_500, 7_500, 8_500].map(&mut drop_at);
        events.extend([
            anya.emit(g, None, edit(Some(role), &[]), 6_000),
            anya.emit(g, None, edit(Some(role), &[Right::DropPlaces]), 7_000),
            anya.emit(g, None, Body::RoleDelete { role }, 8_000),
        ]);
        let t = Timeline::build(g, &events);
        let allowed = written.map(|event| judge(&t, &event) == Verdict::Accept);
        assert_eq!(allowed, [true, false, true, false]);
    }

    #[test]
    fn only_admins_write_roles() {
        let (g, anya, mut borya, events, role) = with_role(&[Right::MakePlaces]);
        for body in [
            Body::RoleCreate(card(&[])),
            edit(Some(role), &[Right::Clean]),
            edit(None, &[Right::Clean]),
            Body::RoleDelete { role },
            give(&borya, Role::Own(role)),
            seen(&anya),
        ] {
            let attempt = borya.emit(g, None, body, 6_000);
            let t = Timeline::build(g, &with(&events, &[&attempt]));
            let verdict = t.control_verdict(&attempt.id);
            assert_eq!(verdict, Some(Err(Reject::NotAdmin)));
            assert_eq!(t.roles(), [(role, card(&[Right::MakePlaces]))]);
        }
    }

    /// Otherwise the thief of one computer could throw out all the others.
    #[test]
    fn judge_in_a_card_means_nothing() {
        let (g, anya, mut borya, events, role) = with_role(&[Right::Judge, Right::Clean]);
        let remove = Body::MemberRemove {
            user: anya.user.id(),
            seen: Seen::default(),
            owner_sig: None,
        };
        let attempt = borya.emit(g, None, remove, 6_000);
        let t = Timeline::build(g, &with(&events, &[&attempt]));
        assert!(!t.rights(&borya.user.id()).has(Right::Judge));
        assert_eq!(t.roles(), [(role, card(&[Right::Clean]))]);
        let verdict = t.control_verdict(&attempt.id);
        assert_eq!(verdict, Some(Err(Reject::NotAdmin)));
    }

    #[test]
    fn deleted_role_leaves_a_plain_member() {
        let (g, mut anya, borya, mut events, role) = with_role(&[Right::Clean]);
        events.push(anya.emit(g, None, Body::RoleDelete { role }, 6_000));
        let t = Timeline::build(g, &events);
        assert_eq!(t.rights(&borya.user.id()), Rights::OF_EVERYONE);
        assert_eq!(t.roles(), []);

        // Its deletion may come from an admin who was offline.
        let again = anya.emit(g, None, give(&borya, Role::Own(role)), 7_000);
        let t = Timeline::build(g, &with(&events, &[&again]));
        assert_eq!(t.control_verdict(&again.id), Some(Ok(())));
        assert_eq!(t.rights(&borya.user.id()), Rights::OF_EVERYONE);
    }

    #[test]
    fn edit_of_an_unknown_role_is_refused() {
        let (g, mut anya, _, mut events, role) = with_role(&[]);
        let unknown = RoleId(EventId([5; 32]));
        events.push(anya.emit(g, None, Body::RoleDelete { role }, 6_000));
        for body in [
            edit(Some(unknown), &[]),
            Body::RoleDelete { role: unknown },
            edit(Some(role), &[Right::Clean]),
            Body::RoleDelete { role },
        ] {
            let event = anya.emit(g, None, body, 7_000);
            let t = Timeline::build(g, &with(&events, &[&event]));
            let verdict = t.control_verdict(&event.id);
            assert_eq!(verdict, Some(Err(Reject::UnknownRole)));
            assert_eq!(t.roles(), []);
        }
    }

    #[test]
    fn roles_go_from_the_oldest_with_their_last_card() {
        let (g, mut anya, _, mut events, first) = with_role(&[]);
        let mut second = card(&[Right::Invite]);
        second.name = "сторож".into();
        let created = anya.emit(g, None, Body::RoleCreate(second.clone()), 6_000);
        events.push(created.clone());
        events.push(anya.emit(g, None, edit(Some(first), &[Right::Clean]), 7_000));
        let t = Timeline::build(g, &events);
        let roles = [(first, card(&[Right::Clean])), (RoleId(created.id), second)];
        assert_eq!(t.roles(), roles);
    }

    /// Anya and then Borya are admins since before the role was there.
    fn two_admins() -> (GroupId, [Actor; 2], Vec<VerifiedEvent>, Role) {
        let (g, mut anya, borya, mut events) = two_member_group();
        let created = anya.emit(g, None, Body::RoleCreate(card(&[])), 4_000);
        let role = Role::Own(RoleId(created.id));
        let promoted = anya.emit(g, None, give(&borya, Role::Admin), 5_000);
        events.extend([created, promoted]);
        (g, [anya, borya], events, role)
    }

    #[test]
    fn own_role_takes_admin_away_like_demotion() {
        let (g, [mut anya, mut borya], events, role) = two_admins();
        let up = borya.emit(g, None, give(&anya, role), 6_000);
        let t = Timeline::build(g, &with(&events, &[&up]));
        assert_eq!(t.control_verdict(&up.id), Some(Err(Reject::NotSenior)));

        let down = anya.emit(g, None, give(&borya, role), 60_000);
        // Written later, but the time on it says otherwise.
        let past = Hlc { ms: 50_000, c: 0 };
        let strike = borya.emit_at(g, None, Body::RoleCreate(card(&[])), past);
        let t = Timeline::build(g, &with(&events, &[&down, &strike]));
        assert_eq!(t.control_verdict(&down.id), Some(Ok(())));
        assert_eq!(t.control_verdict(&strike.id), Some(Err(Reject::NotAdmin)));
        assert_eq!(t.members()[&borya.user.id()].role, role);
    }

    #[test]
    fn admin_takes_a_lesser_role_only_with_their_own_key() {
        let (g, [_, mut borya], events, role) = two_admins();
        let by_thief = borya.emit(g, None, give(&borya, role), 6_000);
        let by_owner = borya.declare(g, give(&borya, role), 7_000);
        let t = Timeline::build(g, &with(&events, &[&by_thief]));
        let refused = Some(Err(Reject::NeedsOwnerKey));
        assert_eq!(t.control_verdict(&by_thief.id), refused);
        assert_eq!(t.members()[&borya.user.id()].role, Role::Admin);

        let t = Timeline::build(g, &with(&events, &[&by_owner]));
        assert_eq!(t.control_verdict(&by_owner.id), Some(Ok(())));
        assert_eq!(t.members()[&borya.user.id()].role, role);
    }

    #[test]
    fn suspended_has_no_rights_and_keeps_the_role() {
        let (g, mut anya, borya, mut events, role) = with_role(&[Right::Clean]);
        let user = borya.user.id();
        events.push(anya.emit(g, None, suspend(&borya, true), 6_000));
        let t = Timeline::build(g, &events);
        assert_eq!(t.rights(&user), Rights::NONE);
        assert_eq!(t.members()[&user].role, Role::Own(role));

        events.push(anya.emit(g, None, suspend(&borya, false), 7_000));
        let t = Timeline::build(g, &events);
        assert!(t.rights(&user).has(Right::Clean));
        assert_eq!(t.rights(&UserId([9; 32])), Rights::NONE);
    }

    /// The time on an event is up to its author. So whoever takes a right away
    /// says what they have seen of this person so far.
    #[test]
    fn nobody_uses_yesterday_what_was_taken_away_today() {
        let (g, mut anya, mut borya, mut events, role) = with_role(&[Right::Clean]);
        let known = borya.emit(g, CHANNEL, clean(), 6_000);
        events.push(anya.emit(g, None, edit(Some(role), &[]), 60_000));
        events.push(anya.emit(g, None, seen(&borya), 60_000));
        let strike = borya.emit(g, CHANNEL, clean(), 50_000);
        let said = borya.emit(g, CHANNEL, message(), 50_000);
        let t = Timeline::build(g, &events);
        assert_eq!(judge(&t, &known), Verdict::Accept);
        assert_eq!(judge(&t, &strike), Verdict::Reject(Reject::NotAuthor));
        assert_eq!(judge(&t, &said), Verdict::Accept);
        assert_eq!(t.members()[&borya.user.id()].role, Role::Own(role));
    }

    #[test]
    fn only_a_senior_admin_says_what_they_have_seen() {
        let (g, [mut anya, mut borya], events, _) = two_admins();
        for (event, verdict) in [
            (anya.emit(g, None, seen(&borya), 6_000), Ok(())),
            (
                borya.emit(g, None, seen(&anya), 6_000),
                Err(Reject::NotSenior),
            ),
            (
                anya.emit(g, None, seen(&Actor::new(3, 3)), 6_001),
                Err(Reject::NotMember),
            ),
            (
                anya.emit(g, None, seen(&Actor::new(1, 1)), 6_002),
                Err(Reject::NeedsOwnerKey),
            ),
        ] {
            let t = Timeline::build(g, &with(&events, &[&event]));
            assert_eq!(t.control_verdict(&event.id), Some(verdict));
        }
    }

    #[test]
    fn change_of_rights_judges_again() {
        let (g, mut anya, borya, mut events, role) = with_role(&[Right::Clean]);
        let vasya = Actor::new(3, 3);
        let add = Body::MemberAdd {
            user: vasya.user.id(),
            via: Admission::ByAdmin,
        };
        events.push(anya.emit(g, None, add, 5_500));
        let (borya, vasya) = (borya.user.id(), vasya.user.id());
        let mut renamed = card(&[Right::Clean]);
        renamed.name = "сторож".into();
        let renamed = Body::RoleEdit {
            role: Some(role),
            card: renamed,
        };
        for (body, authors) in [
            (renamed, vec![]),
            (edit(Some(role), &[]), vec![borya]),
            (Body::RoleDelete { role }, vec![borya]),
            (edit(None, &[]), vec![borya, vasya]),
        ] {
            let before = Timeline::build(g, &events);
            let event = anya.emit(g, None, body, 6_000);
            let after = Timeline::build(g, &with(&events, &[&event]));
            let mut again = Rejudge::default();
            after.compare(&before, &mut again);
            assert_eq!(again.authors, authors.into_iter().collect());
            assert_eq!(again.events, [event.id].into());
        }
    }

    #[test]
    fn founder_is_one_only_until_they_give_it_up() {
        let (g, [mut anya, mut borya], mut events, role) = two_admins();
        let t = Timeline::build(g, &events);
        assert_eq!(t.founder(), Some(anya.user.id()));

        events.push(anya.declare(g, give(&anya, role), 6_000));
        assert_eq!(Timeline::build(g, &events).founder(), None);
        events.push(borya.emit(g, None, give(&anya, Role::Admin), 7_000));
        let t = Timeline::build(g, &events);
        assert_eq!(t.members()[&anya.user.id()].role, Role::Admin);
        assert_eq!(t.founder(), None);
    }
}
