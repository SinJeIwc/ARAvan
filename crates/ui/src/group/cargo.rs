//! Files in the chat. While one is on its way, a camel carries it across its
//! card, and what can be done with it appears when it is here.

use std::collections::HashMap;
use std::f32::consts::TAU;

use aravan_protocol::{BlobHash, EventId, Right, UserId};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, ElementId, FontWeight, SharedString, WeakEntity, Window, div,
};

use super::moments::Moment;
use super::{GroupScreen, id};
use crate::board::Ask;
use crate::files;
use crate::hint::alarm;
use crate::link::{Command, Delivery, File, Heard, Then};
use crate::look::{self, Look, dp, gives_way};
use crate::scene::Trail;
use crate::words::files as say;

#[derive(Default)]
pub struct Cargo {
    deliveries: HashMap<BlobHash, Delivery>,
    /// What the voice notes say, as far as anybody has asked.
    heard: HashMap<BlobHash, Heard>,
    /// Those that are before the eyes and on their way.
    roads: HashMap<Load, Road>,
}

/// What one camel carries.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Load {
    File(BlobHash),
    /// All pictures of this message.
    Pack(EventId),
}

struct Road {
    files: Vec<BlobHash>,
    /// How much of the way the person has seen it go.
    done: f32,
    /// In the time of the landscape.
    at: f64,
    /// In the last frame.
    drawn: bool,
}

impl Cargo {
    pub fn delivery(&self, file: BlobHash) -> Delivery {
        let delivery = self.deliveries.get(&file);
        delivery.copied().unwrap_or(Delivery::Waiting)
    }

    pub fn heard(&self, file: BlobHash) -> Heard {
        let said = self.heard.get(&file);
        said.cloned().unwrap_or(Heard::No)
    }

    /// Whoever is not drawn in this frame is forgotten in the next one.
    pub fn begin_frame(&mut self) {
        self.roads.retain(|_, road| std::mem::take(&mut road.drawn));
    }
}

/// How a camel looks at this moment.
#[derive(Default)]
pub struct Way {
    done: f32,
    step: f32,
    hop: f32,
}

impl Way {
    pub fn trail(self, sky: bool, cx: &App) -> Trail {
        let (place, hour) = look::outside(cx);
        Trail {
            place,
            hour,
            done: self.done,
            step: self.step,
            hop: self.hop,
            rug: look::air(cx).accent,
            sky,
            round: cx.theme().radius,
        }
    }
}

/// Where a load is right now.
#[derive(Clone, Copy, PartialEq)]
pub enum Going {
    /// Nobody brings it yet. Such a part of it is here.
    Stands(f32),
    Comes(f32),
    There,
}

/// Steps in a second, in radians.
const PACE: f64 = 9.;
/// Seconds for what is left of the way when the file is here already.
const LAST_STEPS: f32 = 0.35;

pub fn share(come: u64, size: u64) -> f32 {
    match size {
        0 => 0.,
        size => (come as f64 / size as f64).min(1.) as f32,
    }
}

/// Up and down and once more, a little lower.
fn hop(seconds: f32) -> f32 {
    const GRAVITY: f32 = 700.;
    let (mut left, mut height) = (seconds, 0.);
    for leap in [112., 56.] {
        if left >= 0. {
            height = leap * left - GRAVITY / 2. * left * left;
        }
        left -= 2. * leap / GRAVITY;
    }
    height.max(0.)
}

/// For what is on its way.
pub fn stop(id: ElementId) -> Button {
    Button::new(id)
        .active(gives_way)
        .ghost()
        .size(dp(24.))
        .icon(IconName::X)
        .accessibility_label(say::STOP)
        .tooltip(say::STOP)
}

impl GroupScreen {
    pub fn delivery(&self, file: &File) -> Delivery {
        self.cargo.delivery(file.hash)
    }

    /// What a voice note says, or how far the reading of it has got.
    pub fn hear_note(&mut self, file: BlobHash, said: Heard, cx: &mut Context<Self>) {
        self.cargo.heard.insert(file, said);
        cx.notify();
    }

