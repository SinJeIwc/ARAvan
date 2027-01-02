//! How a screen comes to a friend, and what the voices say to that. The
//! codecs and the network are real, what is on the screen is drawn here. The
//! numbers go to `docs/measurements.md`.
//!
//! With a number, everything goes through a relay, and the way to it lets
//! through no more megabits in a second. A second number is that of the
//! pictures in a second.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aravan_core::identity::MemoryKeyStore;
use aravan_core::net::{NetConfig, Network};
use aravan_core::screen::{Painted, Picture, Plan, Screens, Watching};
use aravan_core::speech::Deafness;
use aravan_core::{Config, Core};
use aravan_protocol::{ChannelKind, ChannelLook};
use common::{Beeper, forget, report};
use film::Film;
use iroh::{RelayMap, RelayUrl};
use iroh_relay::RelayConfig;
use iroh_relay::server as relay;
use kessel_video::*;

mod common;
#[path = "../../media/examples/common/film.rs"]
mod film;

type Failure = Box<dyn std::error::Error>;

/// A screen on which everything moves, and the codecs of this computer.
struct Cinema {
    size: (u32, u32),
    fps: u32,
    codecs: Arc<dyn VideoBackend>,
    drawn: Drawn,
}

/// When each picture was drawn.
type Drawn = Arc<Mutex<HashMap<u32, Instant>>>;

struct Projector {
    frames: Arc<Mutex<VecDeque<VideoFrame>>>,
    is_paused: Arc<AtomicBool>,
    is_over: Arc<AtomicBool>,
}

impl Drop for Projector {
    fn drop(&mut self) {
        self.is_over.store(true, Relaxed);
    }
}

impl FrameSource for Projector {
    fn try_recv(&mut self) -> Option<VideoFrame> {
        self.frames.lock().unwrap().pop_front()
    }

    fn try_event(&mut self) -> Option<SourceEvent> {
        None
    }

    fn set_constraints(&mut self, _: CaptureConstraints) -> Result<(), VideoError> {
        Ok(())
    }

    fn set_paused(&mut self, paused: bool) {
        self.is_paused.store(paused, Relaxed);
    }

    fn stats(&self) -> SourceStats {
        SourceStats::default()
    }
}

/// Bits of the number are blocks in the upper left corner.
const BITS: u32 = 16;
const BLOCK: u32 = 64;

fn stamp(bgra: &mut [u8], width: u32, number: u32) {
    for y in 0..BLOCK {
        for bit in 0..BITS {
            let start = ((y * width + bit * BLOCK) * 4) as usize;
            let light = if number >> bit & 1 == 1 { 235 } else { 16 };
            bgra[start..start + BLOCK as usize * 4].fill(light);
        }
    }
}

fn read(picture: &Picture, width: u32) -> u32 {
    let bgra = picture.to_bgra();
    let scale = |at: u32| at * picture.width() / width;
    let light = |bit: u32| {
        let at = scale(BLOCK / 2) * picture.width() + scale(bit * BLOCK + BLOCK / 2);
        bgra[at as usize * 4]
    };
    (0..BITS)
        .map(|bit| u32::from(light(bit) > 125) << bit)
        .sum()
}

impl VideoBackend for Cinema {
    fn screen_sources(&self) -> Result<Vec<ScreenSourceInfo>, VideoError> {
        let (width, height) = self.size;
        let kind = ScreenKind::Display;
        Ok(vec![ScreenSourceInfo::new(
            "film", kind, "film", width, height,
        )])
    }

