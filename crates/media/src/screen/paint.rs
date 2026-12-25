//! Compresses the pictures for one viewer.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kessel_video::{
    CodecConfig, ContentHint, EncodeOptions, EncoderConfig, H264Level, H264Profile, Implementation,
    Rates, VideoEncoder, VideoError,
};

use super::beat::Beat;
use super::format::{Format, Formats};
use super::pace::Pace;
use super::{Codec, Picture, Plan, Rate, ScreenError, Screens, Shot};

/// The processor of an ordinary laptop can do no more with this codec.
const VP8_LINES: u32 = 720;

/// Another size means a new beginning for the codec, which the viewer notices.
const SIZE_STAYS: Duration = Duration::from_secs(3);

const BUSY: Duration = Duration::from_millis(5);

pub struct Painter {
    encoder: Box<dyn VideoEncoder>,
    codec: Codec,
    plan: Plan,
    /// The size of the pictures that we get.
    size: (u32, u32),
    formats: Formats,
    resized: Instant,
    pace: Pace,
    /// Those that the encoder knows.
    rates: Rates,
    start: Instant,
    /// Time of the last picture for the encoder, in microseconds. It has to
    /// grow.
    clock: u64,
    /// The last one that was compressed.
    last: Option<Picture>,
    beat: Beat,
    waiting: Option<Picture>,
    /// The encoder has not taken the last one.
    busy_until: Instant,
}

/// How the picture goes to the viewer now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Painted {
    pub codec: Codec,
    /// The graphics card does the work.
    pub is_hardware: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub rate: Rate,
}

