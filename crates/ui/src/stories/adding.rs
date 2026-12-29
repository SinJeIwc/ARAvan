//! Asks what goes where before photos are added. The program sorts them by
//! their days, and the person corrects it.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use aravan_protocol::{EventId, StoryCard, Taken};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, Entity, ExternalPaths, Focusable as _, FontWeight, ObjectFit,
    RenderImage, Role, SharedString, Subscription, Window, div, img, px,
};
use jiff::ZonedDateTime;
use jiff::civil::Date;
use tokio::sync::mpsc::UnboundedSender;

use super::arrange::{arrange, shift};
use super::when;
use crate::board::{Board, Sign, about, board, body, button, cancel, fits, foot, show};
use crate::controls::toggle;
use crate::files;
use crate::hint::hint;
use crate::link::{Chosen, Command, Shot, Where};
use crate::look::face::tile;
use crate::look::{dp, gives_way};
use crate::words::stories as say;

/// Eight tiles are as wide as the dialog.
const WIDE: f32 = 640.;
const TILE: f32 = 66.;
const APART: f32 = 8.;
const IN_ROW: usize = 8;
/// So many rows of a pile are seen until somebody asks for the rest.
const ROWS: usize = 2;
/// Of one part of the shift: days, hours and minutes.
const MOST: [i64; 3] = [3650, 23, 59];
const MINUTES: [i64; 3] = [24 * 60, 60, 1];

/// An event that is in the album already.
#[derive(Clone, PartialEq)]
pub struct Known {
    pub id: EventId,
    pub name: SharedString,
    pub days: Option<(i32, i32)>,
    /// See [`super::days::Stop::stretches`].
    pub stretches: Vec<(i32, i32)>,
}

/// Where the photos are going to.
#[derive(Clone, Default)]
pub struct Album {
    pub stories: Vec<Known>,
    pub may_make: bool,
    /// Everything goes into it, whatever its days are.
    pub into: Option<EventId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum To {
    Story(EventId),
    /// See [`New::key`].
    New(usize),
    Nowhere,
}

/// An event that is made together with the batch.
struct New {
    key: usize,
    name: Entity<InputState>,
    _typing: Subscription,
}

struct Held {
    shot: Shot,
    face: Option<Arc<RenderImage>>,
    to: To,
    /// The person has decided that, and the program does not touch it.
    is_sent: bool,
    /// What the person has said about it. The clock of the camera has nothing
    /// to do with that.
    said: Option<Taken>,
}

/// Photos on their way to one place, one after another.
struct Pile {
    to: To,
    shots: Vec<usize>,
}

/// What is being carried with the mouse.
struct Carried(Vec<u64>);

struct Ghost {
    face: Option<Arc<RenderImage>>,
    count: usize,
}

pub struct Sorting {
    commands: UnboundedSender<Command>,
    album: Album,
    held: Vec<Held>,
    /// Why some of the files cannot go there.
    troubles: Vec<SharedString>,
    left: usize,
    new: Vec<New>,
    keys: usize,
    chosen: HashSet<u64>,
    whole: HashSet<To>,
    /// Days, hours and minutes.
    shift: [i64; 3],
    is_shifted: bool,
    wash: bool,
    /// The person has touched the switch.
    is_wash_said: bool,
    date: Entity<InputState>,
    _typing: Subscription,
}

impl Sorting {
    pub fn ask(
        commands: UnboundedSender<Command>,
        album: Album,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Sorting> {
        let sorting = cx.new(|cx| {
            let date = cx.new(|cx| InputState::new(window, cx).placeholder(say::TAKEN_EXAMPLE));
            let typing = cx.subscribe(&date, |_, _, event, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            });
            cx.on_release(|this: &mut Sorting, cx| {
                let faces = this.held.drain(..).filter_map(|held| held.face);
                faces.for_each(|face| cx.drop_image(face, None));
            })
            .detach();
            Sorting {
                commands: commands.clone(),
                album,
                held: vec![],
                troubles: vec![],
                left: 0,
                new: vec![],
                keys: 0,
                chosen: HashSet::new(),
                whole: HashSet::new(),
                shift: [0; 3],
                is_shifted: false,
                wash: true,
                is_wash_said: false,
                date,
                _typing: typing,
            }
        });
        let _ = commands.send(Command::AskSpace);
        let gone = move |_: &mut App| {
            let _ = commands.send(Command::ForgetShots);
        };
        show(sorting.clone(), gone, window, cx);
        sorting
    }