    fn open_screen(
        &self,
        _: &ScreenSelection,
        _: CaptureConstraints,
        wake: Wake,
    ) -> Result<Box<dyn FrameSource>, VideoError> {
        let projector = Projector {
            frames: Arc::default(),
            is_paused: Arc::default(),
            is_over: Arc::default(),
        };
        let ((width, height), fps) = (self.size, self.fps);
        let (drawn, frames) = (self.drawn.clone(), projector.frames.clone());
        let is_paused = projector.is_paused.clone();
        let is_over = projector.is_over.clone();
        std::thread::spawn(move || {
            let film = Film::new(width, height);
            let start = Instant::now();
            for number in 0u32.. {
                let due = start + Duration::from_secs(1) * number / fps;
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                if is_over.load(Relaxed) {
                    return;
                }
                if is_paused.load(Relaxed) {
                    continue;
                }
                let mut picture = film.picture(number);
                stamp(&mut picture, width, number & 0xFFFF);
                let planes = Planes::tight(PixelFormat::Bgra, width, height, picture);
                let frame = VideoFrame::from_planes(planes.unwrap(), width, height, now_us());
                drawn
                    .lock()
                    .unwrap()
                    .insert(number & 0xFFFF, Instant::now());
                let mut frames = frames.lock().unwrap();
                frames.push_back(frame.unwrap());
                if frames.len() > 2 {
                    frames.pop_front();
                }
                drop(frames);
                wake();
            }
        });
        Ok(Box::new(projector))
    }

    fn encoder(&self, c: EncoderConfig, w: Wake) -> Result<Box<dyn VideoEncoder>, VideoError> {
        self.codecs.encoder(c, w)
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
        self.codecs.now_us()
    }

    fn screen_permission(&self) -> Permission {
        Permission::Granted
    }

    fn request_screen_permission(&self, done: Done<Permission>) {
        done(Permission::Granted);
    }

