//! Looking for a message: by its words, or by what it was about.

use std::ops::Range;
use std::time::Duration;

use aravan_protocol::{ChannelId, ChannelLook, EventId, OrderKey};
use gpui_kit::assets::IconName;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, EventEmitter, FontWeight, HighlightStyle, ScrollHandle, SharedString,
    Subscription, Task, Window, div,
};
use jiff::ZonedDateTime;
use tokio::sync::mpsc::UnboundedSender;

use super::feed::local;
use super::{GroupScreen, id};
use crate::controls::Choice;
use crate::link::{Command, Counting, Find, Message};
use crate::look::face::{Face, face};
use crate::look::signs::Emblem;
use crate::look::{Ground, Look, dp, gives_way};
use crate::words;
use crate::words::search as say;

/// The person is typing the next letter if they are faster than this.
const PAUSE: Duration = Duration::from_millis(200);
/// In letters.
const EXCERPT: usize = 160;
const BEFORE: usize = 40;

pub enum Event {
    Close,
    Go(ChannelId, EventId),
}

/// The words, what to hold them against, and the channel if not all of them.
#[derive(Clone, PartialEq)]
pub struct Asked {
    pub words: String,
    pub channel: Option<ChannelId>,
    pub find: Find,
}

pub struct Search {
    commands: UnboundedSender<Command>,
    field: Entity<InputState>,
    everywhere: bool,
    find: Find,
    /// How much of the history the search by meaning has been through.
    counting: Option<Counting>,
    /// Nothing on this computer counts meanings, so it finds nothing at all.
    no_model: bool,
    /// The channel that is open.
    here: Option<ChannelId>,
    asked: Option<Asked>,
    waiting: Waiting,
    hits: Vec<Hit>,
    more: bool,
    chosen: usize,
    scroll: ScrollHandle,
    pause: Option<Task<()>>,
    _watching: Subscription,
}

#[derive(Clone, Copy, PartialEq)]
enum Waiting {
    No,
    First,
    More,
}

/// A message that has been found, as it is shown.
pub struct Hit {
    channel: ChannelId,
    id: EventId,
    order: OrderKey,
    face: Face,
    author: SharedString,
    /// The name of the channel when it may be another one.
    place: Option<(SharedString, ChannelLook)>,
    when: SharedString,
    text: SharedString,
    marks: Vec<Range<usize>>,
}

impl EventEmitter<Event> for Search {}