impl Painter {
    /// `codecs` are those that the viewer has, and `size` is that of the
    /// pictures. `wake` is called when [`Painter::next_shot`] has something new.
    pub fn new(
        screens: &Screens,
        codecs: &[Codec],
        plan: Plan,
        first: &Picture,
        now: Instant,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Painter, ScreenError> {
        let wake: kessel_video::Wake = Arc::new(wake);
        let size = (first.width(), first.height());
        let mut result = Err(ScreenError::Missing);
        for codec in [Codec::H264, Codec::Vp8] {
            if !codecs.contains(&codec) {
                continue;
            }
            let plan = match codec {
                Codec::H264 => plan,
                Codec::Vp8 => Plan {
                    lines: plan.lines.min(VP8_LINES),
                    ..plan
                },
            };
            let formats = Formats::new(plan.look, plan.lines, size.0, size.1);
            let pace = Pace::new(formats.most(), now);
            let rates = Rates::new(pace.told().0, formats.chosen().fps);
            for config in configs(codec, formats.chosen(), pace.told()) {
                match screens.encoder(config, wake.clone()) {
                    Ok(encoder) => {
                        return Ok(Painter {
                            encoder,
                            codec,
                            plan,
                            size,
                            formats,
                            resized: now,
                            rates,
                            pace,
                            start: now,
                            clock: 0,
                            last: None,
                            beat: Beat::new(now),
                            waiting: None,
                            busy_until: now,
                        });
                    }
                    Err(e) => result = Err(e),
                }
            }
        }
        result
    }

    /// The screen looks like this now. A picture that has not been compressed
    /// yet is forgotten.
    pub fn show(&mut self, picture: Picture, now: Instant) -> Result<(), ScreenError> {
        self.waiting = Some(picture);
        self.work(now)
    }

    /// The viewer needs a whole picture, and skips all that comes before it.
    pub fn repair(&mut self, now: Instant) -> Result<(), ScreenError> {
        self.pace.begin_anew();
        self.encoder.request_keyframe();
        if let Some(picture) = self.last.take() {
            self.waiting.get_or_insert(picture);
        }
        self.work(now)
    }

    /// When to call [`Painter::work`], if nothing happens before. `None` if
    /// there is nothing to do, or if the viewer has to answer first.
    pub fn due(&self, now: Instant) -> Option<Instant> {
        self.waiting.as_ref()?;
        let opens = self.pace.opens(now)?;
        Some(opens.max(self.beat.next()).max(self.busy_until))
    }

    /// Compresses the waiting picture if it is time.
    pub fn work(&mut self, now: Instant) -> Result<(), ScreenError> {
        if self.due(now).is_none_or(|due| due > now) {
            return Ok(());
        }
        let Some(picture) = self.waiting.take() else {
            return Ok(());
        };
        let size = (picture.width(), picture.height());
        if size != self.size {
            self.size = size;
            self.formats = Formats::new(self.plan.look, self.plan.lines, size.0, size.1);
            self.pace.set_most(self.formats.most());
            self.formats.choose(self.pace.rate());
            self.resize(now)?;
        }
        let time = now.duration_since(self.start).as_micros() as u64;
        self.clock = time.max(self.clock + 1);
        let Format { width, height, .. } = self.formats.chosen();
        let frame = picture.shrunk(width, height).into_frame_at(self.clock);
        match self.encoder.submit(&frame, EncodeOptions::default()) {
            Ok(()) => {
                self.last = Some(picture);
                self.beat.strike(self.formats.chosen().fps, now);
            }
            // It calls us when it is done, but better to be sure.
            Err(VideoError::Busy) => {
                self.waiting = Some(picture);
                self.busy_until = now + BUSY;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// The next shot, and when to send it, little by little. None of them may
    /// be left out.
    pub fn next_shot(
        &mut self,
        now: Instant,
    ) -> Option<Result<(Shot, Range<Instant>), ScreenError>> {
        let shot = match self.encoder.poll()? {
            Ok(shot) => shot,
            Err(e) => return Some(Err(e.into())),
        };
        let time = self.pace.sent(shot.data.len(), now);
        // It has time for another one now.
        if let Err(e) = self.instruct().and_then(|()| self.work(now)) {
            return Some(Err(e));
        }
        let shot = Shot {
            is_whole: shot.keyframe,
            at: (shot.capture_us / 1_000) as u32,
            video: shot.data.into(),
        };
        Some(Ok((shot, time)))
    }

    /// The viewer has seen so many shots since the beginning.
    pub fn seen(&mut self, count: u32, now: Instant) -> Result<(), ScreenError> {
        self.pace.seen(count, now);
        let may_resize = now.duration_since(self.resized) >= SIZE_STAYS;
        if may_resize && self.formats.choose(self.pace.rate()) {
            self.resize(now)?;
        }
        self.instruct()?;
        self.work(now)
    }

    fn instruct(&mut self) -> Result<(), ScreenError> {
        let rates = Rates::new(self.pace.told().0, self.formats.chosen().fps);
        if rates != self.rates {
            self.rates = rates;
            self.encoder.set_rates(rates)?;
        }
        Ok(())
    }

    pub fn state(&self) -> Painted {
        let Format { width, height, fps } = self.formats.chosen();
        Painted {
            codec: self.codec,
            is_hardware: self.encoder.implementation() == Implementation::Hardware,
            width,
            height,
            fps,
            rate: self.pace.rate(),
        }
    }

    fn resize(&mut self, now: Instant) -> Result<(), ScreenError> {
        let Format { width, height, .. } = self.formats.chosen();
        self.resized = now;
        Ok(self.encoder.set_size(width, height)?)
    }
}

/// The better one first.
fn configs(codec: Codec, format: Format, rate: Rate) -> Vec<EncoderConfig> {
    let Format { width, height, fps } = format;
    let codecs = match codec {
        Codec::H264 => [
            H264Profile::ConstrainedHigh,
            H264Profile::ConstrainedBaseline,
        ]
        .map(|profile| CodecConfig::H264 {
            profile,
            level: H264Level::for_size(width, height, fps),
        })
        .to_vec(),
        Codec::Vp8 => vec![CodecConfig::Vp8],
    };
    let config = |codec| {
        let mut config = EncoderConfig::new(codec, width, height, fps, rate.0);
        config.content = ContentHint::Screen;
        config
    };
    codecs.into_iter().map(config).collect()
}