    fn pick_screen(&self, _: PickOptions, done: Done<Result<ScreenSelection, VideoError>>) {
        done(Err(VideoError::NotFound));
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

/// A relay behind a slow line, the same for everyone who uses it.
async fn slow_relay(megabits: f64) -> Result<(RelayMap, relay::Server), Failure> {
    let (_, server_config) = relay::testing::self_signed_tls_certs_and_config();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let certs = relay::CertConfig::Manual { server_config };
    let tls = relay::TlsConfig::from_https_listener(listener, certs)?;
    let line = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let url: RelayUrl = format!("https://{}", line.local_addr()?).parse()?;
    let behind = tls.https_bind_addr;
    std::thread::spawn(move || {
        for home in line.incoming().map_while(Result::ok) {
            let Ok(relay) = TcpStream::connect(behind) else {
                return;
            };
            let _ = (home.set_nodelay(true), relay.set_nodelay(true));
            let copy = (home.try_clone().unwrap(), relay.try_clone().unwrap());
            std::thread::spawn(move || carry(home, relay, megabits * 1e6));
            std::thread::spawn(move || carry(copy.1, copy.0, f64::INFINITY));
        }
    });
    let mut config = relay::RelayConfig::new((Ipv4Addr::LOCALHOST, 0));
    config.tls = Some(tls);
    config.relay_urls = Some(relay::RelayUrls::new([url.clone()])?);
    let mut server = relay::ServerConfig::default();
    server.relay = Some(config);
    let server = relay::Server::spawn(server).await?;
    Ok((RelayConfig::new(url, None).into(), server))
}

/// So many bits in a second. Like in a router at home, whatever does not fit
/// waits in a long queue, and nobody is told.
fn carry(mut from: TcpStream, mut to: TcpStream, bits: f64) {
    let mut bytes = [0; 1500];
    let mut free_at = Instant::now();
    while let Ok(count @ 1..) = from.read(&mut bytes) {
        let takes = Duration::from_secs_f64(count as f64 * 8.0 / bits);
        // It is seldom woken in time, which must not make the line slower.
        free_at = free_at.max(Instant::now() - Duration::from_millis(3)) + takes;
        std::thread::sleep(free_at.saturating_duration_since(Instant::now()));
        if to.write_all(&bytes[..count]).is_err() {
            return;
        }
    }
}

fn percentile(sorted: &[u128], share: usize) -> u128 {
    sorted.get(sorted.len() * share / 100).copied().unwrap_or(0)
}

/// Watches for a while and says how it was.
async fn watch(anya: &Core, watching: &mut Watching, drawn: &Drawn, width: u32, seconds: u64) {
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut delays = vec![];
    while let Ok(picture) = tokio::time::timeout_at(end.into(), watching.picture()).await {
        let came = Instant::now();
        let number = read(&picture.expect("the show goes on"), width);
        if let Some(drawn) = drawn.lock().unwrap().get(&number) {
            delays.push(came.duration_since(*drawn).as_millis());
        }
    }
    delays.sort_unstable();
    let viewers = anya.viewers().await.expect("the core works");
    let Some(Painted {
        width,
        height,
        fps,
        rate,
        ..
    }) = viewers.first().and_then(|viewer| viewer.picture)
    else {
        println!("nobody watches");
        return;
    };
    println!(
        "{width}x{height} at {fps}, {:.0} pictures in a second, {} ms on the way (99 of 100 in {}), \
         {:.1} Mbit/s allowed",
        delays.len() as f64 / seconds as f64,
        percentile(&delays, 50),
        percentile(&delays, 99),
        f64::from(rate.0) / 1e6,
    );
}

#[tokio::main(flavor = "multi_thread")]
async fn main() -> Result<(), Failure> {
    let megabits = std::env::args().nth(1).map(|arg| arg.parse::<f64>());
    let relay = match megabits.transpose()? {
        Some(megabits) => Some(slow_relay(megabits).await?),
        None => None,
    };
    let fps = std::env::args().nth(2).map(|arg| arg.parse::<u32>());
    let fps = fps.transpose()?.unwrap_or(60);
    let network = || match &relay {
        Some((map, _)) => Network::OnlyRelay(map.clone()),
        None => Network::Local,
    };
    let dir = tempfile::tempdir()?;
    let size = (2560, 1440);
    let drawn = Drawn::default();
    let cinema = Cinema {
        size,
        fps,
        codecs: system(SystemConfig::default())?,
        drawn: drawn.clone(),
    };
    let mouth = Beeper {
        beeps: true,
        ..Beeper::default()
    };
    let ear = Beeper::default();
    let config = |name: &str, sound: &Beeper, screens, known: &[&Core]| Config {
        data_dir: dir.path().join(name),
        keys: Arc::new(MemoryKeyStore::default()),
        sound: Arc::new(sound.clone()),
        speech: Arc::new(Deafness),
        screens,
        computer: "Windows".into(),
        net: NetConfig {
            network: network(),
            known: known.iter().map(|core| core.node().addr()).collect(),
            ..NetConfig::default()
        },
    };
    let anya = config("a", &mouth, Screens::over(Arc::new(cinema)), &[]);
    let anya = Core::create(anya, "Друзья", "Аня").await?;
    let room = anya
        .add_channel("болталка", ChannelKind::Voice, ChannelLook::default())
        .await?;
    let link = loop {
        // The address of the relay is not known at once.
        if !anya.node().addr().is_empty() {
            break anya.invite().await?;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let borya = config("b", &ear, Screens::system(), &[&anya]);
    let borya = Core::join(borya, &link, "Боря").await?;
    anya.join_room(room).await?;
    borya.join_room(room).await?;
    tokio::time::sleep(Duration::from_secs(1)).await;
    forget(&mouth, &ear);
    tokio::time::sleep(Duration::from_secs(5)).await;
    report("voice alone", &mouth, &ear);

    let source = anya.screens().await?.remove(0);
    let plan = Plan {
        fps,
        ..Plan::default()
    };
    anya.show_screen(&source, plan, false).await?;
    let device = anya.node().device();
    let start = Instant::now();
    let mut watching = loop {
        match borya.watch(device, None).await {
            Ok(watching) => break watching,
            Err(_) => tokio::time::sleep(Duration::from_millis(5)).await,
        }
    };
    watching.picture().await.ok_or("no picture")?;
    println!("the first picture after {} ms", start.elapsed().as_millis());
    forget(&mouth, &ear);
    for _ in 0..4 {
        watch(&anya, &mut watching, &drawn, size.0, 5).await;
    }
    report("voice beside the screen", &mouth, &ear);
    borya.stop().await;
    anya.stop().await;
    Ok(())
}
