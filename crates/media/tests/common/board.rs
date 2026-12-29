//! A screen on which tests draw numbers.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use aravan_media::screen::Picture;
use kessel_video::fake::{FakeBackend, FakeConfig, pattern_frame, read_frame_code};
use kessel_video::*;

#[derive(Clone)]
pub struct Board {
    /// The codecs only keep the number, not the picture itself.
    codecs: Arc<FakeBackend>,
    state: Arc<Mutex<State>>,
}

struct State {
    size: (u32, u32),
    number: u32,
    is_there: bool,
    /// Whoever takes pictures of it.
    source: Option<Open>,
    encoders: usize,
    most_encoders: usize,
    /// The card refuses to make more pictures in a second. The processor
    /// takes them all the same, as it does on Windows.
    most_fps: u32,
}

struct Open {
    wake: Wake,
    is_paused: bool,
    frames: VecDeque<VideoFrame>,
    events: VecDeque<SourceEvent>,
}

impl Board {
    pub fn new(width: u32, height: u32) -> Board {
        Board::with(width, height, FakeConfig::default())
    }

    pub fn with(width: u32, height: u32, codecs: FakeConfig) -> Board {
        let state = State {
            size: (width, height),
            number: 0,
            is_there: true,
            source: None,
            encoders: 0,
            most_encoders: 0,
            most_fps: u32::MAX,
        };
        Board {
            codecs: FakeBackend::new(codecs),
            state: Arc::new(Mutex::new(state)),
        }
    }

    pub fn draw(&self, number: u32) {
        let mut state = self.state.lock().unwrap();
        state.number = number;
        state.show();
    }

    pub fn resize(&self, width: u32, height: u32) {
        let mut state = self.state.lock().unwrap();
        state.size = (width, height);
        state.show();
    }

    /// Like a window that is closed.
    pub fn close(&self) {
        let mut state = self.state.lock().unwrap();
        state.is_there = false;
        if let Some(open) = &mut state.source {
            let ended = SourceEvent::Ended(EndReason::SourceClosed);
            open.events.push_back(ended);
            (open.wake)();
        }
    }

    #[allow(dead_code, reason = "not every test asks")]
    pub fn card_makes_at_most(&self, fps: u32) {
        self.state.lock().unwrap().most_fps = fps;
    }

    /// So many have been open at the same time.
    #[allow(dead_code, reason = "not every test asks")]
    pub fn most_encoders(&self) -> usize {
        self.state.lock().unwrap().most_encoders
    }

    pub fn is_watched(&self) -> bool {
        let state = self.state.lock().unwrap();
        state.source.as_ref().is_some_and(|open| !open.is_paused)
    }
}

/// The number on the picture.
#[allow(dead_code, reason = "not every test asks")]
pub fn number(picture: &Picture) -> Option<u32> {
    number_in(picture.width(), picture.height(), picture.to_bgra())
}

pub fn number_in(width: u32, height: u32, bgra: Vec<u8>) -> Option<u32> {
    let planes = Planes::tight(PixelFormat::Bgra, width, height, bgra);
    let frame = VideoFrame::from_planes(planes.unwrap(), width, height, 0).unwrap();
    read_frame_code(&convert(&frame, width, height, PixelFormat::I420).unwrap())
}

impl State {
    fn show(&mut self) {
        let (width, height) = self.size;
        let Some(open) = &mut self.source else { return };
        if open.is_paused {
            return;
        }
        let frame = pattern_frame(width, height, self.number, now_us()).unwrap();
        let frame = convert(&frame, width, height, PixelFormat::Bgra).unwrap();
        open.frames.push_back(frame);
        if open.frames.len() > 2 {
            open.frames.pop_front();
        }
        (open.wake)();
    }
}

struct Source(Arc<Mutex<State>>);

impl Drop for Source {
    fn drop(&mut self) {
        self.0.lock().unwrap().source = None;
    }
}

impl Source {
    fn with<T>(&self, f: impl FnOnce(&mut Open) -> T) -> T {
        f(self.0.lock().unwrap().source.as_mut().unwrap())
    }
}

impl FrameSource for Source {
    fn try_recv(&mut self) -> Option<VideoFrame> {
        self.with(|open| open.frames.pop_front())
    }

    fn try_event(&mut self) -> Option<SourceEvent> {
        self.with(|open| open.events.pop_front())
    }

    fn set_constraints(&mut self, _: CaptureConstraints) -> Result<(), VideoError> {
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) {
        self.with(|open| open.is_paused = paused);
    }

    fn stats(&self) -> SourceStats {
        SourceStats::default()
    }
}

/// The size that the stand-in writes is only the beginning of one.
struct Encoder(Box<dyn VideoEncoder>, Arc<Mutex<State>>);

impl Drop for Encoder {
    fn drop(&mut self) {
        // A real one takes a while to close, too.
        std::thread::sleep(std::time::Duration::from_millis(100));
        self.1.lock().unwrap().encoders -= 1;
    }
}

