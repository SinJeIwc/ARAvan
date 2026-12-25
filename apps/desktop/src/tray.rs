//! The icon near the clock. While it is there, the program is running.

use aravan_ui::words::tray as say;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const PICTURE: &[u8] = include_bytes!("../icon/tray.png");

pub enum Wish {
    Open,
    Quit,
}

/// Disappears together with the icon.
pub struct Tray {
    _icon: TrayIcon,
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
            .with_tooltip(aravan_ui::words::APP)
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
        Ok((Tray { _icon: icon }, inbox))
    }
}
