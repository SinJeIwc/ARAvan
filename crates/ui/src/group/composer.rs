//! The field at the bottom: new messages, replies and corrections.

use std::collections::HashMap;

use aravan_protocol::{ChannelId, EventId, MAX_ATTACHMENTS};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{
    Escape, IndentInline, InputEvent, MoveDown, MoveUp, Textarea, TextareaState,
};
use gpui_kit::component::{ActiveTheme as _, Disableable, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Window, div};

use super::GroupScreen;
use super::calling::Calling;
use super::enclose::Attachment;
use super::moments::Moment;
use super::reactions::Choosing;
use crate::link::Command;
use crate::look::{Look, dp, gives_way};
use crate::words;
use crate::words::group as say;

pub struct Composer {
    field: Entity<TextareaState>,
    purpose: Purpose,
    /// They go with the next message, and stay while another is corrected.
    pub files: Vec<Attachment>,
    /// What was not finished in other channels.
    drafts: HashMap<ChannelId, Draft>,
    /// Messages that may still come back.
    sending: HashMap<u64, (ChannelId, Draft)>,
    next: u64,
    trouble: Option<SharedString>,
    pub calling: Calling,
}

#[derive(Default)]
struct Draft {
    text: String,
    purpose: Purpose,
    files: Vec<Attachment>,
}

impl Draft {
    /// Together with what has been written since.
    fn before(mut self, written: String, mut files: Vec<Attachment>) -> Draft {
        match &mut self.purpose {
            Purpose::Edit { aside, .. } => *aside = written,
            _ if written.trim().is_empty() => {}
            _ if self.text.is_empty() => self.text = written,
            _ => self.text = format!("{}\n{written}", self.text),
        }
        self.files.append(&mut files);
        self
    }
}

#[derive(Default, Clone, PartialEq)]
enum Purpose {
    #[default]
    Say,
    Reply(EventId),
    Edit {
        id: EventId,
        /// What was in the field before.
        aside: String,
    },
}

impl Composer {
    pub fn new(window: &mut Window, cx: &mut Context<GroupScreen>) -> Composer {
        let field = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
        });
        Composer {
            field,
            purpose: Purpose::Say,
            files: vec![],
            drafts: HashMap::new(),
            sending: HashMap::new(),
            next: 0,
            trouble: None,
            calling: Calling::default(),
        }
    }

    pub fn field(&self) -> &Entity<TextareaState> {
        &self.field
    }

    pub fn sent(&mut self, draft: u64) {
        self.sending.remove(&draft);
    }

    pub fn is_editing(&self) -> bool {
        matches!(self.purpose, Purpose::Edit { .. })
    }

    /// Of a channel that is not open.
    pub fn files_of(&mut self, channel: ChannelId) -> &mut Vec<Attachment> {
        &mut self.drafts.entry(channel).or_default().files
    }

    pub fn all_files(&mut self) -> impl Iterator<Item = &mut Attachment> {
        let drafts = self.drafts.values_mut();
        let sending = self.sending.values_mut().map(|(_, draft)| draft);
        let kept = drafts.chain(sending).flat_map(|draft| &mut draft.files);
        self.files.iter_mut().chain(kept)
    }

    /// The program is still making copies of the files.
    fn is_preparing(&self, channel: Option<ChannelId>) -> bool {
        let mut sending = self.sending.values();
        sending.any(|(to, draft)| Some(*to) == channel && !draft.files.is_empty())
    }

    /// Something new, and not a correction.
    pub fn says_something(&self, cx: &App) -> bool {
        !self.is_editing() && !self.text(cx).trim().is_empty()
    }

    fn text(&self, cx: &App) -> String {
        self.field.read(cx).value().to_string()
    }

    fn set(&mut self, text: &str, window: &mut Window, cx: &mut App) {
        self.calling = Calling::default();
        self.field.update(cx, |field, cx| {
            field.set_value(text.to_string(), window, cx);
            field.set_selected_range(text.len()..text.len(), cx);
            field.focus(window, cx);
        });
    }
}

