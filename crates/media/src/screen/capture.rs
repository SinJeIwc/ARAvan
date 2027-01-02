//! Pictures of a screen, as long as somebody watches.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kessel_video::{
    CaptureConstraints, ColorSpace, FrameSource, PixelFormat, SourceEvent, VideoFrame,
};

use super::beat::Beat;
use super::format::Formats;
use super::{Picture, Plan, ScreenError, Screens, Source, Taken};

/// A picture that does not change is repeated a few times: the codec makes it
/// a little better every time.
const REPEATS: u32 = 8;
const REPEAT_AFTER: Duration = Duration::from_millis(250);

/// Until it is dropped.
pub struct Capture {
    bell: Arc<Bell>,
    thread: Option<JoinHandle<()>>,
}

/// Wakes the thread.
#[derive(Default)]
struct Bell {
    state: Mutex<Orders>,
    rings: Condvar,
}

#[derive(Clone, Copy, Default)]
struct Orders {
    has_rung: bool,
    is_watched: bool,
    /// How many times somebody has begun to watch. One may leave and another
    /// come before the thread wakes up.
    begun: u64,
    is_over: bool,
}

impl Capture {
    /// `out` gets the pictures, on a thread of its own. `ended` is called when
    /// there is nothing to show any more.
    pub fn start(
        screens: &Screens,
        source: &Source,
        plan: Plan,
        out: impl FnMut(Picture) + Send + 'static,
        ended: impl FnOnce() + Send + 'static,
    ) -> Result<Capture, ScreenError> {
        let bell = Arc::new(Bell::default());
        let mut camera = Camera {
            screens: screens.clone(),
            source: source.clone(),
            plan,
            bell: bell.clone(),
            frames: None,
        };
        // Better to hear at once that it does not work.
        camera.open()?;
        camera.pause();
        let thread = std::thread::Builder::new().name("screen".into());
        let run = move || {
            if camera.run(out).is_err() {
                ended();
            }
        };
        let thread = thread
            .spawn(run)
            .map_err(|e| ScreenError::Broken(e.to_string()))?;
        Ok(Capture {
            bell,
            thread: Some(thread),
        })
    }

    pub fn set_watched(&self, is_watched: bool) {
        self.bell.order(|orders| {
            orders.is_watched = is_watched;
            orders.begun += u64::from(is_watched);
        });
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.bell.order(|orders| orders.is_over = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Bell {
    fn order(&self, change: impl FnOnce(&mut Orders)) {
        let mut state = lock(&self.state);
        change(&mut state);
        state.has_rung = true;
        self.rings.notify_one();
    }

    fn wait(&self, until: Option<Instant>) -> Orders {
        let mut state = lock(&self.state);
        while !state.has_rung {
            state = match until.map(|until| until.saturating_duration_since(Instant::now())) {
                None => self.rings.wait(state).unwrap_or_else(|e| e.into_inner()),
                Some(Duration::ZERO) => break,
                Some(left) => {
                    let waited = self.rings.wait_timeout(state, left);
                    waited.unwrap_or_else(|e| e.into_inner()).0
                }
            };
        }
        state.has_rung = false;
        *state
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

struct Camera {
    screens: Screens,
    source: Source,
    plan: Plan,
    bell: Arc<Bell>,
    frames: Option<Box<dyn FrameSource>>,
}

impl Camera {
    fn open(&mut self) -> Result<(), ScreenError> {
        // The system may allow only one at a time.
        self.frames = None;
        // We choose the size and the moments ourselves: the library throws
        // away a picture that comes too early, even if it is the last one.
        let mut constraints = CaptureConstraints::new(8192, 8192, 240);
        constraints.cursor = !self.source.is_camera();
        let bell = self.bell.clone();
        let wake = Arc::new(move || bell.order(|_| ()));
        let video = &self.screens.video;
        let frames = match &self.source.taken {
            Taken::Screen(selection) => video.open_screen(selection, constraints, wake),
            Taken::Camera(id) => video.open_camera(Some(id), constraints, wake),
        }?;
        self.frames = Some(frames);
        Ok(())
    }

    /// Only to hear when the window is closed.
    fn pause(&mut self) {
        if let Some(frames) = &mut self.frames {
            frames.set_paused(true);
        }
    }

    /// Ends well only when it is told to.
    fn run(&mut self, mut out: impl FnMut(Picture)) -> Result<(), ScreenError> {
        let mut watched = None;
        let mut waiting = None;
        // The last picture, when it was, and how often it is to be repeated.
        let mut last: Option<(Picture, Instant, u32)> = None;
        let mut beat = Beat::new(Instant::now());
        loop {
            let repeat_at = last
                .as_ref()
                .and_then(|(_, at, repeats)| (*repeats > 0).then(|| *at + REPEAT_AFTER));
            let until = match waiting {
                Some(_) => Some(beat.next()),
                None => repeat_at,
            };
            let orders = self.bell.wait(until);
            if orders.is_over {
                return Ok(());
            }
            let begun = orders.is_watched.then_some(orders.begun);
            if begun != watched {
                watched = begun;
                (waiting, last) = (None, None);
                match orders.is_watched {
                    // If the screen does not change, a paused source would
                    // wait. A new one has the first picture at once.
                    true => self.open()?,
                    false => self.pause(),
                }
            }
            let frames = self.frames.as_mut().ok_or(ScreenError::Gone)?;
            while let Some(event) = frames.try_event() {
                if let SourceEvent::Ended(_) = event {
                    return Err(ScreenError::Gone);
                }
            }
            while let Some(frame) = frames.try_recv() {
                waiting = orders.is_watched.then_some(frame);
            }
            let now = Instant::now();
            if let Some(frame) = waiting.take_if(|_| now >= beat.next()) {
                let (width, height) = (frame.width, frame.height);
                let plan = Formats::new(self.plan, width, height);
                let format = plan.chosen();
                beat.strike(format.fps, now);
                if let Some(picture) = self.picture(frame, format.width, format.height) {
                    out(picture.clone());
                    last = Some((picture, now, REPEATS));
                }
            } else if waiting.is_none()
                && let Some((picture, at, repeats)) = &mut last
                && *repeats > 0
                && now >= *at + REPEAT_AFTER
            {
                *repeats -= 1;
                *at = now;
                out(picture.clone());
            }
        }
    }

    /// `None` for a frame that makes no sense, the next one may be better.
    fn picture(&self, mut frame: VideoFrame, width: u32, height: u32) -> Option<Picture> {
        let planes = frame
            .planes()
            .filter(|planes| planes.format == PixelFormat::Bgra);
        let picture = match planes {
            Some(planes) => {
                let tight = planes.to_tight(frame.width, frame.height);
                Picture::from_bgra(frame.width, frame.height, &tight.data)?
            }
            None => {
                frame.color = ColorSpace::Bt709Limited;
                let (width, height) = (frame.width & !1, frame.height & !1);
                let video = &self.screens.video;
                let frame = video.convert(&frame, width, height, PixelFormat::Nv12);
                Picture::from_frame(frame.ok()?)?
            }
        };
        Some(picture.shrunk(width, height))
    }
}
