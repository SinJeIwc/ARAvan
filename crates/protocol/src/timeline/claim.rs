//! A control event with everything about it that does not depend on the others.

use std::collections::BTreeMap;

use crate::body::{Admission, Body, BodyError, Role};
use crate::event::{EventContent, VerifiedEvent};
use crate::ids::{DeviceId, EventId, GroupId, UserId};

pub(super) struct Claim<'a> {
    pub event: &'a VerifiedEvent,
    pub body: Result<Body, BodyError>,
    /// Whether the certificate or the pass in it is real.
    pub is_signed: bool,
    /// The person has signed it with their own key: a thief cannot do that, and
    /// it does not matter what has become of the device.
    pub is_by_owner: bool,
    /// The invite with which someone comes in here, whether it counts or not.
    pub invite: Option<&'a VerifiedEvent>,
}

/// All invites, whoever has made them, with their keys.
type Invites<'a> = BTreeMap<EventId, (&'a VerifiedEvent, [u8; 32])>;

impl<'a> Claim<'a> {
    pub fn all(group: GroupId, events: Vec<&'a VerifiedEvent>) -> Vec<Claim<'a>> {
        let read = |event: &'a VerifiedEvent| (event, event.body());
        let events: Vec<_> = events.into_iter().map(read).collect();
        let made = |(event, body): &(&'a VerifiedEvent, Result<Body, BodyError>)| match body {
            Ok(Body::InviteCreate { key, .. }) => Some((event.id, (*event, *key))),
            _ => None,
        };
        let invites: Invites = events.iter().filter_map(made).collect();
        let claim = |(event, body)| Claim::new(group, event, body, &invites);
        events.into_iter().map(claim).collect()
    }

    fn new(
        group: GroupId,
        event: &'a VerifiedEvent,
        body: Result<Body, BodyError>,
        invites: &Invites<'a>,
    ) -> Claim<'a> {
        let EventContent { author, device, .. } = event.content;
        let invite = match &body {
            Ok(Body::MemberAdd {
                via: Admission::Invite(pass),
                ..
            }) => invites.get(&pass.invite),
            _ => None,
        };
        let is_ours = event.content.group == group && event.content.channel.is_none();
        let is_signed = match &body {
            Ok(Body::GroupCreate { cert, .. } | Body::DeviceAdd { cert }) => {
                (cert.group, cert.user, cert.device) == (group, author, device) && cert.verify()
            }
            Ok(Body::MemberAdd {
                user,
                via: Admission::Invite(pass),
            }) => invite.is_some_and(|(_, key)| pass.is_for(*user, device, key)),
            _ => false,
        };
        let is_by_owner = match &body {
            Ok(
                body @ (Body::DeviceRevoke { user, .. }
                | Body::MemberRemove { user, .. }
                | Body::MemberRole {
                    user,
                    role: Role::Member | Role::Own(_),
                    ..
                }),
            ) => *user == author && body.is_signed_by_owner(&event.content),
            Ok(Body::DeviceAdd { .. }) => is_signed,
            _ => false,
        };
        Claim {
            event,
            body,
            is_signed: is_signed && is_ours,
            is_by_owner: is_by_owner && is_ours,
            invite: invite.map(|(event, _)| *event),
        }
    }

    /// Nobody can take back that the group was founded. And the right to join
    /// comes from the invite, not from whoever has opened the door: otherwise
    /// any member could throw a guest out by leaving "a moment before".
    pub fn stands_alone(&self) -> bool {
        matches!(
            self.body,
            Ok(Body::GroupCreate { .. }
                | Body::MemberAdd {
                    via: Admission::Invite(_),
                    ..
                })
        )
    }

    /// The device that the person says is theirs.
    pub fn certifies(&self) -> Option<(UserId, DeviceId)> {
        let EventContent { author, device, .. } = self.event.content;
        let is_certificate = matches!(
            self.body,
            Ok(Body::GroupCreate { .. } | Body::DeviceAdd { .. })
        );
        (is_certificate && self.is_signed).then_some((author, device))
    }

    /// A revocation of a device by its owner.
    pub fn is_owner_revocation(&self) -> bool {
        matches!(
            self.body,
            Ok(Body::DeviceRevoke {
                owner_sig: Some(_),
                ..
            })
        )
    }
}
