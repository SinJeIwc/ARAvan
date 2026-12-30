//! What the group is called. Whoever may call it something else clicks on the
//! name.

use aravan_protocol::Right;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div};
use tokio::sync::mpsc::UnboundedSender;

use crate::board::{Answer, Kind, Naming};
use crate::link::{Command, Group};
use crate::look::{self, dp, gives_way};
use crate::words::{group as say, household, welcome};

/// In the bar over the window.
pub fn title(group: &Group, commands: &UnboundedSender<Command>, cx: &App) -> AnyElement {
    let air = look::air(cx);
    let name = div().truncate().child(group.name.clone());
    if !may_rename(group) {
        return name.text_color(air.muted).into_any_element();
    }
    let (now, commands) = (group.name.clone(), commands.clone());
    let button = Button::new("group-name")
        .active(gives_way)
        .custom(air.button(cx))
        .accessibility_label(format!("{}. {}", group.name, household::RENAME))
        .tooltip(household::RENAME)
        .max_w_full()
        .h(dp(28.))
        .px(dp(8.))
        .child(name)
        .on_click(move |_, window, cx| ask(&now, &commands, window, cx));
    // The name stays where it is for the others. Without the last one the
    // person would drag the window.
    div()
        .min_w_0()
        .ml(dp(-8.))
        .occlude()
        .child(button)
        .into_any_element()
}

pub fn may_rename(group: &Group) -> bool {
    group.is_heard() && group.may(Right::NameGroup)
}

pub fn ask(now: &str, commands: &UnboundedSender<Command>, window: &mut Window, cx: &mut App) {
    let kind = Kind {
        icon: IconName::UsersRound,
        suggests: 0,
        name: household::RENAME,
        nameless: household::RENAME,
        field: welcome::GROUP,
        example: welcome::GROUP_EXAMPLE,
    };
    let naming = Naming {
        kinds: vec![kind],
        special: None,
        chosen: 0,
        name: Some(now.to_string()),
        act: say::SAVE,
        delete: None,
        dress: None,
    };
    let commands = commands.clone();
    let then = move |answer, _: &mut Window, _: &mut App| {
        if let Answer::Name { name, .. } = answer {
            let _ = commands.send(Command::RenameGroup(name));
        }
    };
    naming.ask(then, window, cx);
}
