//! Friends who sit in the voice rooms, talk in turns and show their screens.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aravan_protocol::{ChannelId, ChannelLook, DeviceId};
use aravan_ui::link::{
    Command, Devices, Exhibit, Film, Quality, Room, Seat, Shows, Sound, TalkKey, Trial, Update,
    Viewer, Voice,
};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;

use super::{ME, channel, photo, user};

pub const ROOMS: [&str; 3] = ["Костёр", "Игры", "Тихая"];
/// Rooms have other numbers than channels.
const FIRST: usize = 100;

/// How long the trial of the microphone takes to wake a headset and to listen.
const WAKES: Duration = Duration::from_millis(600);
const SPEAK: Duration = Duration::from_millis(5600);

/// In which room, who, whether they are silent, deaf, and show their screen.
type Guest = (usize, u8, bool, bool, bool);

const GUESTS: [Guest; 6] = [
    (0, 1, false, false, false),
    (0, 2, false, false, true),
    (0, 5, true, false, false),
    (1, 6, false, false, false),
    (1, 7, false, true, false),
    (1, 8, false, false, false),
];

pub fn rooms() -> Vec<Room> {
    let rooms = ROOMS.iter().enumerate();
    rooms
        .map(|(n, name)| Room {
            id: channel(FIRST + n),
            name: (*name).into(),
            look: ChannelLook {
                icon: [7, 3, 17][n],
                colour: [1, 0][n % 2],
                place: 0,
            },
        })
        .collect()
}

pub fn device(n: u8) -> DeviceId {
    DeviceId([n; 32])
}

pub struct Hall {
    updates: UnboundedSender<Update>,
    voice: Voice,
    sound: Sound,
    key: TalkKey,
    since: Instant,
    /// What was told about loudness the last time.
    loud: Vec<(DeviceId, f32)>,
    level: Option<f32>,
    trial: Trial,
    /// Since when the person tries their microphone.
    tried: Option<Instant>,
    viewers: usize,
    /// They come later than the others.
    late: Option<Seat>,
}

impl Hall {
    pub fn new(updates: UnboundedSender<Update>, late: Option<u8>) -> Hall {
        let guests = GUESTS.iter().filter(|guest| Some(guest.1) != late);
        let seats = guests.map(|(room, who, muted, deaf, shows)| Seat {
            room: channel(FIRST + room),
            user: user(*who),
            device: device(*who),
            muted: *muted,
            deaf: *deaf,
            shows: shows.then_some(Shows { sound: true }),
        });
        let hall = Hall {
            updates,
            voice: Voice {
                device: device(ME),
                muted: false,
                deaf: false,
                seats: seats.collect(),
            },
            sound: Sound {
                echo: true,
                noise: true,
                strong: false,
                gain: true,
                music: false,
                hold_to_talk: false,
                volume: 100,
                threshold: 0,
                microphone: None,
                speakers: Some("Наушники (AirPods)".into()),
                fps: 60,
            },
            key: TalkKey::Named("Ё".into()),
            since: Instant::now(),
            loud: vec![],
            level: None,
            trial: Trial::Off,
            tried: None,
            viewers: 0,
            late: late.map(|who| Seat {
                room: channel(FIRST),
                user: user(who),
                device: device(who),
                muted: false,
                deaf: false,
                shows: None,
            }),
        };
        hall.tell(Update::Voice(hall.voice.clone()));
        hall.tell_the_sound();
        hall
    }

    fn tell(&self, update: Update) {
        // The window may be gone already.
        let _ = self.updates.send(update);
    }

    fn tell_the_sound(&self) {
        self.tell(Update::Sound {
            chosen: self.sound.clone(),
            key: self.key.clone(),
        });
    }

    fn own(&mut self) -> Option<&mut Seat> {
        let own = self.voice.device;
        self.voice.seats.iter_mut().find(|seat| seat.device == own)
    }

    fn sit(&mut self, room: Option<ChannelId>) {
        let own = self.voice.device;
        self.voice.seats.retain(|seat| seat.device != own);
        if let Some(room) = room {
            self.voice.seats.push(Seat {
                room,
                user: user(ME),
                device: own,
                muted: self.voice.muted,
                deaf: self.voice.deaf,
                shows: None,
            });
        }
        self.viewers = 0;
        self.tell(Update::Voice(self.voice.clone()));
    }

    pub fn obey(&mut self, order: Command) {
        match order {
            Command::Enter(room) => {
                // A headset does not wake at once.
                std::thread::sleep(Duration::from_millis(500));
                self.sit(Some(room));
            }
            Command::Leave => self.sit(None),
            Command::Hush { muted, deaf } => {
                (self.voice.muted, self.voice.deaf) = (muted, deaf);
                if let Some(own) = self.own() {
                    (own.muted, own.deaf) = (muted || deaf, deaf);
                }
                self.tell(Update::Voice(self.voice.clone()));
            }
            Command::Sound(change) => {
                self.sound.change(change);
                self.tell_the_sound();
            }
            Command::BeginTrial => self.tried = Some(Instant::now()),
            // As if everything had been said.
            Command::ListenToTrial => self.tried = Instant::now().checked_sub(SPEAK),
            Command::EndTrial => self.tried = None,
            Command::AskDevices => self.tell(Update::Devices(Devices {
                microphones: vec![
                    "Микрофон (Realtek Audio)".into(),
                    "Головной телефон (AirPods)".into(),
                ],
                speakers: vec!["Динамики (Realtek Audio)".into()],
            })),
            Command::ChooseKey(asks) => {
                self.key = match asks {
                    true => TalkKey::Waiting,
                    false => TalkKey::Unset,
                };
                self.tell_the_sound();
            }
            Command::Screens => self.tell(Update::Screens(exhibits())),
            Command::ShowScreen { sound, .. } => {
                if let Some(own) = self.own() {
                    own.shows = Some(Shows { sound });
                }
                self.viewers = 2;
                self.tell(Update::Voice(self.voice.clone()));
                self.tell(Update::Viewers(self.audience()));
            }
            Command::StopScreen => {
                if let Some(own) = self.own() {
                    own.shows = None;
                }
                self.viewers = 0;
                self.tell(Update::Voice(self.voice.clone()));
                self.tell(Update::Viewers(vec![]));
            }
            Command::Watch(Some(of)) => {
                let (pictures, film) = watch::channel(None);
                std::thread::spawn(move || play(&pictures));
                self.tell(Update::Film(Film { of, pictures: film }));
            }
            _ => {}
        }
    }