    /// What has become of the files.
    pub fn deliver(&mut self, files: Vec<(BlobHash, Delivery)>, cx: &App) {
        let come = files.iter().filter(|(_, now)| *now == Delivery::Here);
        let come: Vec<_> = come.map(|(file, _)| *file).collect();
        self.cargo.deliveries.extend(files);
        let deliveries = &self.cargo.deliveries;
        let is_done = |file| {
            let delivery = deliveries.get(file);
            matches!(delivery, Some(Delivery::Here | Delivery::Absent))
        };
        for (load, road) in &self.cargo.roads {
            let is_last = road.files.iter().any(|file| come.contains(file));
            if road.drawn && is_last && road.files.iter().all(is_done) {
                self.moments.begin(Moment::Carried(*load), cx);
            }
        }
    }

    fn way(&mut self, file: &File, cx: &App) -> Way {
        let going = match self.delivery(file) {
            Delivery::Absent | Delivery::Waiting => Going::Stands(0.),
            Delivery::Coming(come) => Going::Comes(share(come, file.size)),
            Delivery::Here => Going::There,
        };
        let way = self.travel(Load::File(file.hash), &[file.hash], going, cx);
        way.unwrap_or(Way {
            done: 1.,
            ..Way::default()
        })
    }

    /// `None` when there is nothing to carry any more.
    pub fn travel(
        &mut self,
        load: Load,
        files: &[BlobHash],
        going: Going,
        cx: &App,
    ) -> Option<Way> {
        let landscape = self.landscape.read(cx);
        let (time, moves) = (landscape.time(), landscape.is_moving());
        let pace = f64::from(landscape.motion(cx).pace());
        let coming = match going {
            Going::Stands(done) => {
                if let Some(road) = self.cargo.roads.get_mut(&load) {
                    (road.done, road.at, road.drawn) = (done, time, true);
                }
                return Some(Way {
                    done,
                    ..Way::default()
                });
            }
            Going::Comes(there) => Some(there),
            Going::There => None,
        };
        if let Some(there) = coming {
            let road = self.cargo.roads.entry(load).or_insert(Road {
                files: files.to_vec(),
                done: there,
                at: time,
                drawn: true,
            });
            // The news come three times a second, and the camel goes on.
            let passed = (time - road.at) as f32;
            let behind = (road.done - there) * (-4. * passed).exp();
            road.done = if moves { there + behind } else { there };
            (road.at, road.drawn) = (time, true);
            self.lively |= moves;
            return Some(Way {
                done: road.done,
                step: match moves {
                    true => (time * PACE * pace).rem_euclid(f64::from(TAU)) as f32,
                    false => 0.,
                },
                hop: 0.,
            });
        }
        let seconds = self.moments.since(&Moment::Carried(load), cx)?;
        let road = self.cargo.roads.get_mut(&load)?;
        road.drawn = true;
        let left = (1. - seconds / LAST_STEPS).max(0.);
        Some(Way {
            done: 1. - (1. - road.done) * left * left,
            step: if left > 0. { 20. * seconds } else { 0. },
            hop: hop(seconds - LAST_STEPS),
        })
    }

    /// Why nothing comes yet. As far as we know only the author has it.
    pub fn waits_for(&self, author: UserId) -> SharedString {
        match self.person(author) {
            Some(friend) if !friend.online => say::comes_with(&friend.name).into(),
            _ => say::WAITS.into(),
        }
    }