    /// Something has changed there while the person is choosing.
    pub fn retell(&mut self, album: Album, window: &mut Window, cx: &mut Context<Self>) {
        let is_same = self.album.stories == album.stories && self.album.may_make == album.may_make;
        if is_same {
            return;
        }
        let into = self.album.into;
        let is_there = |story| album.stories.iter().any(|known| known.id == story);
        for held in &mut self.held {
            if let To::Story(story) = held.to {
                held.is_sent &= is_there(story);
            }
        }
        self.album = Album {
            into: into.filter(|story| is_there(*story)),
            ..album
        };
        self.sort(window, cx);
    }

    /// Whether the place is taken out, as long as the person has not said it.
    pub fn washes(&mut self, wash: bool, cx: &mut Context<Self>) {
        if !self.is_wash_said {
            self.wash = wash;
            cx.notify();
        }
    }

    pub fn examine(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let _ = self.commands.send(Command::Examine(files));
        cx.notify();
    }

    pub fn come(
        &mut self,
        shots: &[Shot],
        left: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.left = left;
        let mut previews = vec![];
        for shot in shots {
            if let Some(why) = &shot.trouble {
                self.troubles.push(why.clone().into());
                continue;
            }
            if let Some(preview) = &shot.preview {
                previews.push((shot.id, preview.clone()));
            }
            self.held.push(Held {
                shot: shot.clone(),
                face: None,
                to: To::Nowhere,
                is_sent: false,
                said: None,
            });
        }
        if !previews.is_empty() {
            self.unpack(previews, cx);
        }
        self.sort(window, cx);
    }