impl Search {
    pub fn new(
        commands: UnboundedSender<Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Search {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(say::EXAMPLE));
        let watching = cx.subscribe(&field, |this, _, event, cx| match event {
            InputEvent::Change => {
                this.pause = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(PAUSE).await;
                    let _ = this.update(cx, |this, cx| this.ask(cx));
                }));
            }
            InputEvent::PressEnter { .. } if this.question(cx) != this.asked => this.ask(cx),
            InputEvent::PressEnter { .. } => this.go(this.chosen, cx),
            _ => {}
        });
        Search {
            commands,
            field,
            everywhere: false,
            find: Find::Words,
            counting: None,
            no_model: false,
            here: None,
            asked: None,
            waiting: Waiting::No,
            hits: vec![],
            more: false,
            chosen: 0,
            scroll: ScrollHandle::new(),
            pause: None,
            _watching: watching,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.focus(window, cx));
    }

    /// So that the next words replace these.
    pub fn select(&self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| {
            let all = 0..field.value().len();
            field.set_selected_range(all, cx);
        });
    }

    pub fn open_in(&mut self, channel: Option<ChannelId>) {
        self.here = channel;
    }

    fn question(&self, cx: &App) -> Option<Asked> {
        let words = self.field.read(cx).value().trim().to_string();
        let channel = match self.everywhere {
            true => None,
            false => Some(self.here?),
        };
        let has_words = words.contains(char::is_alphanumeric);
        has_words.then_some(Asked {
            words,
            channel,
            find: self.find,
        })
    }

    /// The person has said what to hold the words against.
    fn find_by(&mut self, find: Find, window: &mut Window, cx: &mut Context<Self>) {
        self.find = find;
        let example = match find {
            Find::Words => say::EXAMPLE,
            Find::Meaning => say::EXAMPLE_MEANING,
        };
        self.field
            .update(cx, |field, cx| field.set_placeholder(example, window, cx));
        if find == Find::Meaning {
            // Perhaps there is nothing on this computer that can do it, and
            // then it is better to say so before the person waits for hits.
            let _ = self.commands.send(Command::AskCounting);
        }
        // The button took the focus, and the person still has words to type.
        self.focus(window, cx);
        self.ask(cx);
        cx.notify();
    }

    /// What the program says about the counting that goes on in the background.
    pub fn counts(&mut self, counting: Option<Counting>, cx: &mut Context<Self>) {
        self.no_model = counting.is_none();
        self.counting = counting;
        cx.notify();
    }

    /// Unless it has been asked already.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        self.pause = None;
        let question = self.question(cx);
        if question == self.asked {
            return;
        }
        self.asked = question;
        match self.asked {
            Some(_) => self.send(None),
            None => {
                self.waiting = Waiting::No;
                self.hits.clear();
                self.more = false;
            }
        }
        cx.notify();
    }

    fn ask_for_more(&mut self) {
        let last = self.hits.last().map(|hit| hit.order);
        if self.waiting == Waiting::No && last.is_some() {
            self.send(last);
        }
    }

    fn send(&mut self, before: Option<OrderKey>) {
        let Some(question) = self.asked.clone() else {
            return;
        };
        // The search by meaning answers with one page of the closest, and
        // there is nothing after it to ask for.
        let before = before.filter(|_| question.find == Find::Words);
        self.waiting = match before {
            Some(_) => Waiting::More,
            None => Waiting::First,
        };
        // Without the engine the whole program is closing.
        let _ = self.commands.send(Command::Search {
            words: question.words,
            channel: question.channel,
            before,
            find: question.find,
        });
    }

    /// Whether this is what we are waiting for, and not an answer to what was
    /// in the field before.
    fn expects(&self, question: &Asked, first: bool) -> bool {
        let waiting = match first {
            true => Waiting::First,
            false => Waiting::More,
        };
        self.asked.as_ref() == Some(question) && self.waiting == waiting
    }

    fn show(&mut self, hits: Vec<Hit>, more: bool, first: bool, cx: &mut Context<Self>) {
        if first {
            self.hits.clear();
            self.chosen = 0;
            self.scroll.scroll_to_item(0);
        }
        self.hits.extend(hits);
        self.more = more;
        self.waiting = Waiting::No;
        cx.notify();
    }

    fn choose(&mut self, down: bool, cx: &mut Context<Self>) {
        let last = self.hits.len().saturating_sub(1);
        self.chosen = match down {
            true => (self.chosen + 1).min(last),
            false => self.chosen.saturating_sub(1),
        };
        self.scroll.scroll_to_item(self.chosen);
        cx.notify();
    }

    fn go(&mut self, to: usize, cx: &mut Context<Self>) {
        if let Some(hit) = self.hits.get(to) {
            self.chosen = to;
            cx.emit(Event::Go(hit.channel, hit.id));
            cx.notify();
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .flex_none()
            .justify_between()
            .pt(dp(16.))
            .pb(dp(6.))
            .pl(dp(20.))
            .pr(dp(14.))
            .child(
                div()
                    .text_size(dp(24.))
                    .font_weight(FontWeight::BOLD)
                    .child(say::TITLE),
            )
            .child(
                Button::new("close-search")
                    .active(gives_way)
                    .ghost()
                    .icon(IconName::X)
                    .tooltip(say::CLOSE)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
            )
    }

    fn hit(&self, at: usize, hit: &Hit, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let is_chosen = at == self.chosen;
        let place = hit.place.clone().map(|(place, look)| {
            let emblem = Emblem {
                look,
                for_voice: false,
                ground: Ground::Sheet,
                usual: theme.muted_foreground,
            };
            let place = div().min_w_0().truncate().child(words::in_channel(&place));
            h_flex()
                .flex_shrink_1()
                .min_w_0()
                .gap(dp(5.))
                .text_color(theme.muted_foreground)
                .child(emblem.draw(("hit-sign", at), 14., cx))
                .child(place)
        });
        let about = h_flex()
            .w_full()
            .gap(dp(8.))
            .text_size(dp(13.5))
            .child(face(hit.face.clone(), 22.))
            .child(
                div()
                    .flex_none()
                    .max_w(dp(150.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(hit.author.clone()),
            )
            .children(place)
            .child(
                div()
                    .flex_1()
                    .text_right()
                    .whitespace_nowrap()
                    .text_size(dp(12.))
                    .text_color(theme.faint())
                    .child(hit.when.clone()),
            );
        let mark = HighlightStyle {
            color: Some(theme.foreground),
            background_color: Some(theme.primary.opacity(0.32)),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..HighlightStyle::default()
        };
        let marks = hit.marks.iter().map(|place| (place.clone(), mark));
        let text = gpui_kit::StyledText::new(hit.text.clone()).with_highlights(marks);
        v_flex()
            .id(id("found", &hit.id.0))
            .test_support()
            .aria_label(hit.label())
            .aria_selected(is_chosen)
            .flex_none()
            .w_full()
            .gap(dp(5.))
            .px(dp(12.))
            .py(dp(10.))
            .rounded(theme.radius)
            .cursor_pointer()
            .when(is_chosen, |hit| hit.bg(theme.muted))
            .hover(|hit| hit.bg(theme.muted))
            .active(gives_way)
            .on_click(cx.listener(move |this, _, _, cx| this.go(at, cx)))
            .child(about)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .text_size(dp(14.))
                    .line_height(dp(20.))
                    .text_color(theme.muted_foreground)
                    .child(text),
            )
    }

    /// How much of the history the search by meaning has been through, while
    /// that is not all of it.
    fn counted(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let counting = self.counting.filter(|_| self.find == Find::Meaning)?;
        let left = (counting.left > 0).then_some(counting)?;
        Some(
            div()
                .id("counting")
                .test_support()
                .text_size(dp(13.))
                .text_color(cx.theme().muted_foreground)
                .child(say::counting(left.counted, left.left)),
        )
    }

    /// Instead of what has been found.
    fn nothing(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        if !self.hits.is_empty() || self.waiting == Waiting::First {
            return None;
        }
        let by_meaning = self.find == Find::Meaning;
        let was_asked = self.asked.is_some();
        let (what, about) = match (by_meaning && self.no_model, was_asked, self.everywhere) {
            (true, _, _) => (say::NO_MEANING, say::NO_MEANING_ABOUT),
            (false, false, _) if by_meaning => (say::EMPTY_MEANING, say::EMPTY_MEANING_ABOUT),
            (false, false, _) => (say::EMPTY, say::EMPTY_ABOUT),
            (false, true, false) => (say::NOTHING, say::NOTHING_HERE),
            (false, true, true) => (say::NOTHING, say::NOTHING_ANYWHERE),
        };
        let icon = Icon::from(IconName::Search).size(dp(26.));
        let nothing = v_flex()
            .id(match (by_meaning && self.no_model, was_asked) {
                (true, _) => "no-meaning",
                (false, true) => "nothing-found",
                (false, false) => "nothing-asked",
            })
            .test_support()
            .w_full()
            .pt(dp(56.))
            .px(dp(24.))
            .items_center()
            .text_center()
            .gap(dp(6.))
            .child(div().pb(dp(8.)).text_color(cx.theme().faint()).child(icon))
            .child(
                div()
                    .text_size(dp(16.))
                    .font_weight(FontWeight(650.))
                    .child(what),
            )
            .child(
                div()
                    .text_size(dp(14.))
                    .line_height(dp(20.))
                    .text_color(cx.theme().muted_foreground)
                    .child(about),
            );
        Some(nothing)
    }
}

impl Render for Search {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let places = Choice::new(
            "where",
            say::WHERE,
            self.everywhere,
            [false, true],
            |everywhere| match everywhere {
                false => say::HERE,
                true => say::EVERYWHERE,
            },
            move |everywhere, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.everywhere = everywhere;
                    this.ask(cx);
                    cx.notify();
                });
            },
        );
        let places = places.segments(window, cx);
        let this = cx.weak_entity();
        let ways = Choice::new(
            "how",
            say::HOW,
            self.find,
            [Find::Words, Find::Meaning],
            |find| match find {
                Find::Words => say::BY_WORDS,
                Find::Meaning => say::BY_MEANING,
            },
            move |find, window, cx| {
                let _ = this.update(cx, |this, cx| this.find_by(find, window, cx));
            },
        );
        let ways = ways.segments(window, cx);
        let icon = Icon::from(IconName::Search)
            .size(dp(16.))
            .text_color(cx.theme().muted_foreground);
        let field = Input::new(&self.field)
            .id("search-field")
            .aria_label(say::TITLE)
            .prefix(icon)
            .cleanable(true)
            .large()
            .h(dp(42.));
        let hits = self.hits.iter().enumerate();
        let hits: Vec<_> = hits.map(|(at, hit)| self.hit(at, hit, cx)).collect();
        let more = self.more.then(|| {
            Button::new("more-found")
                .active(gives_way)
                .ghost()
                .flex_none()
                .w_full()
                .h(dp(38.))
                .label(say::MORE)
                .on_click(cx.listener(|this, _, _, _| this.ask_for_more()))
        });
        let theme = cx.theme();
        v_flex()
            .id("search-panel")
            .test_support()
            .size_full()
            .rounded_t(theme.radius_lg)
            .overflow_hidden()
            // Round corners are painted over with this colour, so nothing may
            // shine through.
            .bg(theme.background)
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                this.choose(true, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                this.choose(false, cx);
                cx.stop_propagation();
            }))
            .child(self.header(cx))
            .child(
                v_flex()
                    .flex_none()
                    .px(dp(20.))
                    .pt(dp(4.))
                    .pb(dp(10.))
                    .gap(dp(10.))
                    .child(field)
                    .child(ways)
                    .child(places)
                    .children(self.counted(cx)),
            )
            .child(
                v_flex()
                    .id("hits")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(dp(10.))
                    .pb(dp(20.))
                    .gap(dp(2.))
                    .children(hits)
                    .children(more)
                    .children(self.nothing(cx)),
            )
    }
}

