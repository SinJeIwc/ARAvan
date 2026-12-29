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

/// What the other computer has read. It has to wait until we have everything
/// that this computer has, or a late message would seem to be a new one.
#[derive(Default)]
pub(super) struct Heard(HashMap<ChannelId, OrderKey>);

impl Heard {
    pub fn add(&mut self, marks: Vec<ReadMark>) -> Result<(), SessionEnd> {
        let marks = marks.into_iter().map(|mark| (mark.channel, mark.until));
        self.0.extend(marks);
        if self.0.len() > MAX_READ_MARKS {
            return Err(SessionEnd::BadPeer("too many channels"));
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn take(&mut self) -> Vec<ReadMark> {
        let marks = self.0.drain();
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

    pub async fn is_own(&self, device: DeviceId) -> Result<bool, SessionEnd> {
        Ok(self.owner(device).await? == Some(self.identity.user()))
    }

    /// The person has read this at another computer.
    pub async fn read_elsewhere(&self, marks: Vec<ReadMark>) -> Result<(), SessionEnd> {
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