/// 640x368, which is of no importance: its decoder does not look at it.
const SIZE: [u8; 9] = [0x67, 66, 0, 51, 0xDA, 0x02, 0x80, 0xBE, 0x40];

impl VideoEncoder for Encoder {
    fn poll(&mut self) -> Option<Result<EncodedFrame, VideoError>> {
        let shot = self.0.poll()?.map(|mut shot| {
            let mut video = vec![];
            for part in h264::annexb_nals(&shot.data) {
                let is_size = h264::nal_type(part) == Some(h264::NAL_SPS);
                h264::push_annexb(&mut video, if is_size { &SIZE } else { part });
            }
            shot.data = video.into();
            shot
        });
        Some(shot)
    }

    fn submit(&mut self, frame: &VideoFrame, how: EncodeOptions) -> Result<(), VideoError> {
        self.0.submit(frame, how)
    }

    fn request_keyframe(&mut self) {
        self.0.request_keyframe();
    }

    fn set_rates(&mut self, rates: Rates) -> Result<(), VideoError> {
        self.0.set_rates(rates)
    }

    fn set_size(&mut self, width: u32, height: u32) -> Result<(), VideoError> {
        self.0.set_size(width, height)
    }

    fn info(&self) -> EncoderInfo {
        self.0.info()
    }

    fn stats(&self) -> EncoderStats {
        self.0.stats()
    }
}

impl VideoBackend for Board {
    fn screen_sources(&self) -> Result<Vec<ScreenSourceInfo>, VideoError> {
        let state = self.state.lock().unwrap();
        let (width, height) = state.size;
        let mut board = ScreenSourceInfo::new("board", ScreenKind::Window, "Доска", width, height);
        board.app = Some("draw.exe".into());
        Ok(state.is_there.then_some(board).into_iter().collect())
    }

    /// Only one at a time. As on Windows, the first picture comes at once.
    fn open_screen(
        &self,
        _: &ScreenSelection,
        _: CaptureConstraints,
        wake: Wake,
    ) -> Result<Box<dyn FrameSource>, VideoError> {
        let mut state = self.state.lock().unwrap();
        if !state.is_there {
            return Err(VideoError::NotFound);
        }
        assert!(state.source.is_none(), "opened twice");
        state.source = Some(Open {
            wake,
            is_paused: false,
            frames: VecDeque::new(),
            events: VecDeque::new(),
        });
        state.show();
        Ok(Box::new(Source(self.state.clone())))
    }

    fn encoder(&self, c: EncoderConfig, w: Wake) -> Result<Box<dyn VideoEncoder>, VideoError> {
        let mut c = c;
        if c.implementation == ImplPreference::HardwareOnly {
            if c.fps > self.state.lock().unwrap().most_fps {
                return Err(VideoError::Unsupported("too many pictures".into()));
            }
            // The stand-in says that it is no card.
            c.implementation = ImplPreference::PreferHardware;
        }
        let encoder = self.codecs.encoder(c, w)?;
        let mut state = self.state.lock().unwrap();
        state.encoders += 1;
        state.most_encoders = state.most_encoders.max(state.encoders);
        Ok(Box::new(Encoder(encoder, self.state.clone())))
    }

    fn decoder(&self, c: DecoderConfig, w: Wake) -> Result<Box<dyn VideoDecoder>, VideoError> {
        self.codecs.decoder(c, w)
    }

    fn convert(
        &self,
        frame: &VideoFrame,
        width: u32,
        height: u32,
        format: PixelFormat,
    ) -> Result<VideoFrame, VideoError> {
        self.codecs.convert(frame, width, height, format)
    }

    fn capabilities(&self) -> Capabilities {
        self.codecs.capabilities()
    }

    fn now_us(&self) -> u64 {
        now_us()
    }

    fn screen_permission(&self) -> Permission {
        Permission::Granted
    }

    fn request_screen_permission(&self, done: Done<Permission>) {
        done(Permission::Granted);
    }

    fn pick_screen(&self, _: PickOptions, done: Done<Result<ScreenSelection, VideoError>>) {
        done(Ok(ScreenSelection::Listed("board".into())));
    }

    fn cameras(&self) -> Vec<CameraInfo> {
        vec![]
    }

    fn camera_permission(&self) -> Permission {
        Permission::Denied
    }

    fn request_camera_permission(&self, done: Done<Permission>) {
        done(Permission::Denied);
    }

    fn open_camera(
        &self,
        _: Option<&str>,
        _: CaptureConstraints,
        _: Wake,
    ) -> Result<Box<dyn FrameSource>, VideoError> {
        Err(VideoError::NotFound)
    }

    fn subscribe(&self) -> EventRx {
        self.codecs.subscribe()
    }

    fn shutdown(&self) {}
}
