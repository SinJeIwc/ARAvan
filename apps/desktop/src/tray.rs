//! The icon near the clock. While it is there, the program is running.

use aravan_ui::words::{APP, tray as say};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::engine::Air;

const PICTURE: &[u8] = include_bytes!("../icon/tray.png");

pub enum Wish {
    Open,
    Quit,
}

/// Disappears together with the icon.
pub struct Tray {
    icon: TrayIcon,
}

impl Tray {
    /// Call it on the main thread. Fails where there is no tray, which happens
    /// on Linux.
    pub fn new() -> Result<(Tray, UnboundedReceiver<Wish>), Box<dyn std::error::Error>> {
        let picture = image::load_from_memory(PICTURE)?.into_rgba8();
        let (width, height) = picture.dimensions();
        let open = MenuItem::new(say::OPEN, true, None);
        let quit = MenuItem::new(say::QUIT, true, None);
        let icon = TrayIconBuilder::new()
            .with_icon(Icon::from_rgba(picture.into_raw(), width, height)?)
            .with_tooltip(APP)
            .with_menu(Box::new(Menu::with_items(&[&open, &quit])?))
            .with_menu_on_left_click(false)
            .build()?;

        let (wishes, inbox) = unbounded_channel();
        let clicks = wishes.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let _ = clicks.send(Wish::Open);
            }
        }));
        let quit = quit.id().clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let wish = match event.id == quit {
                true => Wish::Quit,
                false => Wish::Open,
            };
            let _ = wishes.send(wish);
        })));
        Ok((Tray { icon }, inbox))
    }

    pub fn tell(&self, air: Air) {
        let _ = self.icon.set_tooltip(Some(tooltip(air)));
    }
}

fn tooltip(air: Air) -> String {
    match air {
        Air { shows: true, .. } => format!("{APP}: {}", say::SHOWS),
        Air {
            in_a_room: true, ..
        } => format!("{APP}: {}", say::IN_A_ROOM),
        _ => APP.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_says_what_friends_see() {
        let say = |in_a_room, shows| tooltip(Air { in_a_room, shows });
        assert_eq!(say(false, false), "ARAvan");
        assert_eq!(say(true, false), "ARAvan: ты в голосовой комнате");
        assert_eq!(say(true, true), "ARAvan: друзья видят твой экран");
    }
}
