//! The field at the bottom: new messages, replies and corrections.

use std::collections::HashMap;

use aravan_protocol::{ChannelId, EventId, MAX_ATTACHMENTS};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{
    Escape, IndentInline, InputEvent, MoveDown, MoveUp, Textarea, TextareaState,
};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, Disableable, WindowExt as _, h_flex, v_flex};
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

#[derive(Default, Clone)]
struct Draft {
    text: String,
    purpose: Purpose,
    files: Vec<Attachment>,
}

impl Draft {
    /// Together with what has been written since.
    fn before(mut self, mut written: Draft) -> Draft {
        self.files.append(&mut written.files);
        if let Purpose::Edit { aside, .. } = &mut self.purpose {
            **aside = written;
            return self;
        }
        if let Purpose::Edit { aside, .. } = &mut written.purpose {
            // The person goes on correcting, and this one comes after that.
            written.files = std::mem::take(&mut self.files);
            **aside = self.before(std::mem::take(aside));
            return written;
        }
        if self.text.is_empty() {
            self.text = written.text;
        } else if !written.text.trim().is_empty() {
            self.text = format!("{}\n{}", self.text, written.text);
        }
        self
    }

    fn is_edit(&self) -> bool {
        matches!(self.purpose, Purpose::Edit { .. })
    }
}

#[derive(Default, Clone)]
enum Purpose {
    #[default]
    Say,
    Reply(EventId),
    Edit {
        id: EventId,
        /// What was in the field before. The files stay where they are.
        aside: Box<Draft>,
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

    /// Of every message that is not sent yet.
    pub fn all_files(&mut self) -> impl Iterator<Item = &mut Vec<Attachment>> {
        let drafts = self.drafts.values_mut();
        let sending = self.sending.values_mut().map(|(_, draft)| draft);
        let kept = drafts.chain(sending).map(|draft| &mut draft.files);
        std::iter::once(&mut self.files).chain(kept)
    }

    /// The message that will go when this picture is ready.
    pub fn waits_for(&self, picture: u64) -> Option<u64> {
        let mut sending = self.sending.iter();
        let waiting = sending.find(|(_, (_, draft))| {
            let mut files = draft.files.iter();
            files.any(|file| file.is_coming(picture))
        });
        waiting.map(|(draft, _)| *draft)
    }

    /// Whether anything would be lost with the window.
    fn has_unsent(&self, cx: &App) -> bool {
        let is_empty = |draft: &Draft| draft.text.trim().is_empty() && draft.files.is_empty();
        !self.sending.is_empty()
            || !self.files.is_empty()
            || !self.text(cx).trim().is_empty()
            || !self.drafts.values().all(is_empty)
    }

    /// Never the same twice.
    pub fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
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

    /// Everything but the words is gone from here after that.
    fn take(&mut self, cx: &App) -> Draft {
        Draft {
            text: self.text(cx),
            purpose: std::mem::take(&mut self.purpose),
            files: std::mem::take(&mut self.files),
        }
    }

    fn set(&mut self, text: &str, window: &mut Window, cx: &mut App) {
        self.calling = Calling::default();
        self.field.update(cx, |field, cx| {
            field.set_value(text.to_string(), window, cx);
            field.set_selected_range(text.len()..text.len(), cx);
        });
    }
}

/// The question after `/bot`, if that is what was written. An empty one means
/// the person has asked for the command alone and wants to know what it does.
/// `/boty` is a message like any other.
fn asked_of_the_bot(text: &str) -> Option<&str> {
    let word = ["/bot", "/бот"]
        .into_iter()
        .find(|word| starts_with(text, word))?;
    let rest = &text[word.len()..];
    match rest.chars().next() {
        None => Some(""),
        Some(first) if first.is_whitespace() => Some(rest.trim()),
        Some(_) => None,
    }
}

/// The command is written the same way, whether with a capital letter or not.
fn starts_with(text: &str, word: &str) -> bool {
    let head = text.get(..word.len()).unwrap_or_default();
    head.to_lowercase() == word
}

impl GroupScreen {
    /// The person goes on writing there, unless something lies over the field.
    fn put(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.set(text, window, cx);
        if !self.is_tuned(cx) {
            self.write(window, cx);
        }
    }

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
        // A question to the bot is not a message. It goes to the model on this
        // computer, so the field empties and friends hear nothing of it.
        let is_plain = !is_editing && self.composer.files.is_empty();
        if let Some(question) = asked_of_the_bot(&text).filter(|_| is_plain) {
            self.ask_the_bot(question, cx);
            self.composer.trouble = None;
            self.put("", window, cx);
            self.stop_typing();
            return;
        }
        if text.is_empty() && (is_editing || self.composer.files.is_empty()) {
            return;
        }
        if !is_editing && self.composer.files.len() > MAX_ATTACHMENTS {
            self.composer.trouble = Some(words::files::TOO_MANY.into());
            return cx.notify();
        }
        let draft = self.composer.number();
        self.composer.trouble = None;
        let purpose = std::mem::take(&mut self.composer.purpose);
        let files = match is_editing {
            true => vec![],
            false => std::mem::take(&mut self.composer.files),
        };
        let kept = Draft {
            text: text.clone(),
            purpose: purpose.clone(),
            files,
        };
        self.composer.sending.insert(draft, (channel, kept));
        match purpose {
            Purpose::Edit { id, aside } => {
                self.composer.purpose = aside.purpose;
                self.put(&aside.text, window, cx);
                self.send(Command::Edit { draft, id, text });
            }
            _ => {
                self.put("", window, cx);
                self.stop_typing();
                self.moments.begin(Moment::Sent, cx);
                self.send_when_ready(draft);
                self.go_to_the_news(cx);
            }
        }
        cx.notify();
    }

