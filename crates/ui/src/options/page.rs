//! What is behind a tab of the settings.
//!
//! Most of them change at once, because only the person sees that. What the
//! friends will see waits until it is saved: such a page tells about it in
//! [`Page::unsaved`], and the settings show the bar with the buttons and ask
//! whoever leaves.

use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, Context, Entity, SharedString, Window};

use super::unsaved::Unsaved;
use crate::link::{Group, Update};

pub trait Page: Render {
    /// One line under the name of the tab.
    fn lead(&self) -> SharedString;

    /// It is before the eyes now.
    fn begin(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn end(&mut self, _: &mut Context<Self>) {}

    fn hear(&mut self, _: &Update, _: &mut Window, _: &mut Context<Self>) {}

    fn regroup(&mut self, _: &Group, _: &mut Context<Self>) {}

    /// Whatever key is pressed now does nothing in the window.
    fn keeps_keys(&self) -> bool {
        false
    }

    /// What the friends do not know yet.
    fn unsaved(&self, _: &App) -> Option<Unsaved> {
        None
    }

    fn save(&mut self, _: &mut Context<Self>) {}

    fn forget(&mut self, _: &mut Context<Self>) {}
}

/// Any [`Page`], whichever it is.
pub trait Leaf {
    fn view(&self) -> AnyView;
    fn lead(&self, cx: &App) -> SharedString;
    fn begin(&self, window: &mut Window, cx: &mut App);
    fn end(&self, cx: &mut App);
    fn hear(&self, update: &Update, window: &mut Window, cx: &mut App);
    fn regroup(&self, group: &Group, cx: &mut App);
    fn keeps_keys(&self, cx: &App) -> bool;
    fn unsaved(&self, cx: &App) -> Option<Unsaved>;
    fn save(&self, cx: &mut App);
    fn forget(&self, cx: &mut App);
}

impl<P: Page> Leaf for Entity<P> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn lead(&self, cx: &App) -> SharedString {
        self.read(cx).lead()
    }

    fn begin(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |page, cx| page.begin(window, cx));
    }

    fn end(&self, cx: &mut App) {
        self.update(cx, |page, cx| page.end(cx));
    }

    fn hear(&self, update: &Update, window: &mut Window, cx: &mut App) {
        self.update(cx, |page, cx| page.hear(update, window, cx));
    }

    fn regroup(&self, group: &Group, cx: &mut App) {
        self.update(cx, |page, cx| page.regroup(group, cx));
    }

    fn keeps_keys(&self, cx: &App) -> bool {
        self.read(cx).keeps_keys()
    }

    fn unsaved(&self, cx: &App) -> Option<Unsaved> {
        self.read(cx).unsaved(cx)
    }

    fn save(&self, cx: &mut App) {
        self.update(cx, |page, cx| page.save(cx));
    }

    fn forget(&self, cx: &mut App) {
        self.update(cx, |page, cx| page.forget(cx));
    }
}