    fn unpack(&self, previews: Vec<(u64, Arc<[u8]>)>, cx: &mut Context<Self>) {
        let faces = cx.background_executor().spawn(async move {
            let faces = previews.into_iter();
            let faces = faces.filter_map(|(id, bytes)| Some((id, tile(&bytes)?)));
            faces.collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let faces = faces.await;
            let _ = this.update(cx, |this, cx| {
                for (id, face) in faces {
                    match this.held.iter_mut().find(|held| held.shot.id == id) {
                        Some(held) => held.face = Some(face),
                        None => cx.drop_image(face, None),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---------- what goes where ----------

    fn taken(&self, held: &Held) -> Taken {
        let minutes = { self.shift.iter().zip(MINUTES) }
            .map(|(part, minutes)| part * minutes)
            .sum();
        held.said.unwrap_or_else(|| shift(held.shot.taken, minutes))
    }

    /// Finds a place for all that the person has not sent anywhere.
    fn sort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let free = (0..self.held.len()).filter(|n| !self.held[*n].is_sent);
        let free: Vec<_> = free.collect();
        match self.album.into {
            Some(story) => {
                for n in free {
                    self.held[n].to = To::Story(story);
                }
            }
            None => self.sort_by_days(&free, window, cx),
        }
        let held = &self.held;
        let is_used = |new: &New| held.iter().any(|held| held.to == To::New(new.key));
        self.new.retain(is_used);
        for pile in self.piles() {
            if let Some(new) = self.new.iter().find(|new| To::New(new.key) == pile.to) {
                let words = say::name_it(&self.usual_name(&pile.shots));
                new.name
                    .update(cx, |name, cx| name.set_placeholder(words, window, cx));
            }
        }
        cx.notify();
    }

    fn sort_by_days(&mut self, free: &[usize], window: &mut Window, cx: &mut Context<Self>) {
        let taken = free.iter().map(|n| self.taken(&self.held[*n]));
        let taken: Vec<_> = taken.collect();
        let spans = { self.album.stories.iter() }.flat_map(|known| {
            let stretches = known.stretches.iter();
            stretches.map(|(first, last)| (known.id, *first, *last))
        });
        let spans: Vec<_> = spans.collect();
        let mut used = HashSet::new();
        for pile in arrange(&taken, &spans) {
            let shots: Vec<_> = pile.shots.into_iter().map(|n| free[n]).collect();
            let to = match pile.place {
                Where::Story(story) => To::Story(story),
                Where::New(_) if self.album.may_make => {
                    // It may have a name already.
                    let before = shots.iter().filter_map(|n| match self.held[*n].to {
                        To::New(key) => Some(key),
                        _ => None,
                    });
                    let known = before.into_iter().find(|key| !used.contains(key));
                    let key = known.unwrap_or_else(|| self.make(window, cx));
                    used.insert(key);
                    To::New(key)
                }
                _ => To::Nowhere,
            };
            for n in shots {
                self.held[n].to = to;
            }
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let name = cx.new(|cx| InputState::new(window, cx).validate(fits));
        let typing = cx.subscribe(&name, |_, _, event, cx| {
            if let InputEvent::Change = event {
                cx.notify();
            }
        });
        self.keys += 1;
        self.new.push(New {
            key: self.keys,
            name,
            _typing: typing,
        });
        self.keys
    }

    /// `None` is a new event.
    fn send(&mut self, shots: &[u64], to: Option<To>, window: &mut Window, cx: &mut Context<Self>) {
        let to = to.unwrap_or_else(|| To::New(self.make(window, cx)));
        for held in &mut self.held {
            if shots.contains(&held.shot.id) {
                (held.to, held.is_sent) = (to, true);
                self.chosen.remove(&held.shot.id);
            }
        }
        self.sort(window, cx);
    }

    /// The last one goes to «Без события».
    fn piles(&self) -> Vec<Pile> {
        let mut order: Vec<_> = (0..self.held.len()).collect();
        order.sort_by_key(|n| when::second(self.taken(&self.held[*n])));
        let mut piles: Vec<Pile> = vec![];
        for n in order {
            let to = self.held[n].to;
            match piles.iter_mut().find(|pile| pile.to == to) {
                Some(pile) => pile.shots.push(n),
                None => piles.push(Pile { to, shots: vec![n] }),
            }
        }
        piles.sort_by_key(|pile| pile.to == To::Nowhere);
        piles
    }

    /// The first day and the last one.
    fn days(&self, shots: &[usize]) -> Option<(Date, Date)> {
        let days = shots
            .iter()
            .filter_map(|n| self.taken(&self.held[*n]).day());
        let days: Vec<_> = days.collect();
        let first = when::date_of(*days.iter().min()?)?;
        Some((first, when::date_of(*days.iter().max()?)?))
    }

    /// What the person has written, or the days: it stays for ever, so the year
    /// is there as well.
    fn name_of(&self, new: usize, shots: &[usize], cx: &App) -> String {
        let new = self.new.iter().find(|it| it.key == new);
        let written = new.map(|new| new.name.read(cx).value().trim().to_string());
        let written = written.filter(|name| !name.is_empty());
        written.unwrap_or_else(|| self.usual_name(shots))
    }

    fn usual_name(&self, shots: &[usize]) -> String {
        let days = self.days(shots).map(|days| when::span(days, Date::ZERO));
        days.unwrap_or_else(|| say::NEW_EVENT.into())
    }

    // ---------- what is chosen ----------

    fn choose(&mut self, shot: u64, window: &mut Window, cx: &mut Context<Self>) {
        if !self.chosen.remove(&shot) {
            self.chosen.insert(shot);
        }
        let chosen = self
            .held
            .iter()
            .filter(|it| self.chosen.contains(&it.shot.id));
        let mut taken: Vec<_> = chosen.map(|it| when::written(self.taken(it))).collect();
        taken.dedup();
        let date = match &taken[..] {
            [same] => same.clone(),
            _ => String::new(),
        };
        self.date
            .update(cx, |field, cx| field.set_value(date, window, cx));
        cx.notify();
    }

    fn leave_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = std::mem::take(&mut self.chosen);
        let out = self.held.extract_if(.., |it| chosen.contains(&it.shot.id));
        for held in out {
            if let Some(face) = held.face {
                cx.defer(move |cx| cx.drop_image(face, None));
            }
        }
        self.sort(window, cx);
    }

    fn wanted_date(&self, cx: &App) -> Option<Taken> {
        when::parse(&self.date.read(cx).value(), ZonedDateTime::now().date())
    }

    fn set_date(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(taken) = self.wanted_date(cx) else {
            return;
        };
        for held in &mut self.held {
            if self.chosen.remove(&held.shot.id) {
                held.said = Some(taken);
            }
        }
        self.sort(window, cx);
    }

    fn turn_clock(&mut self, part: usize, by: i64, window: &mut Window, cx: &mut Context<Self>) {
        let most = MOST[part];
        self.shift[part] = (self.shift[part] + by).clamp(-most, most);
        self.sort(window, cx);
    }

    // ---------- the end ----------

    fn is_ready(&self) -> bool {
        self.left == 0 && !self.held.is_empty()
    }

    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_ready() {
            return;
        }
        let (mut stories, mut shots) = (vec![], vec![]);
        for pile in self.piles() {
            let to = match pile.to {
                To::Story(story) => Where::Story(story),
                To::Nowhere => Where::Nowhere,
                To::New(key) => {
                    stories.push(StoryCard {
                        name: self.name_of(key, &pile.shots, cx),
                        ..StoryCard::default()
                    });
                    Where::New(stories.len() - 1)
                }
            };
            shots.extend(pile.shots.into_iter().map(|n| Chosen {
                shot: self.held[n].shot.id,
                to,
                taken: self.taken(&self.held[n]),
            }));
        }
        window.close_dialog(cx);
        let _ = self.commands.send(Command::AddShots {
            stories,
            shots,
            wash: self.wash,
        });
    }

    /// Enter in the field for a date is about the date.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_dating = self.date.focus_handle(cx).is_focused(window);
        match is_dating && !self.chosen.is_empty() {
            true => self.set_date(window, cx),
            false => self.done(window, cx),
        }
    }

    // ---------- how it looks ----------

    /// Everything these photos can be sent to. `now` is where they are.
    fn places(
        &self,
        shots: Vec<u64>,
        now: Option<To>,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
        let today = ZonedDateTime::now().date();
        let mut places: Vec<(SharedString, Option<To>)> = vec![];
        let is_new = |to: Option<To>| matches!(to, Some(To::New(_)));
        if self.album.may_make {
            places.push((say::NEW_EVENT.into(), now.filter(|_| is_new(now))));
        }
        for pile in self.piles() {
            if let To::New(key) = pile.to
                && Some(pile.to) != now
            {
                let name = self.name_of(key, &pile.shots, cx);
                places.push((name.into(), Some(pile.to)));
            }
        }
        let mut stories: Vec<_> = self.album.stories.iter().collect();
        stories.sort_by_key(|known| Reverse(known.days));
        for known in stories {
            let days = known.days.and_then(|(first, last)| {
                let days = (when::date_of(first)?, when::date_of(last)?);
                Some(when::span(days, today))
            });
            let name = match days {
                Some(days) => format!("{}, {days}", known.name).into(),
                None => known.name.clone(),
            };
            places.push((name, Some(To::Story(known.id))));
        }
        places.push((say::WITHOUT.into(), Some(To::Nowhere)));
        let this = cx.weak_entity();
        move |menu, _, _| {
            let menu = menu.max_h(px(320.)).scrollable(true);
            places.iter().cloned().fold(menu, |menu, (name, to)| {
                let (this, shots) = (this.clone(), shots.clone());
                let is_now = to.is_some() && to == now;
                let item = PopupMenuItem::new(name).checked(is_now);
                menu.item(item.on_click(move |_, window, cx| {
                    if !is_now {
                        let _ = this.update(cx, |this, cx| this.send(&shots, to, window, cx));
                    }
                }))
            })
        }
    }

    fn drop_zone(&self, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (accent, muted) = (theme.primary, theme.muted_foreground);
        let choose = cx.listener(|_, _, window, cx| {
            files::choose_many(window, cx, |this, files, _, cx| this.examine(files, cx));
        });
        div()
            .id("drop-photos")
            .role(Role::Button)
            .test_support()
            .aria_label(say::CHOOSE_FILES)
            .w_full()
            .h(dp(170.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(dp(10.))
            .rounded(theme.radius_lg)
            .border_2()
            .border_dashed()
            .border_color(theme.border)
            .text_color(muted)
            .text_center()
            .cursor_pointer()
            .hover(|zone| zone.border_color(accent))
            .drag_over::<ExternalPaths>(move |zone, _, _, _| {
                zone.border_color(accent).bg(accent.opacity(0.1))
            })
            .on_click(choose)
            .child(Icon::from(IconName::ImagePlus).size(dp(34.)))
            .child(
                v_flex()
                    .line_height(dp(22.))
                    .child(say::DROP_HERE)
                    .child(say::OR_CHOOSE),
            )
            .into_any_element()
    }

    /// More files, one by one or a whole folder.
    fn more(&self, cx: &Context<Self>) -> AnyElement {
        let folder = cx.listener(|_, _, window, cx| {
            files::choose_folder(window, cx, |this, folder, _, cx| {
                this.examine(vec![folder], cx);
            });
        });
        let files = cx.listener(|_, _, window, cx| {
            files::choose_many(window, cx, |this, files, _, cx| this.examine(files, cx));
        });
        let has_some = !self.held.is_empty();
        h_flex()
            .flex_wrap()
            .gap(dp(4.))
            .children(
                has_some.then(|| {
                    quiet("more-files", IconName::ImagePlus, say::MORE_FILES).on_click(files)
                }),
            )
            .child(quiet("folder", IconName::FolderOpen, say::WHOLE_FOLDER).on_click(folder))
            .children(self.has_dates().then(|| {
                quiet("shift", IconName::Calendar, say::SHIFT).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.is_shifted = !this.is_shifted;
                        cx.notify();
                    },
                ))
            }))
            .into_any_element()
    }

    fn has_dates(&self) -> bool {
        { self.held.iter() }.any(|held| held.shot.taken != Taken::Unknown)
    }

    fn pile(&self, at: usize, pile: &Pile, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (accent, muted) = (theme.primary, theme.muted_foreground);
        let ids: Vec<_> = pile.shots.iter().map(|n| self.held[*n].shot.id).collect();
        let name: SharedString = match pile.to {
            To::Story(story) => {
                let known = self.album.stories.iter().find(|known| known.id == story);
                known.map(|known| known.name.clone()).unwrap_or_default()
            }
            To::New(_) => say::NEW_EVENT.into(),
            To::Nowhere => say::WITHOUT.into(),
        };
        let icon = match pile.to {
            To::Story(_) => IconName::Camera,
            To::New(_) => IconName::Sparkles,
            To::Nowhere => IconName::Image,
        };
        let to = Button::new(("pile-to", at))
            .active(gives_way)
            .accessibility_label(name.clone())
            .h(dp(38.))
            .px(dp(12.))
            .child(
                h_flex()
                    .gap(dp(8.))
                    .child(Icon::from(icon).size(dp(17.)))
                    .child(
                        div()
                            .max_w(dp(250.))
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(Icon::from(IconName::ChevronDown).text_color(muted)),
            )
            .dropdown_menu_with_anchor(
                Anchor::TopLeft,
                self.places(ids.clone(), Some(pile.to), cx),
            );
        let today = ZonedDateTime::now().date();
        let days = self.days(&pile.shots).map(|days| when::span(days, today));
        let films = pile.shots.iter().filter(|n| self.held[**n].shot.plays);
        let films = films.count();
        let facts = [days, Some(say::count(pile.shots.len() - films, films))];
        let facts: Vec<_> = facts.into_iter().flatten().collect();
        let is_undated =
            { pile.shots.iter() }.any(|n| self.taken(&self.held[*n]) == Taken::Unknown);
        let why = is_undated.then(|| hint("no-date", say::WHY_NO_DATE, say::WHY_NO_DATE_ABOUT, cx));
        let title = h_flex()
            .flex_wrap()
            .gap(dp(10.))
            .child(to)
            .child(div().text_color(muted).child(facts.join(", ")))
            .children(why);
        let new = self.new.iter().find(|new| To::New(new.key) == pile.to);
        let field = new.map(|new| {
            Input::new(&new.name)
                .id(("pile-name", at))
                .aria_label(say::NAME)
                .large()
                .h(dp(44.))
        });

        let count = pile.shots.len();
        let fits = IN_ROW * ROWS;
        let is_whole = count <= fits || self.whole.contains(&pile.to);
        let shown = if is_whole { count } else { fits - 1 };
        let tiles: Vec<_> = { pile.shots[..shown].iter() }
            .map(|n| self.tile(&self.held[*n], cx))
            .collect();
        let to = pile.to;
        let more = (!is_whole).then(|| {
            Button::new(("pile-more", at))
                .active(gives_way)
                .size(dp(TILE))
                .p_0()
                .accessibility_label(say::SHOW_ALL)
                .child(format!("+{}", count - shown))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.whole.insert(to);
                    cx.notify();
                }))
        });
        let carried = cx.listener(move |this, carried: &Carried, window, cx| {
            this.send(&carried.0, Some(to), window, cx);
        });
        v_flex()
            .id(("pile", at))
            .test_support()
            .gap(dp(10.))
            .p(dp(10.))
            .mx(dp(-10.))
            .rounded(cx.theme().radius_lg)
            .drag_over::<Carried>(move |pile, _, _, _| pile.bg(accent.opacity(0.14)))
            .on_drop(carried)
            .child(title)
            .children(field)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(dp(APART))
                    .children(tiles)
                    .children(more),
            )
            .into_any_element()
    }

