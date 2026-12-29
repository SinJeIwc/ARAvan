//! Screens that are shown to friends.
//!
//! [`Capture`] takes pictures of a screen while somebody watches. Every viewer
//! has a [`Painter`] of their own, which compresses them as their network
//! allows, and on the other side a [`Viewer`] makes pictures of it again.

mod beat;
mod capture;
mod format;
mod pace;
mod paint;
mod picture;
mod shrink;
mod view;

use std::fmt;
use std::sync::mpsc::channel;
use std::sync::{Arc, LazyLock, OnceLock};

pub use capture::Capture;
pub use format::Look;
use kessel_video::{
    DecodeError, DecoderConfig, EncoderConfig, PickOptions, ScreenKind, ScreenSelection,
    ScreenSourceInfo, VideoBackend, VideoCodec, VideoDecoder, VideoEncoder, VideoError, Wake,
};
pub use pace::Rate;
pub use paint::{Painted, Painter};
pub use picture::Picture;
pub use view::{Broken, Seen, Viewer};

/// The screens and the codecs of this computer. Costs nothing until the first
/// use.
#[derive(Clone)]
pub struct Screens {
    video: Arc<LazyLock<Arc<dyn VideoBackend>, Begin>>,
    codecs: Arc<OnceLock<Vec<Codec>>>,
}

type Begin = Box<dyn FnOnce() -> Arc<dyn VideoBackend> + Send>;

/// From the best to the worst.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codec {
    H264,
    /// Without the help of the graphics card.
    Vp8,
}

/// How the person wants to show it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Plan {
    pub look: Look,
    /// The largest picture. 1440 means as many pixels as 2560x1440 has, in any
    /// shape.
    pub lines: u32,
    /// So many pictures in a second, if everything can keep up.
    pub fps: u32,
}

/// A screen or a window.
#[derive(Clone, Debug)]
pub struct Source {
    pub is_window: bool,
    pub title: String,
    /// The program that the window belongs to.
    pub app: Option<String>,
    pub width: u32,
    pub height: u32,
    selection: ScreenSelection,
}

/// One compressed picture. Tells only what has changed since the last one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Shot {
    /// Makes sense without the ones before it.
    pub is_whole: bool,
    /// In milliseconds since the first one.
    pub at: u32,
    pub video: Vec<u8>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ScreenError {
    /// This computer cannot do that.
    Missing,
    /// The system does not let us look at the screen.
    NotAllowed,
    /// The window has been closed, or the person has changed their mind.
    Gone,
    Broken(String),
}

impl Default for Plan {
    fn default() -> Plan {
        Plan {
            look: Look::Smooth,
            lines: 1440,
            fps: 60,
        }
    }
}

impl Screens {
    #[cfg(feature = "devices")]
    pub fn system() -> Screens {
        Screens::begin(Box::new(|| {
            let system = kessel_video::system(kessel_video::SystemConfig::default());
            system.unwrap_or_else(|_| kessel_video::null())
        }))
    }

    /// For a computer that only keeps the history.
    pub fn none() -> Screens {
        Screens::over(kessel_video::null())
    }

    pub fn over(video: Arc<dyn VideoBackend>) -> Screens {
        Screens::begin(Box::new(|| video))
    }

    fn begin(begin: Begin) -> Screens {
        Screens {
            video: Arc::new(LazyLock::new(begin)),
            codecs: Arc::default(),
        }
    }

    /// What can be shown. Empty on Linux with Wayland, where only the system
    /// may ask, see [`Screens::pick`].
    pub fn list(&self) -> Result<Vec<Source>, ScreenError> {
        let sources = self.video.screen_sources()?;
        Ok(sources.into_iter().map(Source::from).collect())
    }

    /// Lets the system ask what to show, and waits for the answer.
    pub fn pick(&self) -> Result<Source, ScreenError> {
        let (tell, answer) = channel();
        let done = Box::new(move |picked| {
            let _ = tell.send(picked);
        });
        self.video.pick_screen(PickOptions::default(), done);
        let selection = answer.recv().map_err(|_| ScreenError::Gone)??;
        Ok(Source {
            is_window: false,
            title: String::new(),
            app: None,
            width: 0,
            height: 0,
            selection,
        })
    }

    /// What we can watch. Takes a moment for the first time.
    pub fn codecs(&self) -> Vec<Codec> {
        let can = |codec: &Codec| self.decoder(*codec, kessel_video::no_wake()).is_ok();
        let find = || [Codec::H264, Codec::Vp8].into_iter().filter(can).collect();
        self.codecs.get_or_init(find).clone()
    }

    fn decoder(&self, codec: Codec, wake: Wake) -> Result<Box<dyn VideoDecoder>, ScreenError> {
        let mut config = DecoderConfig::new(codec.into());
        config.output = kessel_video::PixelFormat::Nv12;
        Ok(self.video.decoder(config, wake)?)
    }

    fn encoder(
        &self,
        config: EncoderConfig,
        wake: Wake,
    ) -> Result<Box<dyn VideoEncoder>, ScreenError> {
        Ok(self.video.encoder(config, wake)?)
    }
}

impl From<Codec> for VideoCodec {
    fn from(codec: Codec) -> VideoCodec {
        match codec {
            Codec::H264 => VideoCodec::H264,
            Codec::Vp8 => VideoCodec::Vp8,
        }
    }
}

impl From<ScreenSourceInfo> for Source {
    fn from(source: ScreenSourceInfo) -> Source {
        Source {
            is_window: source.kind == ScreenKind::Window,
            title: source.title,
            app: source.app,
            width: source.width,
            height: source.height,
            selection: ScreenSelection::Listed(source.id),
        }
    }
}

impl From<VideoError> for ScreenError {
    fn from(error: VideoError) -> ScreenError {
        match error {
            VideoError::NoPermission => ScreenError::NotAllowed,
            VideoError::NotFound => ScreenError::Gone,
            VideoError::Unsupported(_) => ScreenError::Missing,
            error => ScreenError::Broken(error.to_string()),
        }
    }
}

impl From<DecodeError> for ScreenError {
    fn from(error: DecodeError) -> ScreenError {
        ScreenError::Broken(error.to_string())
    }
}

impl fmt::Display for ScreenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScreenError::Missing => f.write_str("this computer cannot do that"),
            ScreenError::NotAllowed => f.write_str("the system does not allow it"),
            ScreenError::Gone => f.write_str("there is nothing to show any more"),
            ScreenError::Broken(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for ScreenError {}
