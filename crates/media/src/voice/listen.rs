//! From the frames of one friend to an even sound. Frames come late, twice, in
//! the wrong order or not at all. `neteq` is the part of Chrome that hides
//! this: it waits no longer than the network makes it, draws what is missing
//! and speeds the voice up a little to catch up.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use neteq::api::clock::Clock;
use neteq::{AudioFrame, Config, NetEq, RtpHeader, RtpPacketInfo, SdpAudioFormat};

use super::{Frame, RATE, SILENCE, Tick};

/// Any number will do, there is only one codec.
const OPUS: u8 = 111;

/// Half a second of the shortest frames. What is older than that is not worth
/// hearing.
const MAX_WAITING: usize = 50;

pub struct Listener {
    buffer: NetEq,
    heard: AudioFrame,
    newest: u32,
    /// Which of the last 64 frames have come, the lowest bit is the newest.
    came: u64,
}

impl Listener {
    #[expect(clippy::new_without_default, reason = "it is not cheap")]
    pub fn new() -> Listener {
        let config = Config {
            sample_rate_hz: RATE as i32,
            max_packets_in_buffer: MAX_WAITING,
            enable_muted_state: true,
            ..Config::default()
        };
        let clock = Arc::new(Steady(Instant::now()));
        let mut buffer = NetEq::builder(config).clock(clock).build();
        let stereo = BTreeMap::from([("stereo".into(), "1".into())]);
        let format = SdpAudioFormat::with_parameters("opus", RATE as i32, 2, stereo);
        buffer.register_payload_type(OPUS.into(), &format);
        Listener {
            buffer,
            heard: AudioFrame::new(),
            newest: 0,
            came: 0,
        }
    }

    /// The same frame may come several times, in case it was lost.
    pub fn take(&mut self, frame: &Frame) {
        if !self.is_new(frame.number) {
            return;
        }
        let header = RtpHeader {
            payload_type: OPUS,
            // It is enough to tell apart those that are on their way.
            sequence_number: frame.number as u16,
            timestamp: frame.at,
            ..RtpHeader::default()
        };
        let info = RtpPacketInfo::new(&header, None);
        // What cannot be understood is the same as what is lost.
        let _ = self.buffer.insert_packet(&header, &frame.sound, info);
    }

    /// How much of the sound never came or came too late, from 0 to 1.
    pub fn drawn(&self) -> f32 {
        let all = self.buffer.lifetime_statistics();
        let drawn = all.concealed_samples - all.silent_concealed_samples;
        drawn as f32 / all.total_samples_received.max(1) as f32
    }

    fn is_new(&mut self, number: u32) -> bool {
        let ahead = number.wrapping_sub(self.newest);
        let behind = self.newest.wrapping_sub(number);
        let bit = if self.came == 0 || (1..=u32::MAX / 2).contains(&ahead) {
            self.newest = number;
            self.came = self.came.checked_shl(ahead).unwrap_or(0);
            1
        } else {
            // Those that are too old have no bit.
            1_u64.checked_shl(behind).unwrap_or(0)
        };
        let is_new = bit != 0 && self.came & bit == 0;
        self.came |= bit;
        is_new
    }

    /// The next tick.
    pub fn hear(&mut self) -> Tick {
        let mut tick = SILENCE;
        if self.buffer.get_audio(&mut self.heard, None).is_err() {
            return tick;
        }
        let heard = self
            .heard
            .data()
            .iter()
            .map(|sample| f32::from(*sample) / 32768.0);
        match self.heard.num_channels {
            2 => tick.iter_mut().zip(heard).for_each(|(to, from)| *to = from),
            // Before the first frame there is only one channel, of silence.
            _ => {
                let pairs = tick.as_chunks_mut::<2>().0.iter_mut();
                pairs.zip(heard).for_each(|(to, from)| to.fill(from));
            }
        }
        tick
    }
}

/// People change the time on their computers.
struct Steady(Instant);

impl Clock for Steady {
    fn current_time_us(&self) -> i64 {
        i64::try_from(self.0.elapsed().as_micros()).unwrap_or(i64::MAX)
    }
}