impl Hit {
    fn label(&self) -> SharedString {
        let place = self.place.as_ref();
        let place = place.map(|(place, _)| words::in_channel(place));
        let place = place.map(|place| format!(" {place}")).unwrap_or_default();
        format!("{}{place}, {}: {}", self.author, self.when, self.text).into()
    }
}

impl GroupScreen {
    fn hit(&self, channel: ChannelId, message: &Message, question: &Asked, cx: &App) -> Hit {
        let place = self.group.channels.iter().find(|place| place.id == channel);
        let place = place.filter(|_| question.channel.is_none());
        let at = local(message.at.ms);
        let text = message.text.as_deref().unwrap_or_default();
        // By meaning the words may be in none of the messages, and then there
        // is simply nothing to mark.
        let (text, marks) = shown(text, &question.words);
        Hit {
            channel,
            id: message.id,
            order: message.order(),
            face: self.faces.read(cx).of(message.author),
            author: self.name_of(message.author),
            place: place.map(|place| (place.name.clone().into(), place.look)),
            when: words::moment(&at, ZonedDateTime::now().date()).into(),
            text: text.into(),
            marks,
        }
    }

    pub fn found(
        &mut self,
        question: Asked,
        messages: &[(ChannelId, Message)],
        more: bool,
        first: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(search) = self.search.clone() else {
            return;
        };
        if !search.read(cx).expects(&question, first) {
            return;
        }
        let hits = messages.iter();
        let hits = hits.map(|(channel, message)| self.hit(*channel, message, &question, cx));
        let hits = hits.collect();
        search.update(cx, |search, cx| search.show(hits, more, first, cx));
    }