    pub fn card(
        &mut self,
        file: &File,
        author: UserId,
        mine: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let delivery = self.delivery(file);
        let is_here = delivery == Delivery::Here && !file.blocked;
        let disguise = file.danger.filter(|_| file.pretends && !file.blocked);
        let size = match delivery {
            Delivery::Coming(come) => say::come(come, file.size),
            _ => say::size(file.size),
        };
        let about: Option<SharedString> = match (delivery, disguise) {
            _ if file.blocked => Some(say::BLOCKED.into()),
            (Delivery::Waiting, _) => Some(self.waits_for(author)),
            (_, Some(danger)) => Some(say::disguised(danger).into()),
            _ => None,
        };
        let size = (!file.blocked).then_some(size);
        let label = [
            Some(file.name.clone()),
            size.clone(),
            about.as_ref().map(ToString::to_string),
        ];
        let label: Vec<_> = label.into_iter().flatten().collect();
        let round = cx.theme().radius;
        let trail = (!file.blocked).then(|| self.way(file, cx).trail(true, cx));
        let name = div()
            .id(id("file-name", &file.hash.0))
            .test_support()
            .flex_1()
            .min_w_0()
            .font_weight(FontWeight::SEMIBOLD)
            // It is never cut: the end says what the file is.
            .child(SharedString::from(file.name.clone()));
        let size = size.map(|size| {
            div()
                .flex_none()
                .text_size(dp(13.))
                .text_color(cx.theme().faint())
                .child(size)
        });
        let is_absent = delivery == Delivery::Absent && !file.blocked;
        let fetch = is_absent.then(|| {
            let taken = file.clone();
            Button::new(id("file-fetch", &file.hash.0))
                .active(gives_way)
                .h(dp(26.))
                .px(dp(12.))
                .label(say::FETCH)
                .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                    // The card is behind it.
                    cx.stop_propagation();
                    if click.click_count() < 2 {
                        this.send(Command::Take(taken.clone()));
                    }
                }))
        });
        let is_coming = matches!(delivery, Delivery::Waiting | Delivery::Coming(_));
        let stop = (is_coming && !file.blocked).then(|| {
            let hash = file.hash;
            stop(id("file-stop", &hash.0)).on_click(cx.listener(
                move |this, click: &ClickEvent, _, _| {
                    // It comes in the place of the other one, right under the
                    // mouse of whoever clicks twice.
                    if click.click_count() < 2 {
                        this.send(Command::Stop(hash));
                    }
                },
            ))
        });
        let alarm = disguise.map(|_| {
            let id = id("disguise", &file.hash.0);
            let why = match author == self.group.me {
                true => say::DISGUISE_OWN,
                false => say::DISGUISE_HERE,
            };
            alarm(id, say::DISGUISE, why, cx)
        });
        let more = is_here.then(|| self.file_menu(file, cx));
        let line = h_flex()
            .items_start()
            .gap(dp(10.))
            .pl(dp(14.))
            .pr(dp(match more.is_some() || stop.is_some() {
                true => 8.,
                false => 14.,
            }))
            .pt(dp(8.))
            .pb(dp(10.))
            .line_height(dp(24.))
            .child(name)
            .children(size)
            .children(alarm)
            .children(fetch)
            .children(stop)
            .children(more);
        let about = about.map(|about| {
            div()
                .px(dp(14.))
                .pb(dp(10.))
                .mt(dp(-8.))
                .text_size(dp(13.))
                .text_color(match disguise {
                    Some(_) => cx.theme().muted_foreground,
                    None => cx.theme().faint(),
                })
                .child(about)
        });
        let warning = file.danger.filter(|_| !file.blocked && !file.pretends);
        let warning = warning.map(|danger| self.warning(file, danger, is_here, cx));
        let speech = (file.voice && is_here).then(|| self.speech(file, cx));
        let does = (is_here || is_absent) && file.danger.is_none();
        let pressed = file.clone();
        v_flex()
            .id(id("file", &file.hash.0))
            .test_support()
            .aria_label(label.join(", "))
            .w_full()
            .max_w(dp(380.))
            .rounded(round)
            .bg(match mine {
                true => look::mine(cx),
                false => cx.theme().muted,
            })
            .when(does, |card| {
                card.cursor_pointer().on_click(cx.listener(
                    move |this, click: &ClickEvent, _, _| {
                        // Many are used to clicking twice.
                        match click.click_count() < 2 {
                            true if is_here => this.save(&pressed, Then::Open),
                            true => this.send(Command::Take(pressed.clone())),
                            false => {}
                        }
                    },
                ))
            })
            .children(trail)
            .child(line)
            .children(about)
            .children(warning)
            .children(speech)
    }

    /// What a voice note says, under the card, and the way to ask for it.
    /// Reading it out takes minutes, so whoever is waiting sees that it goes
    /// on and can say that they do not need it after all.
    fn speech(&mut self, file: &File, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let hash = file.hash;
        let button = |kind, label: &'static str, stops: bool, cx: &mut Context<Self>| {
            Button::new(id(kind, &hash.0))
                .active(gives_way)
                .h(dp(26.))
                .px(dp(12.))
                .label(label)
                .on_click(cx.listener(move |this, click: &ClickEvent, _, cx| {
                    // The card is behind it, and it opens the file.
                    cx.stop_propagation();
                    if click.click_count() < 2 {
                        this.send(match stops {
                            true => Command::StopHearing(hash),
                            false => Command::Hear(hash),
                        });
                    }
                }))
        };
        let quiet = |kind, what: SharedString, cx: &mut Context<Self>| {
            div()
                .id(id(kind, &hash.0))
                .test_support()
                .aria_label(what.clone())
                .text_size(dp(13.))
                .line_height(dp(19.))
                .text_color(cx.theme().faint())
                .child(what)
        };
        let said = self.cargo.heard(hash);
        let text = match &said {
            Heard::Said(text) => Some(
                v_flex()
                    .gap(dp(4.))
                    .child(quiet("heard-by", say::HEARD_BY_COMPUTER.into(), cx))
                    .child(
                        div()
                            .id(id("heard", &hash.0))
                            .test_support()
                            .aria_label(text.clone())
                            .line_height(dp(21.))
                            .child(SharedString::from(text.clone())),
                    ),
            ),
            _ => None,
        };
        let about = match &said {
            Heard::Never => Some(say::NO_SPEECH),
            Heard::Failed => Some(say::HEARD_NOTHING),
            Heard::Going => Some(say::HEARING),
            _ => None,
        };
        let press = match &said {
            Heard::No => Some(button("hear", say::HEAR, false, cx)),
            Heard::Going => Some(button("note-stop", say::STOP_HEARING, true, cx)),
            Heard::Failed => Some(button("hear", say::HEAR_AGAIN, false, cx)),
            Heard::Said(_) | Heard::Never => None,
        };
        v_flex()
            .gap(dp(8.))
            .px(dp(14.))
            .pb(dp(12.))
            .children(text)
            .children(about.map(|about| quiet("about-heard", about.into(), cx)))
            .children(press)
    }

    fn warning(
        &self,
        file: &File,
        danger: &str,
        is_here: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let words = say::careful(danger);
        let words = h_flex()
            .id(id("danger", &file.hash.0))
            .test_support()
            .aria_label(words.clone())
            .items_start()
            .gap(dp(8.))
            .text_size(dp(13.))
            .line_height(dp(19.))
            .text_color(cx.theme().muted_foreground)
            .child(
                Icon::from(IconName::ShieldAlert)
                    .size(dp(17.))
                    .mt(dp(1.))
                    .flex_none()
                    .text_color(cx.theme().danger),
            )
            .child(div().flex_1().min_w_0().child(words));
        let button = |kind, label: &'static str| {
            Button::new(id(kind, &file.hash.0))
                .active(gives_way)
                .h(dp(32.))
                .px(dp(12.))
                .label(label)
        };
        let buttons = is_here.then(|| {
            let (shown, opened) = (file.clone(), file.clone());
            h_flex()
                .flex_wrap()
                .gap(dp(8.))
                .child(
                    button("file-show", say::SHOW)
                        .icon(IconName::FolderOpen)
                        .on_click(cx.listener(move |this, _, _, _| this.save(&shown, Then::Show))),
                )
                .child(button("file-open", say::OPEN).ghost().on_click(
                    cx.listener(move |this, _, window, cx| this.ask_to_open(&opened, window, cx)),
                ))
        });
        v_flex()
            .gap(dp(10.))
            .px(dp(14.))
            .pb(dp(12.))
            .child(words)
            .children(buttons)
    }

    fn file_menu(&self, file: &File, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (screen, blocks) = (cx.weak_entity(), self.may(Right::BlockFiles));
        let file = file.clone();
        Button::new(id("file-more", &file.hash.0))
            .active(gives_way)
            .ghost()
            .size(dp(24.))
            .icon(IconName::Ellipsis)
            .accessibility_label(say::MORE)
            .dropdown_menu(move |menu, _, _| menu_of(menu, &file, blocks, &screen))
    }

    pub fn save(&mut self, file: &File, then: Then) {
        self.send(Command::Save {
            file: file.hash,
            name: file.name.clone(),
            folder: None,
            then,
        });
    }

    pub fn save_somewhere(&mut self, file: &File, window: &mut Window, cx: &mut Context<Self>) {
        let (file, name) = (file.hash, file.name.clone());
        files::choose_folder(window, cx, move |screen, folder, _, _| {
            screen.send(Command::Save {
                file,
                name,
                folder: Some(folder),
                then: Then::Stay,
            });
        });
    }

    fn ask_to_open(&mut self, file: &File, window: &mut Window, cx: &mut Context<Self>) {
        let ask = Ask {
            icon: IconName::ShieldAlert,
            title: say::OPEN_ASK.into(),
            about: say::careful(file.danger.unwrap_or_default()).into(),
            yes: say::OPEN_ANYWAY,
            no: None,
            bad: true,
        };
        let (screen, file) = (cx.weak_entity(), file.clone());
        let then = move |_: &mut Window, cx: &mut App| {
            let _ = screen.update(cx, |screen, _| screen.save(&file, Then::Open));
        };
        ask.ask(then, window, cx);
    }

    fn ask_to_block(&mut self, file: &File, window: &mut Window, cx: &mut Context<Self>) {
        let ask = Ask {
            icon: IconName::Ban,
            title: say::BLOCK_ASK.into(),
            about: say::BLOCK_ABOUT.into(),
            yes: say::DO_BLOCK,
            no: None,
            bad: true,
        };
        let (commands, file) = (self.commands.clone(), file.hash);
        let then = move |_: &mut Window, _: &mut App| {
            let _ = commands.send(Command::Block(file));
        };
        ask.ask(then, window, cx);
    }
}

