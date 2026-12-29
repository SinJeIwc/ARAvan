//! What the computers of one person tell each other: what is read already, and
//! which of them the person is sitting at.

use std::collections::HashMap;

use aravan_protocol::{ChannelId, DeviceId, MAX_READ_MARKS, OrderKey, Own, ReadMark};

use super::SessionEnd;
use super::hub::Hub;
use crate::CoreEvent;
use crate::journal::Journal;

/// What the other computer has heard from us over this connection.
#[derive(Default)]
pub(super) struct Told {
    is_used: bool,
    read: HashMap<ChannelId, (OrderKey, i64)>,
}

/// What the other computer has said. It says it only once, but may call before
/// we have heard whose it is.
#[derive(Default)]
pub(super) struct Heard {
    is_used: Option<bool>,
    /// Has to wait until we have everything that this computer has, or a late
    /// message would seem to be a new one.
    read: HashMap<ChannelId, OrderKey>,
}

impl Heard {
    pub fn add(&mut self, own: Own) -> Result<(), SessionEnd> {
        self.is_used = Some(own.is_used);
        let marks = own.read.into_iter().map(|mark| (mark.channel, mark.until));
        self.read.extend(marks);
        if self.read.len() > MAX_READ_MARKS {
            return Err(SessionEnd::BadPeer("too many channels"));
        }
        Ok(())
    }

    fn take_read(&mut self) -> Vec<ReadMark> {
        let marks = self.read.drain();
        let marks = marks.map(|(channel, until)| ReadMark { channel, until });
        marks.collect()
    }
}

impl Hub {
    /// The person is at this computer now, or has gone away.
    pub fn set_used(&self, is_used: bool) {
        self.own.send_if_modified(|used| {
            let is_changed = *used != is_used;
            *used = is_used;
            is_changed
        });
    }

    /// Something may have changed that our other computers should know.
    pub fn tell_own(&self) {
        self.own.send_modify(|_| {});
    }

    /// Takes what can be used already. `is_even`: we have all the messages that
    /// this device has.
    pub(super) async fn learn(
        &self,
        device: DeviceId,
        session: u64,
        heard: &mut Heard,
        is_even: bool,
    ) -> Result<(), SessionEnd> {
        let may_read = is_even && !heard.read.is_empty();
        if heard.is_used.is_none() && !may_read {
            return Ok(());
        }
        let Some(owner) = self.owner(device).await? else {
            return Ok(());
        };
        if owner != self.identity.user() {
            *heard = Heard::default();
            return Ok(());
        }
        if let Some(is_used) = heard.is_used.take() {
            self.see_used(device, session, is_used);
        }
        if may_read {
            self.read_elsewhere(heard.take_read()).await?;
        }
        Ok(())
    }

    /// The person has read this at another computer.
    async fn read_elsewhere(&self, marks: Vec<ReadMark>) -> Result<(), SessionEnd> {
        let me = self.identity.user();
        let read = move |journal: &mut Journal| journal.read_elsewhere(&me, &marks);
        let changed = self.try_journal(read).await;
        if changed.map_err(|_| SessionEnd::Stopped)? {
            self.emit(CoreEvent::Read);
            // There may be a third one.
            self.tell_own();
        }
        Ok(())
    }

    /// What this device does not know yet. `None` if it is not one of ours, or
    /// if there is nothing to say.
    pub(super) async fn news_for(
        &self,
        device: DeviceId,
        told: &mut Told,
    ) -> Result<Option<Own>, SessionEnd> {
        let me = self.identity.user();
        let find = move |journal: &mut Journal| match journal.owner(&device) == Some(me) {
            true => journal.read_marks(&me).map(Some),
            false => Ok(None),
        };
        let marks = self.try_journal(find).await;
        let Some(marks) = marks.map_err(|_| SessionEnd::Stopped)? else {
            return Ok(None);
        };
        let mut read = vec![];
        for (mark, seen) in marks {
            let now = (mark.until, seen);
            if read.len() < MAX_READ_MARKS && told.read.insert(mark.channel, now) != Some(now) {
                read.push(mark);
            }
        }
        let is_used = *self.own.borrow();
        if std::mem::replace(&mut told.is_used, is_used) == is_used && read.is_empty() {
            return Ok(None);
        }
        Ok(Some(Own { is_used, read }))
    }
}