    fn audience(&self) -> Vec<Viewer> {
        let quality = |height| Quality {
            width: height * 16 / 9,
            height,
            fps: 60,
        };
        [(1, quality(1440)), (2, quality(1080))]
            .into_iter()
            .take(self.viewers)
            .map(|(who, picture)| Viewer {
                user: user(who),
                picture: Some(picture),
            })
            .collect()
    }

    /// They talk in turns, and sometimes both at once.
    pub fn talk(&mut self) {
        let time = self.since.elapsed().as_secs_f32();
        if let Some(seat) = self.late.take_if(|_| time > 3.) {
            self.voice.seats.insert(1, seat);
            self.tell(Update::Voice(self.voice.clone()));
        }
        let own = self.own().map(|own| own.room);
        let seats = self.voice.seats.iter();
        let seats = seats.filter(|seat| Some(seat.room) == own && !seat.muted);
        let loud = seats.map(|seat| {
            let n = f32::from(seat.user.0[0]);
            let turn = (time * 0.55 + n * 2.1).sin();
            let word = (time * 9. + n).sin().abs() * (time * 23. + n * 3.).cos().abs();
            let loud = ((turn - 0.1).max(0.) * 1.4).min(1.) * (0.35 + 0.65 * word);
            (seat.device, (loud * 50.).round() / 50.)
        });
        let loud: Vec<_> = loud.collect();
        let me = self.voice.device;
        let own = loud.iter().find(|(who, _)| *who == me);
        let own = own.map(|(_, loud)| *loud);
        if loud != self.loud {
            self.loud.clone_from(&loud);
            self.tell(Update::Loud(loud));
        }
        self.try_it(time, own);
    }

    fn try_it(&mut self, time: f32, own: Option<f32>) {
        let trial = match self.tried.map(|since| since.elapsed()) {
            None => Trial::Off,
            Some(past) if past < WAKES => Trial::Waking,
            Some(past) if past < SPEAK => Trial::Speak((SPEAK - past).as_secs_f32().ceil() as u8),
            Some(past) if past < SPEAK * 2 => Trial::Listen,
            Some(_) => {
                self.tried = None;
                Trial::Off
            }
        };
        if trial != self.trial {
            self.trial = trial;
            self.tell(Update::Trial(trial));
        }
        let word = (time * 9.).sin().abs() * (time * 23.).cos().abs();
        let level = match trial {
            Trial::Off | Trial::Unheard => own,
            Trial::Waking => Some(0.),
            Trial::Speak(_) | Trial::Listen => Some(((0.2 + 0.7 * word) * 50.).round() / 50.),
        };
        if level != self.level {
            self.level = level;
            self.tell(Update::Level(level));
        }
    }
}

fn exhibits() -> Vec<Exhibit> {
    let screen = |title: &str, pixels| Exhibit {
        is_window: false,
        title: title.into(),
        app: None,
        pixels,
    };
    let window = |title: &str, app: &str, pixels| Exhibit {
        is_window: true,
        title: title.into(),
        app: Some(app.into()),
        pixels,
    };
    vec![
        screen("Экран 1", (2560, 1440)),
        screen("Экран 2", (1920, 1080)),
        window("Баткен: ночная смена", "Batken", (2560, 1440)),
        window("room.rs — ARAvan", "Zed", (1600, 1000)),
        window(
            "Маршрут на выходные, вариант с перевалом и двумя ночёвками",
            "Firefox",
            (1920, 1040),
        ),
    ]
}

/// A slow look around the valley, until nobody watches.
fn play(pictures: &watch::Sender<Option<Arc<gpui_kit::RenderImage>>>) {
    const SIZE: (u32, u32) = (2560, 1440);
    const ASIDE: u32 = 640;
    let whole = photo(0.8, (SIZE.0 + ASIDE, SIZE.1));
    let whole = image::load_from_memory(&whole).expect("it is a picture");
    let mut whole = whole.into_rgba8().into_raw();
    for point in whole.as_chunks_mut::<4>().0 {
        point.swap(0, 2);
    }
    let since = Instant::now();
    let frame = Duration::from_micros(16_667);
    for n in 0.. {
        let turn = since.elapsed().as_secs_f32() * 0.35;
        let left = ((turn.sin() + 1.) / 2. * ASIDE as f32) as usize * 4;
        let row = (SIZE.0 + ASIDE) as usize * 4;
        let rows = whole.chunks_exact(row);
        let rows = rows.map(|row| &row[left..left + SIZE.0 as usize * 4]);
        let picture = Film::picture(SIZE.0, SIZE.1, rows.collect::<Vec<_>>().concat());
        if pictures.send(picture).is_err() {
            return;
        }
        std::thread::sleep((frame * n).saturating_sub(since.elapsed()));
    }
}