impl GroupScreen {
    pub fn typed(&mut self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::PressEnter { shift: false, .. } => {
                if !self.call_the_chosen(window, cx) {
                    self.submit(window, cx);
                }
            }
            InputEvent::Change => {
                self.composer.trouble = None;
                self.look_for_names(cx);
                self.tell_that_we_type(cx);
                cx.notify();
            }
            _ => {}
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.channel else { return };
        let text = self.composer.text(cx).trim().to_string();
        let is_editing = self.composer.is_editing();
        if text.is_empty() && (is_editing || self.composer.files.is_empty()) {
            return;
        }
        if !is_editing && self.composer.files.len() > MAX_ATTACHMENTS {
            self.composer.trouble = Some(words::files::TOO_MANY.into());
            return cx.notify();
        }
        let draft = self.composer.next;
        self.composer.next += 1;
        self.composer.trouble = None;
        let purpose = std::mem::take(&mut self.composer.purpose);
        let files = match is_editing {
            true => vec![],
            false => std::mem::take(&mut self.composer.files),
        };
        let enclosed = files.iter().map(|file| file.what.clone()).collect();
        let kept = Draft {
            text: text.clone(),
            purpose: purpose.clone(),
            files,
        };
        self.composer.sending.insert(draft, (channel, kept));
        match purpose {
            Purpose::Edit { id, aside } => {
                self.composer.set(&aside, window, cx);
                self.send(Command::Edit { draft, id, text });
            }
            purpose => {
                self.composer.set("", window, cx);
                self.stop_typing();
                self.rows.update(cx, |rows, cx| rows.scroll_to_end(cx));
                self.moments.begin(Moment::Sent, cx);
                self.send(Command::Send {
                    files: enclosed,
                    draft,
                    channel,
                    text,
                    reply_to: match purpose {
                        Purpose::Reply(id) => Some(id),
                        _ => None,
                    },
                });
            }
        }
        cx.notify();
    }

    /// Puts the text back, and nothing written since is lost.
    pub fn not_sent(
        &mut self,
        draft: u64,
        trouble: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((channel, returned)) = self.composer.sending.remove(&draft) else {
            return;
        };
        if self.channel != Some(channel) {
            let written = self.composer.drafts.remove(&channel).unwrap_or_default();
            let draft = returned.before(written.text, written.files);
            self.composer.drafts.insert(channel, draft);
            return;
        }
        let files = std::mem::take(&mut self.composer.files);
        let draft = returned.before(self.composer.text(cx), files);
        self.composer.purpose = draft.purpose;
        self.composer.files = draft.files;
        self.composer.set(&draft.text, window, cx);
        self.composer.trouble = Some(trouble.into());
    }

    pub fn keep_draft(&mut self, cx: &App) {
        if let Some(channel) = self.channel {
            let draft = Draft {
                text: self.composer.text(cx),
                purpose: std::mem::take(&mut self.composer.purpose),
                files: std::mem::take(&mut self.composer.files),
            };
            self.composer.drafts.insert(channel, draft);
        }
    }