    /// What has been found may be corrected or deleted afterwards.
    pub fn refresh_found(&self, channel: ChannelId, message: &Message, cx: &mut Context<Self>) {
        let Some(search) = &self.search else { return };
        let (at, question) = {
            let search = search.read(cx);
            let at = search.hits.iter().position(|hit| hit.id == message.id);
            (at, search.asked.clone())
        };
        let (Some(at), Some(question)) = (at, question) else {
            return;
        };
        let hit = message.text.is_some();
        let hit = hit.then(|| self.hit(channel, message, &question, cx));
        search.update(cx, |search, cx| {
            match hit {
                Some(hit) => search.hits[at] = hit,
                None => {
                    search.hits.remove(at);
                    search.chosen = search.chosen.min(search.hits.len().saturating_sub(1));
                }
            }
            cx.notify();
        });
    }

    pub fn make_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Search> {
        let commands = self.commands.clone();
        let search = cx.new(|cx| Search::new(commands, window, cx));
        cx.subscribe_in(&search, window, |this, search, event, window, cx| {
            match event {
                Event::Close => this.close_search(window, cx),
                Event::Go(channel, message) => {
                    this.go_to(*channel, *message, window, cx);
                    // Otherwise the panel would lie over the message.
                    match this.is_roomy(window) {
                        true => search.update(cx, |search, cx| search.focus(window, cx)),
                        false => this.close_search(window, cx),
                    }
                }
            }
        })
        .detach();
        self.search = Some(search.clone());
        search
    }

