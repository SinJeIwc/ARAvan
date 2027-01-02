//! What the rest of the program tells the group screen.

use std::collections::HashMap;
use std::sync::Arc;

use aravan_protocol::ChannelId;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, Context, ListOffset, Window, px};

use super::GroupScreen;
use super::feed::Change;
use super::moments::Moment;
use super::search::Asked;
use crate::link::{Album, Group, Question, Unread, Update};
use crate::words;

impl GroupScreen {
    pub fn regroup(&mut self, group: Group, window: &mut Window, cx: &mut Context<Self>) {
        self.options
            .update(cx, |options, cx| options.regroup(&group, window, cx));
        self.stories
            .update(cx, |stories, cx| stories.regroup(group.clone(), cx));
        let (wrote, at) = (self.may_write(), self.open_channel());
        self.group = group;
        if wrote != self.may_write() && !self.searches && self.is_talking(cx) {
            self.write(window, cx);
        }
        self.gather_the_caravan(cx);
        if self.current().is_none() {
            self.go_beside(at.map_or(0, |(_, at)| at), window, cx);
        }
        // The names in the feed may have changed.
        self.rows.update(cx, |rows, cx| rows.remeasure(cx));
        cx.notify();
    }

    pub fn hear(&mut self, update: Update, window: &mut Window, cx: &mut Context<Self>) {
        if let Update::Message {
            message, new: true, ..
        } = &update
        {
            let author = message.author;
            self.landscape
                .update(cx, |landscape, cx| landscape.hop(author, cx));
        }
        if let Update::Message {
            channel, message, ..
        } = &update
        {
            self.refresh_found(*channel, message, cx);
        }
        self.options
            .update(cx, |options, cx| options.hear(&update, window, cx));
        self.stories
            .update(cx, |stories, cx| stories.hear(&update, window, cx));
        match update {
            Update::Unread(unread) => self.count(unread, cx),
            Update::Stale => self.reload(cx),
            Update::Page {
                channel,
                messages,
                whole,
                part,
            } if Some(channel) == self.channel => {
                if !self.feed.loaded && self.side != 0. {
                    self.moments.begin(Moment::Turned, cx);
                }
                self.turn_page(messages, whole, part, cx);
                self.look(window, cx);
            }
            Update::Found {
                words,
                channel,
                find,
                messages,
                more,
                first,
            } => {
                let question = Asked {
                    words,
                    channel,
                    find,
                };
                self.found(question, &messages, more, first, cx);
            }
            Update::Counting(counting) => {
                if let Some(search) = self.search.clone() {
                    search.update(cx, |search, cx| search.counts(counting, cx));
                }
            }
            Update::Message {
                channel, message, ..
            } if Some(channel) == self.channel => {
                let (id, deleted) = (message.id, message.text.is_none());
                let old = self.feed.get(id);
                let had_text = old.is_some_and(|old| old.text.is_some());
                if let Some(old) = old.map(|old| old.reactions.clone()) {
                    self.notice_reactions(&old, &message, cx);
                }
                let change = self.feed.put(message);
                match change {
                    Change::Added(_) => self.moments.begin(Moment::Arrived(id), cx),
                    _ if deleted && had_text => self.moments.begin(Moment::Deleted(id), cx),
                    _ => {}
                }
                self.apply(change, cx);
                self.look_again(id, window, cx);
            }
            Update::Files(files) => self.deliver(files, cx),
            Update::Seen { picture, bytes } => {
                if let Some(bytes) = &bytes {
                    self.view_whole(picture, bytes.clone(), window, cx);
                }
                self.pictures
                    .update(cx, |all, cx| all.come(picture, bytes, cx));
            }
            Update::Album(album) => self.tell_stories(album, window, cx),
            Update::ShowStory(story) => self.show_story(story, window, cx),
            Update::Adding(adding) if adding.is_over() && adding.failed > 0 => {
                let words = words::stories::not_added(adding.failed, &adding.troubles);
                window.push_notification(Notification::error(words), cx);
            }
            Update::StorySaved {
                folder,
                saved,
                absent,
            } => {
                let words = words::stories::saved(&folder, saved, absent);
                window.push_notification(Notification::success(words), cx);
            }
            Update::Disguised { path, danger } => {
                for file in self.composer.all_files().flatten() {
                    file.unmask(&path, danger);
                }
                cx.notify();
            }
            Update::Saved { folder } => {
                let saved = Notification::success(words::files::saved(&folder));
                window.push_notification(saved, cx);
            }
            Update::Sent { draft } => self.composer.sent(draft),
            Update::Failed {
                draft: Some(draft),
                text,
            } => self.not_sent(draft, text, window, cx),
            Update::Failed { draft: None, text } => {
                window.push_notification(Notification::error(text), cx);
            }
            Update::Trouble(text) => window.push_notification(Notification::warning(text), cx),
            Update::Secret(Question::Invite, link) => {
                if let Some(secret) = &self.secret {
                    secret.update(cx, |secret, cx| secret.answer(link, cx));
                }
            }
            Update::RoomTakenOver => {
                let news = Notification::info(words::room::TAKEN_OVER);
                window.push_notification(news, cx);
            }
            Update::Voice(voice) => self.voice = Some(voice),
            Update::Typing(who) => self.hear_typing(who, cx),
            Update::Show(channel) if Some(channel) == self.channel => {
                self.close_viewer(window, cx);
                self.visit(channel, window, cx);
                self.go_to_the_news(cx);
            }
            Update::Show(channel) => self.visit(channel, window, cx),
            // Pages and messages of other channels, and what the window
            // itself takes care of.
            _ => return,
        }
        cx.notify();
    }