    fn tile(&self, held: &Held, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let id = held.shot.id;
        let today = ZonedDateTime::now().date();
        let taken = when::moment(self.taken(held), today);
        let taken = taken.unwrap_or_else(|| say::UNDATED.into());
        let label = SharedString::from(format!("{}, {taken}", held.shot.name));
        let is_chosen = self.chosen.contains(&id);
        let (accent, on_accent) = (theme.primary, theme.primary_foreground);
        let carried = match is_chosen {
            true => self.chosen.iter().copied().collect(),
            false => vec![id],
        };
        let ghost = (held.face.clone(), carried.len());
        let radius = theme.radius;
        let sign = |icon| Icon::from(icon).size(dp(14.));
        let film = held.shot.plays.then(|| {
            div()
                .absolute()
                .left(dp(4.))
                .bottom(dp(4.))
                .p(dp(3.))
                .rounded(dp(6.))
                .bg(crate::look::plate())
                .text_color(gpui_kit::white())
                .child(sign(IconName::Film))
        });
        let mark = is_chosen.then(|| {
            div()
                .absolute()
                .right(dp(4.))
                .top(dp(4.))
                .p(dp(2.))
                .rounded_full()
                .bg(accent)
                .text_color(on_accent)
                .child(sign(IconName::Check))
        });
        let face = held.face.clone().map(|face| {
            img(face)
                .size_full()
                .object_fit(ObjectFit::Cover)
                .rounded(radius)
        });
        div()
            .id(("shot", id as usize))
            .role(Role::Button)
            .test_support()
            .aria_label(label.clone())
            .aria_selected(is_chosen)
            .relative()
            .flex_none()
            .size(dp(TILE))
            .rounded(radius)
            .bg(theme.muted)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, window, cx| this.choose(id, window, cx)))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_drag(Carried(carried), move |_, _, _, cx| {
                let (face, count) = ghost.clone();
                cx.new(|_| Ghost { face, count })
            })
            .children(face)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(radius)
                    .border(px(if is_chosen { 3. } else { 0. }))
                    .border_color(accent),
            )
            .children(film)
            .children(mark)
            .into_any_element()
    }

    /// What can be done with those that are chosen.
    fn chosen_bar(&self, cx: &Context<Self>) -> AnyElement {
        let words = SharedString::from(say::chosen(self.chosen.len()));
        let shots = self.chosen.iter().copied().collect();
        let to = button("chosen-to")
            .h(dp(38.))
            .label(say::SEND_TO)
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::BottomLeft, self.places(shots, None, cx));
        let date = Input::new(&self.date)
            .id("chosen-date")
            .aria_label(say::TAKEN)
            .large()
            .h(dp(38.));
        let set = button("chosen-dated")
            .h(dp(38.))
            .px(dp(10.))
            .label(say::SET_DATE)
            .disabled(self.wanted_date(cx).is_none())
            .on_click(cx.listener(|this, _, window, cx| this.set_date(window, cx)));
        let out = button("chosen-out")
            .h(dp(38.))
            .px(dp(8.))
            .ghost()
            .label(say::LEAVE_OUT)
            .on_click(cx.listener(|this, _, window, cx| this.leave_out(window, cx)));
        h_flex()
            .id("chosen")
            .test_support()
            .aria_label(words.clone())
            .flex_wrap()
            .gap(dp(8.))
            .px(dp(24.))
            .pt(dp(10.))
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(words),
            )
            .child(to)
            .child(div().w(dp(158.)).child(date))
            .child(set)
            .child(out)
            .into_any_element()
    }

    /// Days, hours and minutes, each with a button on both sides.
    fn clock(&self, cx: &Context<Self>) -> AnyElement {
        let parts = (0..self.shift.len()).map(|part| {
            let turn = |id: &'static str, icon, words, by| {
                Button::new((id, part))
                    .active(gives_way)
                    .size(dp(34.))
                    .p_0()
                    .rounded_full()
                    .accessibility_label(words)
                    .child(Icon::from(icon).size(dp(16.)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.turn_clock(part, by, window, cx);
                    }))
            };
            h_flex()
                .gap(dp(4.))
                .child(turn(
                    "shift-less",
                    IconName::Minus,
                    say::EARLIER_BY[part],
                    -1,
                ))
                .child(
                    div()
                        .min_w(dp(74.))
                        .text_center()
                        .child(say::shifted(part, self.shift[part])),
                )
                .child(turn("shift-more", IconName::Plus, say::LATER_BY[part], 1))
        });
        let parts: Vec<_> = parts.collect();
        let first = { self.held.iter() }
            .map(|held| self.taken(held))
            .filter(|taken| *taken != Taken::Unknown)
            .min_by_key(|taken| when::second(*taken));
        let today = ZonedDateTime::now().date();
        let first = first.and_then(|taken| when::moment(taken, today));
        let told = first.map(|first| {
            let words = SharedString::from(say::first_is_now(&first));
            div()
                .id("shift-told")
                .test_support()
                .aria_label(words.clone())
                .text_color(cx.theme().muted_foreground)
                .child(words)
        });
        v_flex()
            .gap(dp(10.))
            .child(about(say::SHIFT_ABOUT, cx))
            .child(h_flex().flex_wrap().gap(dp(16.)).children(parts))
            .children(told)
            .into_any_element()
    }

    /// Not everything that was chosen is a photo.
    fn lost(&self, cx: &App) -> Option<AnyElement> {
        const SAID: usize = 3;
        let muted = cx.theme().muted_foreground;
        let more = self.troubles.len().saturating_sub(SAID);
        let lines = self.troubles.iter().take(SAID).cloned();
        let lines = lines.chain((more > 0).then(|| say::and_more_files(more).into()));
        let lines = lines.map(|line: SharedString| {
            let label = line.clone();
            div()
                .id(line.clone())
                .test_support()
                .aria_label(label)
                .child(line)
        });
        let lines: Vec<_> = lines.collect();
        (!lines.is_empty()).then(|| {
            h_flex()
                .items_start()
                .gap(dp(10.))
                .line_height(dp(22.))
                .text_color(muted)
                .child(Icon::from(IconName::TriangleAlert).mt(dp(3.)).size(dp(17.)))
                .child(v_flex().min_w_0().children(lines))
                .into_any_element()
        })
    }
}