    /// The person has gone to another channel.
    pub fn search_here(&self, cx: &mut Context<Self>) {
        let is_open = self.searches;
        if let Some(search) = &self.search {
            search.update(cx, |search, cx| {
                search.open_in(self.channel);
                if is_open {
                    search.ask(cx);
                }
            });
        }
    }
}

/// A piece of the text in one line, and where the words are in it.
fn shown(text: &str, words: &str) -> (String, Vec<Range<usize>>) {
    let found = matches(text, words);
    let part = excerpt(text, found.first().cloned());
    let (before, after) = (part.start > 0, part.end < text.len());
    let start = if before { "…" } else { "" };
    let end = if after { "…" } else { "" };
    // Each of these is one byte, so the places stay the same.
    let line = text[part.clone()].replace(['\n', '\r', '\t'], " ");
    let is_shown = |place: &Range<usize>| part.start <= place.start && place.start < part.end;
    let marks = found.into_iter().filter(is_shown).map(|place| {
        let shift = |at: usize| at.min(part.end) - part.start + start.len();
        shift(place.start)..shift(place.end)
    });
    let marks = marks.collect();
    (format!("{start}{line}{end}"), marks)
}

/// Where the text has words that begin like one of these.
fn matches(text: &str, words: &str) -> Vec<Range<usize>> {
    let parts = |text| {
        let mut parts = vec![];
        let mut from = 0;
        for word in str::split(text, |c: char| !c.is_alphanumeric()) {
            if !word.is_empty() {
                parts.push((from, word));
            }
            let rest: &str = &text[from + word.len()..];
            from += word.len() + rest.chars().next().map_or(0, char::len_utf8);
        }
        parts
    };
    let asked: Vec<Vec<char>> = parts(words)
        .into_iter()
        .map(|(_, word)| word.chars().flat_map(fold).collect())
        .collect();
    let begun = parts(text).into_iter().filter_map(|(start, word)| {
        let lengths = asked.iter().filter_map(|asked| begins(word, asked));
        lengths.max().map(|length| start..start + length)
    });
    begun.collect()
}

