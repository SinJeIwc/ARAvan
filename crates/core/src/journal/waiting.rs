//! Events that have to wait.

use std::collections::{BTreeMap, VecDeque};

use aravan_protocol::{DeviceId, UserId, VerifiedEvent};

/// Limits on events of devices that nobody has let in yet.
pub const MAX_WAITING: usize = 512;
pub const MAX_WAITING_PER_DEVICE: usize = 64;
pub const MAX_WAITING_BYTES: usize = 4 * 1024 * 1024;

/// Events of devices that nobody has let in yet: their admission may still be
/// on its way. Lost on restart, which is safe: we never said we have them.
#[derive(Default)]
pub(super) struct WaitingRoom {
    pub logs: BTreeMap<(UserId, DeviceId), BTreeMap<u64, VerifiedEvent>>,
    /// The logs from the oldest to the newest.
    order: VecDeque<(UserId, DeviceId)>,
    pub count: usize,
    bytes: usize,
}

impl WaitingRoom {
    pub fn add(&mut self, event: VerifiedEvent) {
        let log = (event.content.author, event.content.device);
        let events = self.logs.entry(log).or_insert_with(|| {
            self.order.push_back(log);
            BTreeMap::new()
        });
        // The first events of a log matter most: they ask to let the device in.
        if events.contains_key(&event.content.seq) {
            return;
        }
        self.count += 1;
        self.bytes += size(&event);
        events.insert(event.content.seq, event);
        if events.len() > MAX_WAITING_PER_DEVICE
            && let Some((_, last)) = events.pop_last()
        {
            self.count -= 1;
            self.bytes -= size(&last);
        }
        while (self.count > MAX_WAITING || self.bytes > MAX_WAITING_BYTES) && self.order.len() > 1 {
            let oldest = self.order[0];
            self.remove(&oldest);
        }
    }

    pub fn last_seq(&self, log: &(UserId, DeviceId)) -> Option<u64> {
        let (seq, _) = self.logs.get(log)?.last_key_value()?;
        Some(*seq)
    }

    pub fn remove(&mut self, log: &(UserId, DeviceId)) {
        for event in self.logs.remove(log).unwrap_or_default().into_values() {
            self.count -= 1;
            self.bytes -= size(&event);
        }
        self.order.retain(|other| other != log);
    }
}
fn size(event: &VerifiedEvent) -> usize {
    event.raw.content.len() + event.raw.body.as_ref().map_or(0, Vec::len)
}
