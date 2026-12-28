//! The icon near the clock. While it is there, the program is running.

use std::error::Error;

use aravan_ui::scene::Logo;
use aravan_ui::words::{APP, tray as say};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::engine::Air;

pub enum Wish {
    Open,
    Quit,
}

/// Disappears together with the icon.
pub struct Tray {
    icon: TrayIcon,
    logo: Logo,
}

impl Tray {
    /// Call it on the main thread. Fails where there is no tray, which happens
    /// on Linux.
    pub fn new(logo: Logo) -> Result<(Tray, UnboundedReceiver<Wish>), Box<dyn Error>> {
        let open = MenuItem::new(say::OPEN, true, None);
        let quit = MenuItem::new(say::QUIT, true, None);
        let icon = TrayIconBuilder::new()
            .with_icon(icon(logo)?)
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
        Ok((Tray { icon, logo }, inbox))
    }

    pub fn wear(&mut self, logo: Logo) {
        if self.logo == logo {
            return;
        }
        self.logo = logo;
        if let Ok(icon) = icon(logo) {
            let _ = self.icon.set_icon(Some(icon));
        }
    }

    pub fn tell(&self, air: Air) {
        let _ = self.icon.set_tooltip(Some(tooltip(air)));
    }
}

fn icon(logo: Logo) -> Result<Icon, Box<dyn Error>> {
    let file: &[u8] = match logo {
        Logo::Face => include_bytes!("../icon/tray/face.png"),
        Logo::Bubble => include_bytes!("../icon/tray/bubble.png"),
        Logo::Phones => include_bytes!("../icon/tray/phones.png"),
        Logo::Humps => include_bytes!("../icon/tray/humps.png"),
        Logo::Line => include_bytes!("../icon/tray/line.png"),
        Logo::Sunset => include_bytes!("../icon/tray/sunset.png"),
        Logo::Loaf => include_bytes!("../icon/tray/loaf.png"),
        Logo::Rock => include_bytes!("../icon/tray/rock.png"),
    };
    let picture = image::load_from_memory(file)?.into_rgba8();
    let (width, height) = picture.dimensions();
    Ok(Icon::from_rgba(picture.into_raw(), width, height)?)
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
    fn every_logo_has_an_icon() {
        for logo in Logo::ALL {
            assert!(icon(logo).is_ok(), "{logo:?}");
        }
    }

    #[test]
    fn icon_says_what_friends_see() {
        let say = |in_a_room, shows| tooltip(Air { in_a_room, shows });
        assert_eq!(say(false, false), "ARAvan");
        assert_eq!(say(true, false), "ARAvan: ты в голосовой комнате");
        assert_eq!(say(true, true), "ARAvan: друзья видят твой экран");
    }
}