/// How many bytes of the word these letters are, if it begins with them.
fn begins(word: &str, letters: &[char]) -> Option<usize> {
    let mut rest = letters.iter();
    for (at, c) in word.char_indices() {
        if rest.len() == 0 {
            return Some(at);
        }
        for c in fold(c) {
            if rest.next().is_some_and(|expected| *expected != c) {
                return None;
            }
        }
    }
    (rest.len() == 0).then_some(word.len())
}

/// The same letters for the core's search.
fn fold(c: char) -> impl Iterator<Item = char> {
    c.to_lowercase().map(|c| if c == 'ё' { 'е' } else { c })
}

/// The part of the text to show, together with the first place that matters.
fn excerpt(text: &str, first: Option<Range<usize>>) -> Range<usize> {
    let back = |from: usize, letters: usize| {
        let mut starts = text[..from].char_indices().rev();
        starts.nth(letters - 1).map_or(0, |(at, _)| at)
    };
    let first = first.map_or(0, |first| first.start);
    let mut start = back(first, BEFORE).min(back(text.len(), EXCERPT));
    if start > 0 {
        // From the beginning of a word, if there is one.
        let space = text[start..first].find(char::is_whitespace);
        let word = space.map(|space| start + space);
        start = word.map_or(start, |space| {
            space + (text[space..].len() - text[space..].trim_start().len())
        });
    }
    let mut ends = text[start..].char_indices();
    let end = ends.nth(EXCERPT).map_or(text.len(), |(at, _)| start + at);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked<'a>(text: &'a str, words: &str) -> Vec<&'a str> {
        let places = matches(text, words).into_iter();
        places.map(|place| &text[place]).collect()
    }

    /// The same as the core finds.
    #[test]
    fn beginnings_of_words_are_marked() {
        for (text, words, expected) in [
            ("Завтра покормлю собаку", "СОБАК", vec!["собак"]),
            ("Ёлка, елка и ЕЛКИ", "ёлк", vec!["Ёлк", "елк", "ЕЛК"]),
            ("подсобака", "собака", vec![]),
            ("кот котик", "котик кот", vec!["кот", "котик"]),
            ("кто-то,кто", "кт", vec!["кт", "кт"]),
            ("раз два", "два, раз!", vec!["раз", "два"]),
            ("раз два", " -,", vec![]),
            ("İstanbul İ", "i", vec!["İ", "İ"]),
            ("straße", "strasse", vec![]),
            ("🐪 верблюд🐪", "вер", vec!["вер"]),
            ("", "кот", vec![]),
        ] {
            assert_eq!(marked(text, words), expected, "{text}: {words}");
        }
    }

    #[test]
    fn long_text_is_shown_around_the_first_match() {
        let short = "Завтра покормлю собаку";
        assert_eq!(excerpt(short, None), 0..short.len());
        let long = format!("{} кот {}", "слово ".repeat(100), "потом ".repeat(100));
        let first = matches(&long, "кот").remove(0);
        let part = excerpt(&long, Some(first.clone()));
        assert!(part.start < first.start && first.end < part.end);
        let shown = &long[part.clone()];
        assert!(shown.chars().count() <= 160);
        assert!(shown.starts_with("слово"), "words are whole: {shown}");
        let start = excerpt(&long, None);
        assert_eq!(start.start, 0);
        assert!(long[start].chars().count() <= 160);
        // One endless word.
        let long = "ё".repeat(1000);
        assert_eq!(long[excerpt(&long, Some(0..2))].chars().count(), 160);
        let word = format!("{}кот", "ы ".repeat(300));
        let first = matches(&word, "кот").remove(0);
        assert!(word[excerpt(&word, Some(first))].ends_with("кот"));
    }
}