fn quiet(id: &'static str, icon: IconName, words: &'static str) -> Button {
    let button = button(id).h(dp(36.)).px(dp(10.)).ghost();
    button.icon(icon).label(words)
}

impl Board for Sorting {
    fn board(&mut self, dialog: Dialog, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let sign = Sign {
            icon: IconName::ImagePlus,
            name: Some(say::ADD.into()),
            bad: false,
        };
        let piles = self.piles();
        let piles = piles.iter().enumerate();
        let piles: Vec<_> = piles.map(|(at, pile)| self.pile(at, pile, cx)).collect();
        let has_some = !piles.is_empty();
        let into = self.album.into.and_then(|story| {
            let known = self.album.stories.iter().find(|known| known.id == story)?;
            Some(say::all_go_into(&known.name))
        });
        let lead = match (into, has_some) {
            (Some(into), _) => into,
            (None, true) => say::SORTED.into(),
            (None, false) => say::ADD_ABOUT.into(),
        };
        let wash = has_some.then(|| {
            let turn = cx.listener(|this, on: &bool, _, cx| {
                (this.wash, this.is_wash_said) = (*on, true);
                cx.notify();
            });
            let more = hint("about-wash", say::WASH, say::WASH_ABOUT, cx);
            toggle(
                "wash",
                say::WASH,
                Some(more),
                self.wash,
                Some(move |on, window: &mut Window, cx: &mut App| turn(&on, window, cx)),
                cx,
            )
        });
        let films = self.held.iter().filter(|held| held.shot.plays).count();
        let act = match (self.left, self.held.len()) {
            (0, 0) => say::ADD.to_string(),
            (0, all) => say::add(all - films, films),
            (left, _) => say::still_looking(left),
        };
        let drop = cx.listener(|this, files: &ExternalPaths, _, cx| {
            this.examine(files.paths().to_vec(), cx);
        });
        let inside = body()
            .id("batch")
            .on_drop(drop)
            .child(about(lead, cx))
            .children((!has_some && self.left == 0).then(|| self.drop_zone(cx)))
            .child(self.more(cx))
            .children((self.is_shifted && self.has_dates()).then(|| self.clock(cx)))
            .children(self.lost(cx))
            .children(piles)
            .children(wash);
        let buttons = foot().child(cancel()).child(
            button("done")
                .primary()
                .label(act)
                .disabled(!self.is_ready())
                .on_click(cx.listener(|this, _, window, cx| this.done(window, cx))),
        );
        let chosen = (!self.chosen.is_empty()).then(|| self.chosen_bar(cx));
        let entered = cx.listener(|this, (): &(), window, cx| this.enter(window, cx));
        board(dialog, WIDE, sign, window, cx)
            // A click beside it would throw all of this away.
            .overlay_closable(false)
            .on_ok(move |_, window, cx| {
                entered(&(), window, cx);
                false
            })
            .child(inside)
            .footer(v_flex().children(chosen).child(buttons))
    }
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let face = self.face.clone();
        let face = face.map(|face| img(face).size_full().rounded(theme.radius));
        let count = (self.count > 1).then(|| {
            div()
                .absolute()
                .right(dp(-6.))
                .top(dp(-6.))
                .px(dp(7.))
                .rounded_full()
                .bg(theme.primary)
                .text_color(theme.primary_foreground)
                .child(self.count.to_string())
        });
        div()
            .relative()
            .size(dp(TILE))
            .rounded(theme.radius)
            .bg(theme.muted)
            .opacity(0.9)
            .shadow_lg()
            .children(face)
            .children(count)
    }
}
