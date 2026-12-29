//! A group of two friends for the checks of what a person sees.

use aravan_protocol::testkit::{Actor, two_member_group};
use aravan_protocol::{Body, ChannelId, DeviceId, EventId, GroupId, VerifiedEvent};

use crate::journal::Journal;
use crate::store::Store;

pub const NOW: u64 = 1_000_000;
pub const CHANNEL: ChannelId = ChannelId(EventId([7; 32]));

pub fn message(text: &str) -> Body {
    Body::MessageCreate {
        text: text.into(),
        reply_to: None,
        mentions: vec![],
        attachments: vec![],
    }
}

pub struct Chat {
    pub group: GroupId,
    pub anya: Actor,
    pub borya: Actor,
    pub journal: Journal,
    pub now: u64,
}

impl Chat {
    pub fn new() -> Chat {
        let (group, anya, borya, events) = two_member_group();
        let store = Store::open_in_memory().unwrap();
        let journal = Journal::empty(store, group, DeviceId([0xEE; 32])).unwrap();
        let mut chat = Chat {
            group,
            anya,
            borya,
            journal,
            now: 10_000,
        };
        chat.give(&events);
        chat
    }

    pub fn give(&mut self, events: &[VerifiedEvent]) {
        let raws = events.iter().map(|e| e.raw.clone()).collect();
        self.journal.receive(raws, NOW).unwrap();
    }

    pub fn emit(&mut self, by_anya: bool, channel: Option<ChannelId>, body: Body) -> EventId {
        self.now += 10;
        let actor = if by_anya {
            &mut self.anya
        } else {
            &mut self.borya
        };
        let event = actor.emit(self.group, channel, body, self.now);
        self.give(std::slice::from_ref(&event));
        event.id
    }

    /// Everything that has happened, in its order.
    pub fn all(&self) -> Vec<VerifiedEvent> {
        let mut all = vec![];
        let each = |event, _| all.push(event);
        self.journal.store().for_each(each).unwrap();
        all
    }

    pub fn say(&mut self, by_anya: bool, text: &str) -> EventId {
        self.emit(by_anya, Some(CHANNEL), message(text))
    }

    pub fn texts(&self) -> Vec<Option<String>> {
        let messages = self.journal.messages(&CHANNEL, None, 100).unwrap();
        messages.into_iter().map(|m| m.text).collect()
    }
}