fn menu_of(
    menu: PopupMenu,
    file: &File,
    blocks: bool,
    screen: &WeakEntity<GroupScreen>,
) -> PopupMenu {
    let item =
        |label: &'static str,
         icon: IconName,
         act: fn(&mut GroupScreen, &File, &mut Window, &mut Context<GroupScreen>)| {
            let (screen, file) = (screen.clone(), file.clone());
            PopupMenuItem::new(label)
                .icon(icon)
                .on_click(move |_, window, cx| {
                    let _ = screen.update(cx, |screen, cx| act(screen, &file, window, cx));
                })
        };
    let show = item(say::SHOW, IconName::FolderOpen, |screen, file, _, _| {
        screen.save(file, Then::Show);
    });
    let check = item(say::CHECK, IconName::ShieldCheck, |screen, file, _, _| {
        screen.send(Command::Check(file.hash));
    });
    let save = item(say::SAVE, IconName::FolderDown, GroupScreen::save_somewhere);
    // Nothing helps to start what pretends to be something else.
    menu.when(!file.pretends, |menu| menu.item(show).item(save))
        .item(check)
        .when(blocks, |menu| {
            menu.separator()
                .item(item(say::BLOCK, IconName::Ban, GroupScreen::ask_to_block).danger())
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use aravan_protocol::{ChannelId, ChannelLook, Hlc, Rights};
    use gpui_kit::base::{Root, ScrollbarMotion, Theme};
    use gpui_kit::{
        AnyWindowHandle, Entity, StyleRefinement, TestAppContext, VisualTestContext, px, size,
    };
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::faces::Faces;
    use crate::link::{Channel, Group, Message, Part, Standing, Update};
    use crate::motion::Motion;
    use crate::scene::{Hour, Landscape, Place};

    const CHANNEL: ChannelId = ChannelId(EventId([1; 32]));
    const FILE: BlobHash = BlobHash([7; 32]);

    struct Desk<'a> {
        cx: &'a mut TestAppContext,
        window: AnyWindowHandle,
        screen: Entity<GroupScreen>,
    }

    /// As in the window: the messages need not be drawn anew with whatever is
    /// around them.
    struct Stage(Entity<GroupScreen>);

    impl Render for Stage {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let whole = StyleRefinement::default().size_full();
            div().size_full().child(self.0.clone().cached(whole))
        }
    }

    /// A channel with many messages, the last of which carries a file.
    fn desk(cx: &mut TestAppContext) -> Desk<'_> {
        cx.update(look::init);
        let mut made = None;
        let window = cx.open_window(size(px(1000.), px(700.)), |window, cx| {
            let (commands, _) = unbounded_channel();
            let landscape = cx.new(|cx| Landscape::new(Place::Sea, Hour::Day, window, cx));
            let channel = Channel {
                id: CHANNEL,
                name: "общий".into(),
                look: ChannelLook::default(),
                muted: false,
            };
            let group = Group {
                name: "Наши".into(),
                me: UserId([1; 32]),
                channels: vec![channel],
                rooms: vec![],
                people: vec![],
                gone: vec![],
                standing: Standing::Member,
                can: Rights::OF_EVERYONE,
                roles: vec![],
                everyone: Rights::OF_EVERYONE,
                founder: None,
                computers: vec![],
            };
            let faces = cx.new(|_| Faces::default());
            let screen =
                cx.new(|cx| GroupScreen::new(group, commands, faces, landscape, window, cx));
            made = Some(screen.clone());
            let stage = cx.new(|_| Stage(screen));
            Root::new(stage, window, cx)
        });
        let mut desk = Desk {
            cx,
            window: window.into(),
            screen: made.unwrap(),
        };
        VisualTestContext::from_window(desk.window, desk.cx)
            .update(|window, _| window.activate_window());
        let messages = (0..60).map(|n| message(n, n == 59)).collect();
        desk.hear(Update::Files(vec![(FILE, Delivery::Coming(0))]));
        desk.hear(Update::Page {
            channel: CHANNEL,
            messages,
            whole: true,
            part: Part::Last,
        });
        desk.wait(1000);
        desk
    }

    fn message(n: u8, with_file: bool) -> Message {
        let file = File {
            hash: FILE,
            name: "карта.pdf".into(),
            size: 1000,
            picture: None,
            danger: None,
            pretends: false,
            blocked: false,
            voice: false,
        };
        Message {
            id: EventId([n; 32]),
            author: UserId([2; 32]),
            at: Hlc {
                ms: 1_000_000 * u64::from(n),
                c: 0,
            },
            text: Some("привет".into()),
            edited: false,
            reply: None,
            files: if with_file { vec![file] } else { vec![] },
            reactions: vec![],
            names: vec![],
            to_me: false,
        }
    }

    impl Desk<'_> {
        fn hear(&mut self, update: Update) {
            let screen = self.screen.clone();
            VisualTestContext::from_window(self.window, self.cx).update(|window, cx| {
                screen.update(cx, |screen, cx| screen.hear(update, window, cx));
            });
            self.cx.run_until_parked();
        }

        /// How many times the messages were drawn meanwhile, whoever has asked
        /// for it.
        fn wait(&mut self, ms: u64) -> usize {
            // It goes away by the real clock, so on a slow computer its frames
            // would be taken for ours.
            self.cx.update(|cx| {
                let bar = &mut Theme::global_mut(cx).scrollbar;
                let at_once = ScrollbarMotion::default().with_idle(Duration::ZERO);
                *bar = bar.clone().with_motion(at_once.with_exit(Duration::ZERO));
            });
            let drawn = |desk: &Self| desk.screen.read_with(desk.cx, |screen, _| screen.drawn);
            let before = drawn(self);
            for _ in 0..ms / 10 {
                self.cx.executor().advance_clock(Duration::from_millis(10));
                self.cx.run_until_parked();
                VisualTestContext::from_window(self.window, self.cx)
                    .update(|window, cx| window.simulate_next_frame(cx));
                self.cx.run_until_parked();
            }
            drawn(self) - before
        }

        fn way(&mut self) -> Way {
            let screen = self.screen.clone();
            self.cx.update(|cx| {
                screen.update(cx, |screen, cx| {
                    let file = message(0, true).files.remove(0);
                    screen.way(&file, cx)
                })
            })
        }

        /// Messages alone, without the cursor that blinks in the field.
        fn rests(&mut self) -> bool {
            self.wait(1000) <= 3
        }
    }

    #[gpui_kit::test]
    fn file_is_carried_and_comes_to_rest(cx: &mut TestAppContext) {
        let mut desk = desk(cx);
        assert_eq!(desk.way().done, 0.);
        desk.hear(Update::Files(vec![(FILE, Delivery::Coming(500))]));
        let mut before = 0.;
        for _ in 0..20 {
            assert!(desk.wait(100) >= 2, "it stands");
            let way = desk.way();
            assert!(way.done >= before && way.done - before < 0.2, "it jumps");
            assert!(way.hop == 0.);
            before = way.done;
        }
        assert!((before - 0.5).abs() < 0.01, "{before}");

        desk.hear(Update::Files(vec![(FILE, Delivery::Here)]));
        let mut highest: f32 = 0.;
        for _ in 0..100 {
            desk.wait(10);
            let way = desk.way();
            assert!(way.done >= before && way.done - before < 0.2, "it jumps");
            before = way.done;
            highest = highest.max(way.hop);
        }
        assert!((8. ..=10.).contains(&highest), "{highest}");
        let way = desk.way();
        assert_eq!((way.done, way.step, way.hop), (1., 0., 0.));
        assert!(desk.rests());
    }

    #[gpui_kit::test]
    fn file_out_of_sight_costs_nothing(cx: &mut TestAppContext) {
        let mut desk = desk(cx);
        assert!(!desk.rests());
        let screen = desk.screen.clone();
        desk.cx.update(|cx| {
            let rows = screen.read(cx).rows.clone();
            rows.update(cx, |rows, cx| rows.scroll_to_item(0, cx));
        });
        desk.wait(1000);
        assert!(desk.rests());
        desk.hear(Update::Files(vec![(FILE, Delivery::Here)]));
        assert!(desk.rests(), "nobody sees it hop");
    }

    #[gpui_kit::test]
    fn nothing_is_carried_when_asked_not_to(cx: &mut TestAppContext) {
        let mut desk = desk(cx);
        desk.cx
            .update(|cx| look::change(cx, |taste| taste.motion = Motion::Still));
        // The window does it in the whole program.
        let landscape = desk
            .screen
            .read_with(desk.cx, |screen, _| screen.landscape.clone());
        desk.cx.update(|cx| {
            landscape.update(cx, |landscape, cx| landscape.pace(Motion::Still, cx));
        });
        desk.wait(100);
        assert!(desk.rests());
        desk.hear(Update::Files(vec![(FILE, Delivery::Coming(700))]));
        assert!(desk.rests());
        let way = desk.way();
        assert_eq!((way.done, way.step), (0.7, 0.));
        desk.hear(Update::Files(vec![(FILE, Delivery::Here)]));
        assert!(desk.rests());
        assert_eq!(desk.way().done, 1.);
    }

    #[test]
    fn empty_file_has_a_share_too() {
        assert_eq!(share(0, 0), 0.);
        assert_eq!(share(5, 3), 1.);
        assert_eq!(share(u64::MAX, u64::MAX), 1.);
    }
}