    pub fn bring_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let channel = self.channel;
        let draft = channel.and_then(|channel| self.composer.drafts.remove(&channel));
        let draft = draft.unwrap_or_default();
        self.composer.purpose = draft.purpose;
        self.composer.files = draft.files;
        self.composer.trouble = None;
        self.composer.set(&draft.text, window, cx);
        let name = self.current().map(|channel| words::write_to(&channel.name));
        self.composer.field.update(cx, |field, cx| {
            field.set_placeholder(name.unwrap_or_default(), window, cx);
        });
    }

    pub fn reply(&mut self, id: EventId, window: &mut Window, cx: &mut Context<Self>) {
        self.stop(window, cx);
        self.composer.purpose = Purpose::Reply(id);
        let field = self.composer.field.clone();
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    pub fn edit(&mut self, id: EventId, window: &mut Window, cx: &mut Context<Self>) {
        let message = self.feed.get(id);
        let Some(text) = message.and_then(|message| message.text.clone()) else {
            return;
        };
        self.stop(window, cx);
        let aside = self.composer.text(cx);
        self.composer.purpose = Purpose::Edit { id, aside };
        self.composer.set(&text, window, cx);
        cx.notify();
    }

    fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_empty = self.composer.text(cx).is_empty() && self.composer.files.is_empty();
        if self.composer.purpose != Purpose::Say || !is_empty {
            return false;
        }
        let mut last = self.feed.messages().iter().rev();
        let own = last.find(|message| message.author == self.group.me && message.text.is_some());
        let Some(id) = own.map(|message| message.id) else {
            return false;
        };
        self.edit(id, window, cx);
        true
    }

    /// Neither replying nor correcting any more.
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let purpose = std::mem::take(&mut self.composer.purpose);
        if let Purpose::Edit { aside, .. } = &purpose {
            self.composer.set(aside, window, cx);
        }
        self.composer.trouble = None;
        cx.notify();
        purpose != Purpose::Say
    }

    pub fn composer(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let about = match &self.composer.purpose {
            Purpose::Say => None,
            Purpose::Reply(id) => {
                let author = self.feed.get(*id).map(|message| message.author);
                let name = author.map(|author| self.name_of(author));
                let name = name.unwrap_or(say::UNKNOWN.into());
                Some((words::replying_to(&name).into(), say::STOP_REPLYING))
            }
            Purpose::Edit { .. } => Some((SharedString::from(say::EDITING), say::STOP_EDITING)),
        };
        let about = about.map(|(what, stop)| {
            let what = div()
                .id("purpose")
                .test_support()
                .aria_label(what.clone())
                .flex_1()
                .truncate()
                .text_size(dp(13.))
                .text_color(cx.theme().muted_foreground)
                .child(what);
            let stop = Button::new("stop")
                .active(gives_way)
                .ghost()
                .icon(IconName::X)
                .tooltip(stop)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.stop(window, cx);
                }));
            h_flex()
                .w_full()
                .pl(dp(18.))
                .pr(dp(8.))
                .pt(dp(6.))
                .child(what)
                .child(stop)
        });
        let trouble = self.composer.trouble.clone().map(|trouble| {
            div()
                .id("not-sent")
                .test_support()
                .aria_label(trouble.clone())
                .px(dp(18.))
                .pb(dp(8.))
                .text_size(dp(13.))
                .text_color(cx.theme().danger)
                .child(trouble)
        });
        let is_empty = self.composer.text(cx).trim().is_empty()
            && (self.composer.files.is_empty() || self.composer.is_editing());
        let arrow = self.arrow(cx);
        let flies = arrow.is_some();
        let send = Button::new("send")
            .active(gives_way)
            .primary()
            .map(|send| match arrow {
                Some(arrow) => send.child(arrow),
                None => send.icon(IconName::ArrowUp),
            })
            .size(dp(34.))
            .mb(dp(2.))
            .tooltip(words::group::SEND)
            .disabled(is_empty && !flies)
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let attach = Button::new("attach")
            .active(gives_way)
            .ghost()
            .icon(IconName::Paperclip)
            .size(dp(34.))
            .mb(dp(2.))
            .tooltip(words::files::ATTACH)
            .disabled(self.composer.is_editing())
            .on_click(cx.listener(|this, _, window, cx| this.ask_for_files(window, cx)));
        let screen = cx.weak_entity();
        let line = h_flex()
            .w_full()
            .items_end()
            .gap(dp(8.))
            // The field adds ten more on its own.
            .pl(dp(8.))
            .pr(dp(8.))
            .py(dp(6.))
            .child(
                div().flex_1().min_w_0().child(
                    Textarea::new(&self.composer.field)
                        .aria_label(say::MESSAGE)
                        .appearance(false)
                        .text_size(dp(15.))
                        .on_paste(move |what, window, cx| {
                            let pasted =
                                screen.update(cx, |screen, cx| screen.paste(what, window, cx));
                            pasted.unwrap_or(false)
                        }),
                ),
            )
            .child(div().mb(dp(2.)).child(self.smile(Choosing::AtTheField, cx)))
            .child(attach)
            .child(send);
        v_flex()
            .flex_none()
            .mx(dp(16.))
            .mb(dp(16.))
            .rounded(cx.theme().radius)
            .bg(cx.theme().faint().opacity(0.07))
            .relative()
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                if this.choose_next(false, cx) || this.edit_last(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                if this.choose_next(true, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| {
                if this.call_the_chosen(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &Escape, window, cx| {
                if !this.call_nobody(cx) && !this.stop(window, cx) {
                    cx.propagate();
                }
            }))
            .children(self.names(cx))
            .children(about)
            .children(self.attached(cx))
            .child(line)
            .children(trouble)
    }

    /// A line between the talk and the field. Its place is always there, so
    /// that nothing jumps when there is something to say.
    pub fn aside(&mut self, cx: &App) -> impl IntoElement + use<> {
        let typing = self.who_types(cx);
        let preparing = self.composer.is_preparing(self.channel).then(|| {
            div()
                .id("preparing")
                .test_support()
                .aria_label(words::files::PREPARING)
                .child(words::files::PREPARING)
        });
        h_flex()
            .flex_none()
            .h(dp(26.))
            .px(dp(24.))
            .gap(dp(16.))
            .text_size(dp(13.))
            .text_color(cx.theme().muted_foreground)
            .children(preparing)
            .children(typing)
    }
}