    fn tell_stories(
        &mut self,
        album: Option<Arc<Album>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let were_open = self.stories.read(cx).shown().is_some();
        self.stories
            .update(cx, |stories, cx| stories.tell(album, window, cx));
        self.look_at_the_album_again(window, cx);
        // An admin may have deleted them.
        if were_open && self.stories.read(cx).shown().is_none() {
            self.write(window, cx);
            self.look(window, cx);
        }
    }

    fn count(&mut self, unread: HashMap<ChannelId, Unread>, cx: &App) {
        // What was there before the window is no news.
        if let Some(old) = &self.unread {
            for (channel, count) in &unread {
                let old = old.get(channel).copied().unwrap_or_default();
                let is_more = match self.is_muted(*channel, cx) {
                    true => count.mentions > old.mentions,
                    false => count.messages > old.messages,
                };
                if is_more {
                    self.moments.begin(Moment::Counted(*channel), cx);
                }
            }
        }
        self.unread = Some(unread);
    }

    pub(super) fn apply(&mut self, change: Change, cx: &mut Context<Self>) {
        let all = self.feed.messages().len();
        self.rows.update(cx, |rows, cx| {
            // A row may lose its name or its date to the new one above.
            let changed = match change {
                Change::None => return,
                Change::Changed(row) => row,
                Change::Added(row) => {
                    rows.splice(row..row, 1, cx);
                    row + 1
                }
                Change::Before(added) => {
                    rows.prepend(added, cx);
                    added
                }
                Change::After(added) => {
                    let end = rows.item_count();
                    let mut top = rows.logical_scroll_top();
                    if top.item_ix >= end {
                        // The list would follow its new end, and the person
                        // has not read what is above it.
                        top = ListOffset {
                            item_ix: end.saturating_sub(1),
                            offset_in_item: px(0.),
                        };
                    }
                    rows.append(added, cx);
                    if added > 0 {
                        rows.scroll_to_offset(top, cx);
                    }
                    return;
                }
                Change::All => return rows.reset(all, cx),
            };
            if changed < rows.item_count() {
                rows.remeasure_items(changed..changed + 1, cx);
            }
        });
    }
}
