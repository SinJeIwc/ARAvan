//! Whether an event of a member counts: messages, channels, files, profiles.

use crate::body::Body;
use crate::event::{EventContent, VerifiedEvent};
use crate::ids::{EventId, UserId};
use crate::rights::Right;
use crate::timeline::{Reject, Status, Timeline};

/// What the caller knows about the event an edit or a deletion points to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TargetInfo {
    pub author: UserId,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Accept,
    /// From a newer version: store and pass on, but do not show.
    AcceptHidden,
    /// Ask again once this event has arrived.
    NeedTarget(EventId),
    Reject(Reject),
}

impl Timeline {
    /// Judges an event by the state of the group at its place. A control
    /// event must be among those the timeline was built from.
    pub fn verdict(&self, event: &VerifiedEvent, target: Option<&TargetInfo>) -> Verdict {
        match self.control_verdict(&event.id) {
            Some(Ok(())) => Verdict::Accept,
            Some(Err(reason)) => Verdict::Reject(reason),
            None => self
                .content_verdict(event, target)
                .unwrap_or_else(Verdict::Reject),
        }
    }

    fn content_verdict(
        &self,
        event: &VerifiedEvent,
        target: Option<&TargetInfo>,
    ) -> Result<Verdict, Reject> {
        let EventContent {
            group,
            author,
            channel,
            ..
        } = &event.content;
        if *group != self.group() {
            return Err(Reject::WrongGroup);
        }
        let place = self.place(event);
        match self.status_at(author, &place) {
            Status::Active(_) => {}
            Status::Suspended(_) => return Err(Reject::Suspended),
            Status::NotMember => return Err(Reject::NotMember),
        }
        if !self.is_from_good_device(&event.content, &place) {
            return Err(Reject::BadDevice);
        }
        let body = event.body().map_err(|_| Reject::BadBody)?;

        // The body may be gone, and then only the kind tells.
        let renames_group = event.content.kind == "group.rename";
        let needs_channel = match &body {
            Body::Unknown => return Ok(Verdict::AcceptHidden),
            // The timeline was built without it, so nobody has judged it.
            body if body.is_control() => return Err(Reject::NoGroup),
            _ if renames_group => false,
            Body::ChannelCreate { .. }
            | Body::ProfileUpdate { .. }
            | Body::ProfileLook(_)
            | Body::ProfileDevice { .. }
            | Body::FileBlock { .. } => false,
            _ => true,
        };
        match (needs_channel, channel) {
            (true, None) => return Err(Reject::NoChannel),
            (false, Some(_)) => return Err(Reject::ChannelNotAllowed),
            _ => {}
        }

        let may = |right| self.rights_at(author, &place).has(right);
        let needed = match &body {
            _ if renames_group => Some(Right::NameGroup),
            Body::ChannelCreate { .. } | Body::ChannelRename { .. } | Body::ChannelLook(_) => {
                Some(Right::MakePlaces)
            }
            Body::ChannelDelete => Some(Right::DropPlaces),
            Body::FileBlock { .. } => Some(Right::BlockFiles),
            Body::StoryCreate(_) => Some(Right::MakeStories),
            _ => None,
        };
        if needed.is_some_and(|right| !may(right)) {
            return Err(Reject::NotAllowed);
        }
        // The text of an edit may be gone. Whom it is about is still known.
        let about_target = |for_others: Option<Right>| match (event.content.target, target) {
            (Some(id), None) => Ok(Verdict::NeedTarget(id)),
            (Some(_), Some(target)) if target.author == *author => Ok(Verdict::Accept),
            (Some(_), Some(_)) if for_others.is_some_and(may) => Ok(Verdict::Accept),
            (Some(_), Some(_)) => Err(Reject::NotAuthor),
            (None, _) => Ok(Verdict::Accept),
        };
        match body {
            Body::Erased if event.content.kind == "story.cover" => {
                about_target(Some(Right::MakeStories))
            }
            // Anybody may pin, so the message it is about need not be here.
            Body::Erased if is_about_pinning(&event.content.kind) => Ok(Verdict::Accept),
            Body::MessageEdit { .. } | Body::Erased => about_target(None),
            Body::MessageDelete { .. } | Body::PhotoDelete { .. } => {
                about_target(Some(Right::Clean))
            }
            Body::StoryEdit { .. }
            | Body::StoryCover { .. }
            | Body::StoryDelete { .. }
            | Body::PhotoEdit { .. } => about_target(Some(Right::MakeStories)),
            _ => Ok(Verdict::Accept),
        }
    }
}

