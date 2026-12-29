//! The exact bytes of everything that is stored or sent.
//!
//! If this test fails, the change makes existing histories unreadable or splits
//! the group between versions. It needs a new major protocol version, see
//! docs/protocol. Only then update `wire_format.txt`.

use aravan_protocol::testkit::{Actor, sample_bodies};
use aravan_protocol::*;
use data_encoding::HEXLOWER;

fn lines() -> Vec<String> {
    let mut lines = vec![];
    let mut add = |name: &str, bytes: &[u8]| {
        let line = format!("{name} {}", HEXLOWER.encode(bytes));
        lines.push(line.trim_end().to_string());
    };
    let user = UserKey::from_seed([1; 32]);
    let key = DeviceKey::from_seed([2; 32]);
    let device = key.id();
    let hlc = Hlc { ms: 300, c: 2 };
    let group = GroupId::derive(user.id(), device, hlc, [7; 16]);
    add("group", &group.0);

    for body in sample_bodies() {
        let sealed = body.seal([8; SALT_BYTES]).unwrap();
        add(sealed.kind, &sealed.bytes);
    }
    let own_role = Body::MemberRole {
        user: user.id(),
        role: Role::Own(RoleId(EventId([3; 32]))),
        seen: Seen::default(),
        owner_sig: None,
    };
    add("role.own", &own_role.seal([8; SALT_BYTES]).unwrap().bytes);
    let undated = Body::PhotoEdit {
        target: EventId([3; 32]),
        story: Some(EventId([4; 32])),
        taken: Taken::Unknown,
    };
    add(
        "photo.undated",
        &undated.seal([8; SALT_BYTES]).unwrap().bytes,
    );
    let album = Body::ChannelCreate {
        name: String::new(),
        kind: ChannelKind::Stories,
    };
    add(
        "channel.stories",
        &album.seal([8; SALT_BYTES]).unwrap().bytes,
    );

    let mut actor = Actor::new(1, 2);
    actor.head = Some(Head {
        seq: 199,
        id: EventId([3; 32]),
        hlc: Hlc { ms: 299, c: 1 },
    });
    let channel = Some(ChannelId(EventId([4; 32])));
    let event = actor.emit_at(group, channel, Body::ChannelDelete, hlc);
    add("event", &event.raw.to_bytes());
    add("event.id", &event.id.0);
    let target = EventId([5; 32]);
    let text = "пока".into();
    let mut edit = actor.emit_at(group, channel, Body::MessageEdit { target, text }, hlc);
    add("event.edit", &edit.raw.to_bytes());
    edit.raw.body = None;
    add("event.erased", &edit.raw.to_bytes());

    let leave = Body::MemberRemove {
        user: user.id(),
        seen: Seen::default(),
        owner_sig: None,
    };
    let signed = leave.sign_by_owner(&user, group, device, hlc);
    add("owner", &signed.seal([8; SALT_BYTES]).unwrap().bytes);
    let ticket = Ticket::new(group, event.id, [5; 32], vec![device]).unwrap();

    let mut vector = VersionVector::default();
    let first = Actor::new(1, 2).emit_at(group, None, Body::ChannelDelete, hlc);
    assert_eq!(vector.advance(&first), Advance::Applied);
    let range = SeqRange {
        author: user.id(),
        device,
        from: 4,
        to: 300,
    };
    let version = ProtocolVersion { major: 3, minor: 0 };
    let seat = Seat {
        channel: ChannelId(event.id),
        take: 5,
        muted: true,
        deaf: false,
        screen: Some(Screen {
            take: 300,
            sound: true,
        }),
        since_ms: 1_800_000_000_000,
    };
    let read = ReadMark {
        channel: ChannelId(event.id),
        until: (hlc, event.id),
    };
    let own = Own {
        is_used: true,
        read: vec![read],
    };
    let presence = Presence {
        typing: None,
        room: Some(seat),
    };
    for (name, msg) in [
        (
            "sync.hello",
            SyncMsg::Hello {
                version,
                group,
                app: "0.1.0".into(),
                now_ms: 1_800_000_000_000,
            },
        ),
        ("sync.incompatible", SyncMsg::Incompatible { version }),
        (
            "sync.have",
            SyncMsg::Have {
                known: vector,
                is_last: true,
            },
        ),
        ("sync.want", SyncMsg::Want(vec![range])),
        ("sync.events", SyncMsg::Events(vec![event.raw])),
        ("sync.presence", SyncMsg::Presence(presence)),
        ("sync.own", SyncMsg::Own(own)),
    ] {
        add(name, &msg.encode().unwrap());
    }
    let mut hasher = PieceHasher::default();
    hasher.update(&vec![6; PIECE_BYTES + 1]);
    let pieces = hasher.finish();
    let (file, number) = (pieces.file(), 300);
    let (take, codecs) = (300, Codecs::H264 | Codecs::VP8);
    for (name, ask) in [
        ("ask.picture", Ask::Picture(file)),
        ("ask.stock", Ask::Stock(file)),
        ("ask.hashes", Ask::Hashes(file)),
        ("ask.piece", Ask::Piece { file, number }),
        (
            "ask.screen",
            Ask::Screen {
                take,
                codecs,
                fps: 144,
            },
        ),
        ("ask.keeps", Ask::Keeps(file)),
    ] {
        add(name, &ask.encode());
    }
    add("stock", &Stock::new(300, [0, 1, 5]).encode());
    add("hashes", &pieces.to_bytes());
    let frame = |number, sound| VoiceFrame {
        number,
        at: number * 960,
        sound,
    };
    let frames = vec![frame(300, vec![0xf8, 1, 2]), frame(299, vec![0xf8])];
    add("voice", &Voice { take: 5, frames }.encode());
    let shot = Shot {
        codec: Codecs::H264,
        is_whole: true,
        at: 300,
        video: vec![0, 0, 0, 1, 0x67],
    };
    add("shot", &shot.encode());
    add("viewing.seen", &Viewing::Seen(300).encode());
    add("viewing.broken", &Viewing::Broken.encode());
    let cert = user.certify(group, device);
    let (version, now_ms) = (ProtocolVersion { major: 3, minor: 0 }, 1_800_000_000_000);
    let invited = JoinRequest::Invite {
        version,
        now_ms,
        pass: ticket.pass(user.id(), device),
        cert: cert.clone(),
    };
    let known = JoinRequest::Device {
        version,
        now_ms,
        cert,
    };
    let refused = JoinReply::Refused {
        reason: JoinRefusal::InviteRevoked,
        version,
        now_ms,
    };
    let link = DeviceLink {
        group,
        peers: vec![device],
    };
    let mut join = vec![];
    for (name, bytes) in [
        ("join.invite", invited.encode()),
        ("join.device", known.encode()),
        ("join.welcome", JoinReply::Welcome { now_ms }.encode()),
        ("join.refused", refused.encode()),
    ] {
        join.push(format!("{name} {}", HEXLOWER.encode(&bytes)));
    }
    lines.push(ticket.to_link());
    lines.extend(join);
    lines.push(link.to_link());
    lines
}

#[test]
fn bytes_have_not_changed() {
    let expected: Vec<&str> = include_str!("wire_format.txt").lines().collect();
    let actual = lines();
    for (actual, expected) in actual.iter().zip(&expected) {
        assert_eq!(actual, expected);
    }
    assert_eq!(actual.len(), expected.len(), "{actual:#?}");
}
