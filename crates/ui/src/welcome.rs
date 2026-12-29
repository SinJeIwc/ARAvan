//! The first screen: create a group, join one or come back to it.

use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{ActiveTheme as _, Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FontWeight, SharedString, Subscription, Window, div,
};
use tokio::sync::mpsc::UnboundedSender;

use crate::board;
use crate::controls::Choice;
use crate::hint::hint;
use crate::link::{Command, Others};
use crate::look::face::{drawn, face};
use crate::look::{self, Look, dp, gives_way};
use crate::scene::{Badge, Landscape};
use crate::words::{self, welcome as say};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Create,
    Join,
    Recover,
}

pub struct Welcome {
    commands: UnboundedSender<Command>,
    badge: Entity<Badge>,
    way: Option<Way>,
    group: Entity<InputState>,
    name: Entity<InputState>,
    link: Entity<InputState>,
    phrase: Entity<TextareaState>,
    /// What has become of the old computer. Nobody but the person knows, so
    /// nothing is chosen for them.
    others: Option<Others>,
    autostart: bool,
    waiting: bool,
    /// There is a group on this computer, although the person has left its
    /// screen.
    has_group: bool,
    trouble: Option<SharedString>,
    _typing: Vec<Subscription>,
}

impl Welcome {
    pub fn new(
        commands: UnboundedSender<Command>,
        landscape: Entity<Landscape>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Welcome {
        let mut field = |example| cx.new(|cx| InputState::new(window, cx).placeholder(example));
        let (group, name) = (field(say::GROUP_EXAMPLE), field(say::NAME_EXAMPLE));
        for field in [&group, &name] {
            field.update(cx, |field, cx| field.set_validator(board::fits, cx));
        }
        let mut field = |example| cx.new(|cx| InputState::new(window, cx).placeholder(example));
        let link = field("aravan://…");
        let phrase = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(say::PHRASE_EXAMPLE)
                .auto_grow(3, 5)
                .submit_on_enter(true)
        });
        let mut typing: Vec<_> = [&group, &name, &link]
            .map(|field| cx.subscribe_in(field, window, |this, _, e, w, cx| this.typed(e, w, cx)))
            .into();
        typing.push(cx.subscribe_in(&phrase, window, |this, _, e, w, cx| this.typed(e, w, cx)));
        Welcome {
            commands,
            badge: cx.new(|cx| Badge::large(landscape, cx)),
            way: None,
            group,
            name,
            link,
            phrase,
            others: None,
            autostart: true,
            waiting: false,
            has_group: false,
            trouble: None,
            _typing: typing,
        }
    }

    pub fn wait(&mut self, cx: &mut Context<Self>) {
        self.waiting = true;
        self.trouble = None;
        cx.notify();
    }

    pub fn stop(&mut self, trouble: Option<String>, has_group: bool, cx: &mut Context<Self>) {
        (self.waiting, self.has_group) = (false, has_group);
        self.trouble = trouble.map(Into::into);
        cx.notify();
    }

    fn typed(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { .. } => self.go_on(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    fn choose(&mut self, way: Option<Way>, window: &mut Window, cx: &mut Context<Self>) {
        self.way = way;
        self.trouble = None;
        self.focus_empty(window, cx);
        cx.notify();
    }

    /// `true` if there was an empty field to go to.
    fn focus_empty(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let empty = |field: &Entity<InputState>, cx: &App| field.read(cx).value().trim().is_empty();
        let fields = match self.way {
            None => return false,
            Some(Way::Create) => [&self.group, &self.name].to_vec(),
            Some(Way::Join) => [&self.link, &self.name].to_vec(),
            Some(Way::Recover) => [&self.link].to_vec(),
        };
        if self.way == Some(Way::Recover) && self.phrase.read(cx).value().trim().is_empty() {
            self.phrase.update(cx, |field, cx| field.focus(window, cx));
            return true;
        }
        let Some(field) = fields.into_iter().find(|field| empty(field, cx)) else {
            return false;
        };
        field.update(cx, |field, cx| field.focus(window, cx));
        true
    }

    fn command(&self, cx: &App) -> Option<Command> {
        let filled = |text: SharedString| Some(text.trim().to_string()).filter(|t| !t.is_empty());
        let field = |field: &Entity<InputState>| filled(field.read(cx).value());
        Some(match self.way? {
            Way::Create => Command::Create {
                group: field(&self.group)?,
                name: field(&self.name)?,
            },
            Way::Join => Command::Join {
                link: field(&self.link)?,
                name: field(&self.name)?,
            },
            Way::Recover => Command::Recover {
                phrase: filled(self.phrase.read(cx).value())?,
                link: field(&self.link)?,
                others: self.others?,
            },
        })
    }

    fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.waiting || self.focus_empty(window, cx) {
            return;
        }
        if let Some(command) = self.command(cx) {
            let _ = self.commands.send(Command::Autostart(self.autostart));
            let _ = self.commands.send(command);
            self.wait(cx);
        }
    }

    fn ways(&self, cx: &mut Context<Self>) -> Div {
        let way = |id: &'static str, label: &'static str, way, cx: &mut Context<Self>| {
            submit(id, label).on_click(
                cx.listener(move |this, _, window, cx| this.choose(Some(way), window, cx)),
            )
        };
        // The friends who are about to come.
        let friends = h_flex().children(["fox", "robot", "melon", "moon", "cat"].map(|name| {
            face(drawn(name), 58.)
                .mr(dp(-10.))
                .border_3()
                .border_color(cx.theme().background)
        }));
        let back = self.has_group.then(|| {
            Button::new("go-back")
                .active(gives_way)
                .ghost()
                .icon(IconName::ArrowLeft)
                .label(say::GO_BACK)
                .loading(self.waiting)
                .on_click(cx.listener(|this, _, _, cx| {
                    let _ = this.commands.send(Command::GoBack);
                    this.wait(cx);
                }))
        });
        v_flex()
            .items_start()
            .gap(dp(24.))
            .children(back.map(|back| div().ml(dp(-12.)).mb(dp(-6.)).child(back)))
            .child(friends)
            .child(title(say::HELLO, say::ABOUT, cx))
            .child(
                v_flex()
                    .w_full()
                    .gap(dp(10.))
                    .child(way("create", say::CREATE, Way::Create, cx).primary())
                    .child(way("join", say::JOIN, Way::Join, cx).secondary())
                    .child(way("recover", say::RECOVER, Way::Recover, cx).ghost()),
            )
    }

    fn others(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let this = cx.weak_entity();
        let choose = move |others, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if !this.waiting {
                    this.others = others;
                    cx.notify();
                }
            });
        };
        let all = [Others::Kept, Others::Gone];
        let name = |others: Option<Others>| others.map_or("", |others| say::others(others)[0]);
        let items = all.map(Some);
        let answers = Choice::new("others", say::OTHERS, self.others, items, name, choose);
        let abouts = all.map(|others| say::others(others)[1]);
        labelled(say::OTHERS, answers.answers(abouts, window, cx), cx).into_any_element()
    }

    fn form(&self, way: Way, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (heading, about, go) = match way {
            Way::Create => (say::CREATE, say::CREATE_ABOUT, say::DO_CREATE),
            Way::Join => (say::JOIN, say::JOIN_ABOUT, say::DO_JOIN),
            Way::Recover => (say::RECOVER, say::RECOVER_ABOUT, say::DO_JOIN),
        };
        let others = (way == Way::Recover).then(|| self.others(window, cx));
        let waiting = self.waiting;
        let field = |id: &'static str, label: &'static str, state: &Entity<InputState>| {
            let input = Input::new(state)
                .id(id)
                .aria_label(label)
                .disabled(waiting)
                .large()
                .h(dp(44.));
            labelled(label, input, cx)
        };
        let phrase = || {
            let input = Textarea::new(&self.phrase)
                .aria_label(say::PHRASE)
                .disabled(waiting)
                .large();
            labelled(say::PHRASE, input, cx)
        };
        // It stands on the line of the label.
        let where_link = || {
            let where_link = hint("where-link", say::WHERE_LINK, say::WHERE_LINK_ABOUT, cx);
            div().absolute().top(dp(-5.)).right_0().child(where_link)
        };
        let fields = v_flex().w_full().gap(dp(16.));
        let fields = match way {
            Way::Create => fields
                .child(field("group", say::GROUP, &self.group))
                .child(field("name", say::NAME, &self.name)),
            Way::Join => fields
                .child(field("link", say::LINK, &self.link))
                .child(field("name", say::NAME, &self.name)),
            Way::Recover => fields
                .child(phrase())
                .child(
                    div()
                        .relative()
                        .child(field("link", say::LINK, &self.link))
                        .child(where_link()),
                )
                .children(others),
        };
        let faint = cx.theme().faint();
        let autostart = v_flex()
            .gap(dp(4.))
            .child(
                Checkbox::new("autostart")
                    .label(words::AUTOSTART)
                    .checked(self.autostart)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.autostart = *on;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .pl(dp(26.))
                    .text_size(dp(13.))
                    .text_color(faint)
                    .child(say::AUTOSTART_ABOUT),
            );
        let back = Button::new("back")
            .active(gives_way)
            .ghost()
            .icon(IconName::ArrowLeft)
            .tooltip(say::BACK)
            .disabled(waiting)
            .on_click(cx.listener(|this, _, window, cx| this.choose(None, window, cx)));
        let ready = self.command(cx).is_some();
        let gives_up = (self.has_group && way != Way::Recover).then(|| {
            div()
                .id("gives-up")
                .test_support()
                .aria_label(say::GIVES_UP)
                .text_size(dp(14.))
                .line_height(dp(21.))
                .text_color(cx.theme().muted_foreground)
                .child(say::GIVES_UP)
        });
        v_flex()
            .items_start()
            .gap(dp(22.))
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap(dp(10.))
                    .child(back)
                    .child(title(heading, about, cx)),
            )
            .child(fields)
            .child(autostart)
            .children(gives_up)
            .child(
                submit(
                    "go",
                    if waiting && way != Way::Create {
                        say::SEARCHING
                    } else {
                        go
                    },
                )
                .primary()
                .loading(waiting)
                .disabled(!ready)
                .on_click(cx.listener(|this, _, window, cx| this.go_on(window, cx))),
            )
    }

    fn trouble(&self, cx: &App) -> Option<AnyElement> {
        let trouble = self.trouble.clone()?;
        let line = div()
            .id("trouble")
            .test_support()
            .aria_label(trouble.clone())
            .w_full()
            .px(dp(14.))
            .py(dp(11.))
            .rounded(cx.theme().radius)
            .bg(cx.theme().danger.opacity(0.22))
            .child(trouble);
        Some(line.into_any_element())
    }
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inside = match self.way {
            Some(way) => self.form(way, window, cx),
            None => self.ways(cx),
        };
        // The longest of the forms would not leave room for its button.
        let badge = (self.way != Some(Way::Recover)).then(|| {
            div()
                .text_color(look::air(cx).text)
                .child(self.badge.clone())
        });
        v_flex()
            .items_center()
            .gap(dp(28.))
            .children(badge)
            .child(card(cx).child(inside.w_full()).children(self.trouble(cx)))
    }
}

/// A sheet in the middle of the window.
pub fn card(cx: &App) -> Div {
    v_flex()
        .w(dp(460.))
        .max_w_full()
        .gap(dp(20.))
        .p(dp(32.))
        .rounded(cx.theme().radius_lg)
        .bg(cx.theme().panel())
}

pub fn title(heading: &'static str, about: &'static str, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap(dp(8.))
        .child(
            div()
                .text_size(dp(26.))
                .line_height(dp(32.))
                .font_weight(FontWeight(650.))
                .child(heading),
        )
        .child(
            div()
                .line_height(dp(22.))
                .text_color(cx.theme().muted_foreground)
                .child(about),
        )
}

/// The large button at the end of a screen.
pub fn submit(id: &'static str, label: &'static str) -> Button {
    Button::new(id)
        .active(gives_way)
        .label(label)
        .h(dp(46.))
        .w_full()
        .font_weight(FontWeight(650.))
}

fn labelled(label: &'static str, field: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .w_full()
        .gap(dp(7.))
        .child(
            div()
                .text_size(dp(14.))
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(field)
}