/// Holding a message at the top of a channel or letting it go.
fn is_about_pinning(kind: &str) -> bool {
    matches!(kind, "message.pin" | "message.unpin")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{Actor, sample_bodies, two_member_group};
    use crate::*;

    const CHANNEL: Option<ChannelId> = Some(ChannelId(EventId([7; 32])));
    const TARGET: EventId = EventId([8; 32]);

    fn message() -> Body {
        Body::MessageCreate {
            text: "привет".into(),
            reply_to: None,
            mentions: vec![],
            attachments: vec![],
        }
    }

    fn edit() -> Body {
        Body::MessageEdit {
            target: TARGET,
            text: "пока".into(),
        }
    }

    fn delete() -> Body {
        Body::MessageDelete { target: TARGET }
    }

    fn photo() -> Body {
        let photo = sample_bodies().into_iter();
        let mut photo = photo.filter(|body| matches!(body, Body::PhotoAdd { .. }));
        photo.next().expect("a photo among the samples")
    }

    fn cover() -> Body {
        Body::StoryCover {
            target: TARGET,
            cover: None,
        }
    }

    /// Everything that changes what is in the album already.
    fn album_changes() -> [Body; 5] {
        [
            Body::StoryEdit {
                target: TARGET,
                card: StoryCard::default(),
            },
            Body::StoryDelete { target: TARGET },
            Body::PhotoEdit {
                target: TARGET,
                story: None,
                taken: Taken::Unknown,
            },
            Body::PhotoDelete { target: TARGET },
            cover(),
        ]
    }

    fn profile() -> Body {
        Body::ProfileUpdate {
            name: "Боря".into(),
            avatar: None,
        }
    }

    /// Pinning is about the room and not about the message, so whoever wrote it
    /// has nothing to say about it.
    #[test]
    fn anybody_pins_and_unpins_any_message() {
        let (g, mut anya, mut borya, events) = two_member_group();
        let t = Timeline::build(g, &events);
        let pins = [
            Body::MessagePin { target: TARGET },
            Body::MessageUnpin { target: TARGET },
        ];
        for body in pins {
            for actor in [&mut anya, &mut borya] {
                let ev = actor.emit(g, CHANNEL, body.clone(), 4_000);
                let verdict = t.verdict(&ev, None);
                assert_eq!(verdict, Verdict::Accept, "{}", ev.content.kind);
            }
            // A friend with 4.1 passes it on without its body.
            let whole = borya.emit(g, CHANNEL, body, 4_000);
            let raw = SignedEvent {
                body: None,
                ..whole.raw.clone()
            };
            let erased = raw.verify().unwrap();
            assert_eq!(t.verdict(&erased, None), Verdict::Accept);
        }
    }

    fn called(name: &str) -> Body {
        Body::GroupRename { name: name.into() }
    }

    /// One valid content event of every kind, with the channel it needs.
    fn content_events() -> Vec<(Option<ChannelId>, Body)> {
        let (hash, emoji) = (BlobHash([4; 32]), String::from("🔥"));
        let reaction = emoji.clone();
        let mut album = vec![Body::StoryCreate(StoryCard::default()), photo()];
        album.extend(album_changes());
        let album = album.into_iter().map(|body| (CHANNEL, body));
        let others = vec![
            (CHANNEL, message()),
            (CHANNEL, edit()),
            (CHANNEL, delete()),
            (
                CHANNEL,
                Body::ReactionAdd {
                    target: TARGET,
                    emoji,
                },
            ),
            (
                CHANNEL,
                Body::ReactionRemove {
                    target: TARGET,
                    emoji: reaction,
                },
            ),
            (CHANNEL, Body::MessagePin { target: TARGET }),
            (CHANNEL, Body::MessageUnpin { target: TARGET }),
            (
                CHANNEL,
                Body::ChannelRename {
                    name: "кино".into(),
                },
            ),
            (CHANNEL, Body::ChannelDelete),
            (
                None,
                Body::ChannelCreate {
                    name: "игры".into(),
                    kind: ChannelKind::Text,
                },
            ),
            (None, profile()),
            (None, called("Поход")),
            (None, Body::FileBlock { hash }),
            (None, Body::ProfileLook(Look::default())),
            (CHANNEL, Body::ChannelLook(ChannelLook::default())),
            (
                None,
                Body::ProfileDevice {
                    name: "Windows".into(),
                },
            ),
        ];
        others.into_iter().chain(album).collect()
    }

    fn by(author: &Actor) -> TargetInfo {
        TargetInfo {
            author: author.user.id(),
        }
    }

    #[test]
    fn member_message_is_accepted() {
        let (g, _, mut borya, events) = two_member_group();
        let ev = borya.emit(g, CHANNEL, message(), 4_000);
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&ev, None), Verdict::Accept);
    }

    #[test]
    fn admin_may_send_every_kind() {
        let (g, mut anya, _, events) = two_member_group();
        let t = Timeline::build(g, &events);
        for (channel, body) in content_events() {
            let ev = anya.emit(g, channel, body, 4_000);
            let verdict = t.verdict(&ev, Some(&by(&anya)));
            assert_eq!(verdict, Verdict::Accept, "{}", ev.content.kind);
        }
    }

    /// The look of a channel goes with its name.
    #[test]
    fn channel_is_changed_by_those_who_may_make_channels() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let card = |rights| Body::RoleEdit {
            role: None,
            card: RoleCard {
                rights: Rights::of(rights),
                ..RoleCard::default()
            },
        };
        events.push(anya.emit(g, None, card(&[Right::DropPlaces]), 4_000));
        let before = borya.emit(g, CHANNEL, Body::ChannelLook(ChannelLook::default()), 5_000);
        events.push(anya.emit(g, None, card(&[Right::MakePlaces]), 6_000));
        let after = borya.emit(g, CHANNEL, Body::ChannelLook(ChannelLook::default()), 7_000);
        let t = Timeline::build(g, &events);
        let rejected = Verdict::Reject(Reject::NotAllowed);
        assert_eq!(t.verdict(&before, None), rejected);
        assert_eq!(t.verdict(&after, None), Verdict::Accept);
    }

    /// Nobody could do that before, so it has to be allowed first.
    #[test]
    fn group_is_renamed_by_those_who_may() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let early = borya.emit(g, None, called("Поход"), 4_000);
        let by_admin = anya.emit(g, None, called("Поход"), 4_000);
        let card = RoleCard {
            rights: Rights::of(&[Right::NameGroup]),
            ..RoleCard::default()
        };
        events.push(anya.emit(g, None, Body::RoleEdit { role: None, card }, 5_000));
        let late = borya.emit(g, None, called("Поход"), 6_000);
        let elsewhere = borya.emit(g, CHANNEL, called("Поход"), 6_000);
        let t = Timeline::build(g, &events);
        let not_allowed = Verdict::Reject(Reject::NotAllowed);
        assert_eq!(t.verdict(&early, None), not_allowed);
        assert_eq!(t.verdict(&by_admin, None), Verdict::Accept);
        assert_eq!(t.verdict(&late, None), Verdict::Accept);
        let in_channel = Verdict::Reject(Reject::ChannelNotAllowed);
        assert_eq!(t.verdict(&elsewhere, None), in_channel);
    }

    /// A friend with 4.0 may pass it on without its body.
    #[test]
    fn new_name_of_the_group_is_judged_without_its_body_too() {
        let (g, mut anya, mut borya, events) = two_member_group();
        let t = Timeline::build(g, &events);
        let without = |actor: &mut Actor| {
            let whole = actor.emit(g, None, called("Поход"), 4_000);
            let mut raw = whole.raw.clone();
            raw.body = None;
            t.verdict(&raw.verify().unwrap(), None)
        };
        assert_eq!(without(&mut anya), Verdict::Accept);
        assert_eq!(without(&mut borya), Verdict::Reject(Reject::NotAllowed));
    }

    #[test]
    fn message_after_removal_is_rejected_but_earlier_kept() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let before = borya.emit(g, CHANNEL, message(), 4_000);
        let user = borya.user.id();
        let seen = borya.seen();
        events.push(anya.emit(
            g,
            None,
            Body::MemberRemove {
                user,
                seen,
                owner_sig: None,
            },
            5_000,
        ));
        let after = borya.emit(g, CHANNEL, message(), 6_000);
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&before, None), Verdict::Accept);
        let rejected = Verdict::Reject(Reject::NotMember);
        assert_eq!(t.verdict(&after, None), rejected);
    }

    /// Time says that it was written before, but the admin had not seen it: the
    /// removed person may have made it up later.
    #[test]
    fn what_the_admin_had_not_seen_comes_after_the_decision() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let user = borya.user.id();
        let known = borya.emit(g, CHANNEL, message(), 4_000);
        let seen = borya.seen();
        events.push(anya.emit(
            g,
            None,
            Body::MemberRemove {
                user,
                seen,
                owner_sig: None,
            },
            60_000,
        ));
        let late = borya.emit(g, CHANNEL, message(), 4_001);
        let back = Body::MemberAdd {
            user,
            via: Admission::ByAdmin,
        };
        events.push(anya.emit(g, None, back, 100_000));
        let again = borya.emit(g, CHANNEL, message(), 101_000);
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&known, None), Verdict::Accept);
        assert_eq!(t.verdict(&late, None), Verdict::Reject(Reject::NotMember));
        assert_eq!(t.verdict(&again, None), Verdict::Accept);
    }

    #[test]
    fn unseen_events_of_a_demoted_admin_are_those_of_a_member() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let user = borya.user.id();
        let role = |role, seen| Body::MemberRole {
            user,
            role,
            seen,
            owner_sig: None,
        };
        events.push(anya.emit(g, None, role(Role::Admin, Seen::default()), 4_000));
        let known = borya.emit(g, CHANNEL, Body::ChannelDelete, 5_000);
        events.push(anya.emit(g, None, role(Role::Member, borya.seen()), 60_000));
        let late = borya.emit(g, CHANNEL, Body::ChannelDelete, 5_001);
        let said = borya.emit(g, CHANNEL, message(), 5_002);
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&known, None), Verdict::Accept);
        assert_eq!(t.verdict(&late, None), Verdict::Reject(Reject::NotAllowed));
        assert_eq!(t.verdict(&said, None), Verdict::Accept);
    }

    #[test]
    fn suspended_member_message_is_rejected() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let body = Body::MemberSuspend {
            user: borya.user.id(),
            suspended: true,
            seen: borya.seen(),
        };
        events.push(anya.emit(g, None, body, 4_000));
        let ev = borya.emit(g, CHANNEL, message(), 5_000);
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&ev, None), Verdict::Reject(Reject::Suspended));
    }

    #[test]
    fn edit_only_by_author() {
        let (g, mut anya, mut borya, events) = two_member_group();
        let t = Timeline::build(g, &events);
        let by_borya = borya.emit(g, CHANNEL, edit(), 4_000);
        let by_admin = anya.emit(g, CHANNEL, edit(), 4_000);
        let rejected = Verdict::Reject(Reject::NotAuthor);
        assert_eq!(t.verdict(&by_borya, Some(&by(&borya))), Verdict::Accept);
        assert_eq!(t.verdict(&by_borya, Some(&by(&anya))), rejected);
        assert_eq!(t.verdict(&by_admin, Some(&by(&borya))), rejected);
    }

    #[test]
    fn delete_by_author_or_admin() {
        let (g, mut anya, mut borya, events) = two_member_group();
        let t = Timeline::build(g, &events);
        let by_borya = borya.emit(g, CHANNEL, delete(), 4_000);
        let by_admin = anya.emit(g, CHANNEL, delete(), 4_000);
        let rejected = Verdict::Reject(Reject::NotAuthor);
        assert_eq!(t.verdict(&by_admin, Some(&by(&borya))), Verdict::Accept);
        assert_eq!(t.verdict(&by_borya, Some(&by(&borya))), Verdict::Accept);
        assert_eq!(t.verdict(&by_borya, Some(&by(&anya))), rejected);
    }

    /// Anybody may add a photo and tidy up their own. Whoever makes events may
    /// tidy up after the others, and only a cleaner throws their photos away.
    #[test]
    fn stories_are_judged_by_rights() {
        let accept = Verdict::Accept;
        let foreign = Verdict::Reject(Reject::NotAuthor);
        for (rights, makes, own, others) in [
            (
                vec![],
                Verdict::Reject(Reject::NotAllowed),
                accept,
                [foreign; 5],
            ),
            (
                vec![Right::MakeStories],
                accept,
                accept,
                [accept, accept, accept, foreign, accept],
            ),
            (
                vec![Right::Clean],
                Verdict::Reject(Reject::NotAllowed),
                accept,
                [foreign, foreign, foreign, accept, foreign],
            ),
        ] {
            let (g, mut anya, mut borya, mut events) = two_member_group();
            let card = RoleCard {
                rights: Rights::of(&rights),
                ..RoleCard::default()
            };
            events.push(anya.emit(g, None, Body::RoleEdit { role: None, card }, 4_000));
            let t = Timeline::build(g, &events);
            let mut judge = |body, author: Option<TargetInfo>| {
                let event = borya.emit(g, CHANNEL, body, 5_000);
                t.verdict(&event, author.as_ref())
            };
            let me = TargetInfo {
                author: UserKey::from_seed([2; 32]).id(),
            };
            assert_eq!(judge(photo(), None), accept, "{rights:?}");
            let story = Body::StoryCreate(StoryCard::default());
            assert_eq!(judge(story, None), makes, "{rights:?}");
            for (body, others) in album_changes().into_iter().zip(others) {
                let kind = format!("{body:?} with {rights:?}");
                assert_eq!(judge(body.clone(), Some(me)), own, "{kind}");
                assert_eq!(judge(body.clone(), Some(by(&anya))), others, "{kind}");
                assert_eq!(judge(body, None), Verdict::NeedTarget(TARGET), "{kind}");
            }
        }
    }

    #[test]
    fn edit_with_unknown_target_waits() {
        let (g, _, mut borya, events) = two_member_group();
        let t = Timeline::build(g, &events);
        for body in [edit(), delete()] {
            let ev = borya.emit(g, CHANNEL, body, 4_000);
            assert_eq!(t.verdict(&ev, None), Verdict::NeedTarget(TARGET));
        }
    }

    #[test]
    fn channel_delete_and_file_block_are_not_for_everyone() {
        let (g, _, mut borya, events) = two_member_group();
        let t = Timeline::build(g, &events);
        let hash = BlobHash([4; 32]);
        for (channel, body) in [
            (CHANNEL, Body::ChannelDelete),
            (None, Body::FileBlock { hash }),
        ] {
            let ev = borya.emit(g, channel, body, 4_000);
            assert_eq!(t.verdict(&ev, None), Verdict::Reject(Reject::NotAllowed));
        }
    }

    #[test]
    fn admin_rights_are_those_at_the_moment_of_the_event() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let early = borya.emit(g, CHANNEL, Body::ChannelDelete, 4_000);
        let body = Body::MemberRole {
            user: borya.user.id(),
            role: Role::Admin,
            seen: Seen::default(),
            owner_sig: None,
        };
        events.push(anya.emit(g, None, body, 5_000));
        let late = borya.emit(g, CHANNEL, Body::ChannelDelete, 6_000);
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&early, None), Verdict::Reject(Reject::NotAllowed));
        assert_eq!(t.verdict(&late, None), Verdict::Accept);
    }

    #[test]
    fn unknown_kind_from_member_is_hidden_not_rejected() {
        let (g, _, mut borya, events) = two_member_group();
        let t = Timeline::build(g, &events);
        let poll = |actor: &mut Actor| {
            let event = actor.emit(g, None, profile(), 4_000);
            actor.alter(&event, |content, _| content.kind = "poll.create".into())
        };
        let hidden = t.verdict(&poll(&mut borya), None);
        assert_eq!(hidden, Verdict::AcceptHidden);
        let outsider = t.verdict(&poll(&mut Actor::new(3, 3)), None);
        assert_eq!(outsider, Verdict::Reject(Reject::NotMember));
    }

    #[test]
    fn control_event_of_a_newer_schema_is_hidden() {
        let (g, _, mut borya, mut events) = two_member_group();
        let user = borya.user.id();
        let leave = borya.declare(
            g,
            Body::MemberRemove {
                user,
                seen: borya.seen(),
                owner_sig: None,
            },
            4_000,
        );
        let newer = borya.alter(&leave, |content, _| content.v += 1);
        events.push(newer.clone());
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&newer, None), Verdict::AcceptHidden);
        assert_eq!(t.members().len(), 2);
    }

    #[test]
    fn undecodable_body_is_rejected() {
        let (g, _, mut borya, events) = two_member_group();
        let event = borya.emit(g, None, profile(), 4_000);
        let broken = borya.alter(&event, |_, body| body.truncate(3));
        let t = Timeline::build(g, &events);
        let verdict = t.verdict(&broken, None);
        assert_eq!(verdict, Verdict::Reject(Reject::BadBody));
    }

    /// Whoever has erased a text has to come to the same conclusion as those
    /// who have not.
    #[test]
    fn erased_event_is_judged_like_the_whole_one() {
        let (g, mut anya, mut borya, events) = two_member_group();
        let t = Timeline::build(g, &events);
        let mut vasya = Actor::new(3, 3);
        let (said, edited) = (message(), edit());
        let all = [
            borya.emit(g, CHANNEL, said.clone(), 4_000),
            borya.emit(g, None, said.clone(), 4_000),
            borya.emit(g, CHANNEL, edited.clone(), 4_000),
            borya.emit(g, CHANNEL, photo(), 4_000),
            borya.emit(g, None, photo(), 4_000),
            borya.emit(g, CHANNEL, cover(), 4_000),
            anya.emit(g, CHANNEL, edited, 4_000),
            // Admins may choose a cover for others.
            anya.emit(g, CHANNEL, cover(), 4_000),
            vasya.emit(g, CHANNEL, said, 4_000),
        ];
        // Those who have erased it do not know that it made no sense.
        let by_borya = all[..6].iter();
        let broken = by_borya.map(|event| borya.alter(event, |_, body| body.truncate(18)));
        let broken: Vec<_> = broken.collect();
        let mut verdicts = vec![];
        for event in all.into_iter().chain(broken) {
            let raw = SignedEvent {
                body: None,
                ..event.raw.clone()
            };
            let erased = raw.verify().unwrap();
            for target in [None, Some(&by(&borya))] {
                let verdict = t.verdict(&event, target);
                assert_eq!(t.verdict(&erased, target), verdict);
                verdicts.push(verdict);
            }
        }
        assert!(verdicts.contains(&Verdict::Accept));
        assert!(verdicts.contains(&Verdict::NeedTarget(TARGET)));
        assert!(verdicts.contains(&Verdict::Reject(Reject::NotAuthor)));
    }

    #[test]
    fn event_from_revoked_device_after_last_seq_is_rejected() {
        let (g, mut anya, mut borya, mut events) = two_member_group();
        let kept = borya.emit(g, CHANNEL, message(), 4_000);
        // Written before the revocation, but with a number past the cut.
        let cut = borya.emit(g, CHANNEL, message(), 4_500);
        let body = Body::DeviceRevoke {
            user: borya.user.id(),
            device: borya.device.id(),
            last_valid_seq: kept.content.seq,
            owner_sig: None,
        };
        events.push(anya.emit(g, None, body, 5_000));
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&kept, None), Verdict::Accept);
        assert_eq!(t.verdict(&cut, None), Verdict::Reject(Reject::BadDevice));
    }

    #[test]
    fn event_for_other_group_is_rejected() {
        let (g, _, mut borya, events) = two_member_group();
        let ev = borya.emit(GroupId([0; 32]), CHANNEL, message(), 4_000);
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&ev, None), Verdict::Reject(Reject::WrongGroup));
    }

    #[test]
    fn channel_rules_are_enforced() {
        let (g, mut anya, _, events) = two_member_group();
        let t = Timeline::build(g, &events);
        for (channel, body) in content_events() {
            let (wrong, reason) = match channel {
                Some(_) => (None, Reject::NoChannel),
                None => (CHANNEL, Reject::ChannelNotAllowed),
            };
            let ev = anya.emit(g, wrong, body, 4_000);
            let verdict = t.verdict(&ev, Some(&by(&anya)));
            assert_eq!(verdict, Verdict::Reject(reason), "{}", ev.content.kind);
        }
    }

    #[test]
    fn control_event_outside_the_timeline_is_not_accepted() {
        let (g, mut anya, borya, events) = two_member_group();
        let user = borya.user.id();
        let missing = anya.emit(
            g,
            None,
            Body::MemberRemove {
                user,
                seen: Seen::default(),
                owner_sig: None,
            },
            4_000,
        );
        let t = Timeline::build(g, &events);
        let verdict = t.verdict(&missing, None);
        assert_eq!(verdict, Verdict::Reject(Reject::NoGroup));
    }

    #[test]
    fn control_events_get_the_verdict_of_the_timeline() {
        let (g, _, mut borya, mut events) = two_member_group();
        let user = UserId([3; 32]);
        let via = Admission::ByAdmin;
        let bad = borya.emit(g, None, Body::MemberAdd { user, via }, 4_000);
        events.push(bad.clone());
        let t = Timeline::build(g, &events);
        assert_eq!(t.verdict(&events[1], None), Verdict::Accept);
        assert_eq!(t.verdict(&bad, None), Verdict::Reject(Reject::NotAdmin));
    }
}