    pub fn has_unsent(&self, cx: &App) -> bool {
        self.composer.has_unsent(cx)
    }

    pub fn has_unsaved(&self, cx: &App) -> bool {
        let is_tried = !self.faces.read(cx).unsaved().is_empty();
        is_tried || self.options.read(cx).unsaved(cx).is_some()
    }

    /// While a picture is still being prepared, this does nothing.
    pub fn send_when_ready(&self, draft: u64) {
        let Some((channel, kept)) = self.composer.sending.get(&draft) else {
            return;
        };
        let files: Option<Vec<_>> = kept.files.iter().map(Attachment::ready).collect();
        let Some(files) = files else { return };
        self.send(Command::Send {
            files,
            draft,
            channel: *channel,
            text: kept.text.clone(),
            reply_to: match kept.purpose {
                Purpose::Reply(id) => Some(id),
                _ => None,
            },
        });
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
        let mut channels = self.group.channels.iter();
        let name = channels.find(|known| known.id == channel);
        let name = name.map_or("", |channel| &channel.name);
        let waits = Notification::error(words::waits_in(name, &trouble));
        if self.channel != Some(channel) {
            let written = self.composer.drafts.remove(&channel).unwrap_or_default();
            let draft = returned.before(written);
            self.composer.drafts.insert(channel, draft);
            return window.push_notification(waits, cx);
        }
        let is_hidden = self.composer.is_editing() && !returned.is_edit();
        let written = self.composer.take(cx);
        let draft = returned.before(written);
        self.composer.purpose = draft.purpose;
        self.composer.files = draft.files;
        if is_hidden {
            let trouble = Notification::error(words::waits_for_the_end(&trouble));
            return window.push_notification(trouble, cx);
        }
        self.put(&draft.text, window, cx);
        self.composer.trouble = Some(trouble.into());
        if self.is_tuned(cx) {
            window.push_notification(waits, cx);
        }
    }

    pub fn keep_draft(&mut self, cx: &App) {
        if let Some(channel) = self.channel {
            let draft = self.composer.take(cx);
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
        self.put(&draft.text, window, cx);
        let name = self.current().map(|channel| words::write_to(&channel.name));
        self.composer.field.update(cx, |field, cx| {
            field.set_placeholder(name.unwrap_or_default(), window, cx);
        });
    }

    pub fn reply(&mut self, id: EventId, window: &mut Window, cx: &mut Context<Self>) {
        while self.stop(window, cx) {}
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
        let aside = Box::new(Draft {
            text: self.composer.text(cx),
            purpose: std::mem::take(&mut self.composer.purpose),
            files: vec![],
        });
        self.composer.purpose = Purpose::Edit { id, aside };
        self.put(&text, window, cx);
        cx.notify();
    }

    fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_empty = self.composer.text(cx).is_empty() && self.composer.files.is_empty();
        if !matches!(self.composer.purpose, Purpose::Say) || !is_empty {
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
        self.composer.trouble = None;
        cx.notify();
        match std::mem::take(&mut self.composer.purpose) {
            Purpose::Say => return false,
            Purpose::Reply(_) => {}
            Purpose::Edit { aside, .. } => {
                self.composer.purpose = aside.purpose;
                self.put(&aside.text, window, cx);
            }
        }
        true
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

#[cfg(test)]
mod tests {
    use super::asked_of_the_bot;

    #[test]
    fn the_bot_is_asked_by_a_word_at_the_very_start() {
        assert_eq!(
            asked_of_the_bot("/bot о чём спорили?"),
            Some("о чём спорили?")
        );
        assert_eq!(
            asked_of_the_bot("/бот  о чём спорили? "),
            Some("о чём спорили?")
        );
        assert_eq!(asked_of_the_bot("/Bot кто тут?"), Some("кто тут?"));
        // The command alone is a question about the command itself.
        assert_eq!(asked_of_the_bot("/bot"), Some(""));
        assert_eq!(asked_of_the_bot("/bot   "), Some(""));
        // And these are messages, whatever they look like.
        for message in [
            "/botanist уже идёт",
            "/ботинки жмут",
            "напиши /bot и вопрос",
            "bot, привет",
            "/",
            "",
        ] {
            assert_eq!(asked_of_the_bot(message), None, "{message}");
        }
    }
}
