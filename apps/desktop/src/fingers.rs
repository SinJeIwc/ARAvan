//! The key to talk works while another window is in front, for example a game.
//! We do not take the key away from anybody, we only ask the system whether it
//! is down. The numbers of the keys are those of Windows.

use std::time::Duration;

/// Closes the choice of a key, so it cannot be one.
pub const ESCAPE: u8 = 0x1b;

pub trait Fingers: Send + Sync {
    /// Whether the system tells about keys at all.
    fn can_look(&self) -> bool;

    fn is_down(&self, key: u8) -> bool;

    /// How long nobody has touched the mouse or the keyboard. `None` if the
    /// system does not tell.
    fn idle(&self) -> Option<Duration>;
}

/// The real one.
pub struct Keyboard;

/// What is written on the key. The keys without a name cannot be chosen.
pub fn name(key: u8) -> Option<String> {
    let name = match key {
        0x30..=0x39 | 0x41..=0x5a => return Some(char::from(key).into()),
        0x60..=0x69 => return Some(format!("{} справа", key - 0x60)),
        0x70..=0x87 => return Some(format!("F{}", key - 0x6f)),
        0x04 => "Колёсико мыши",
        0x05 => "Боковая кнопка мыши",
        0x06 => "Вторая боковая кнопка мыши",
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0d => "Enter",
        0x13 => "Pause",
        0x14 => "Caps Lock",
        0x20 => "Пробел",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Стрелка влево",
        0x26 => "Стрелка вверх",
        0x27 => "Стрелка вправо",
        0x28 => "Стрелка вниз",
        0x2d => "Insert",
        0x2e => "Delete",
        0x5d => "Меню",
        0x6a => "* справа",
        0x6b => "+ справа",
        0x6d => "- справа",
        0x6e => ". справа",
        0x6f => "/ справа",
        0x90 => "Num Lock",
        0x91 => "Scroll Lock",
        0xa0 => "Левый Shift",
        0xa1 => "Правый Shift",
        0xa2 => "Левый Ctrl",
        0xa3 => "Правый Ctrl",
        0xa4 => "Левый Alt",
        0xa5 => "Правый Alt",
        0xba => ";",
        0xbb => "=",
        0xbc => ",",
        0xbd => "-",
        0xbe => ".",
        0xbf => "/",
        0xc0 => "Ё",
        0xdb => "[",
        0xdc => "\\",
        0xdd => "]",
        0xde => "'",
        0xe2 => "\\ слева",
        _ => return None,
    };
    Some(name.into())
}

pub fn choosable() -> impl Iterator<Item = u8> {
    (0..=u8::MAX).filter(|key| name(*key).is_some())
}

#[cfg(not(windows))]
impl Fingers for Keyboard {
    fn can_look(&self) -> bool {
        false
    }

    fn is_down(&self, _: u8) -> bool {
        false
    }

    fn idle(&self) -> Option<Duration> {
        idle()
    }
}

#[cfg(target_os = "macos")]
fn idle() -> Option<Duration> {
    use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGEventType};

    // The headers of the system call it `kCGAnyInputEventType`.
    let any = CGEventType(u32::MAX);
    let state = CGEventSourceStateID::HIDSystemState;
    let seconds = CGEventSource::seconds_since_last_event_type(state, any);
    Duration::try_from_secs_f64(seconds).ok()
}

/// Every desktop of Linux has a way of its own, and some have none.
#[cfg(not(any(windows, target_os = "macos")))]
fn idle() -> Option<Duration> {
    None
}

#[cfg(windows)]
impl Fingers for Keyboard {
    fn can_look(&self) -> bool {
        true
    }

    fn is_down(&self, key: u8) -> bool {
        let known = windows::KEYS.iter();
        let mut same = known.filter(|known| known.raw() == u16::from(key));
        same.next()
            .is_some_and(|key| winsafe::GetAsyncKeyState(*key))
    }

    fn idle(&self) -> Option<Duration> {
        let touched = winsafe::GetLastInputInfo().ok()?.dwTime;
        // Both clocks begin anew every 49 days.
        let now = winsafe::GetTickCount64() as u32;
        Some(Duration::from_millis(now.wrapping_sub(touched).into()))
    }
}

#[cfg(windows)]
mod windows {
    use winsafe::co::VK;

    /// The library makes no key out of a number without `unsafe`.
    #[rustfmt::skip]
    pub const KEYS: &[VK] = &[
        VK::MBUTTON, VK::XBUTTON1, VK::XBUTTON2, VK::BACK, VK::TAB, VK::RETURN, VK::PAUSE,
        VK::CAPITAL, VK::ESCAPE, VK::SPACE, VK::PRIOR, VK::NEXT, VK::END, VK::HOME, VK::LEFT,
        VK::UP, VK::RIGHT, VK::DOWN, VK::INSERT, VK::DELETE, VK::CHAR_0, VK::CHAR_1, VK::CHAR_2,
        VK::CHAR_3, VK::CHAR_4, VK::CHAR_5, VK::CHAR_6, VK::CHAR_7, VK::CHAR_8, VK::CHAR_9,
        VK::CHAR_A, VK::CHAR_B, VK::CHAR_C, VK::CHAR_D, VK::CHAR_E, VK::CHAR_F, VK::CHAR_G,
        VK::CHAR_H, VK::CHAR_I, VK::CHAR_J, VK::CHAR_K, VK::CHAR_L, VK::CHAR_M, VK::CHAR_N,
        VK::CHAR_O, VK::CHAR_P, VK::CHAR_Q, VK::CHAR_R, VK::CHAR_S, VK::CHAR_T, VK::CHAR_U,
        VK::CHAR_V, VK::CHAR_W, VK::CHAR_X, VK::CHAR_Y, VK::CHAR_Z, VK::APPS, VK::NUMPAD0,
        VK::NUMPAD1, VK::NUMPAD2, VK::NUMPAD3, VK::NUMPAD4, VK::NUMPAD5, VK::NUMPAD6, VK::NUMPAD7,
        VK::NUMPAD8, VK::NUMPAD9, VK::MULTIPLY, VK::ADD, VK::SUBTRACT, VK::DECIMAL, VK::DIVIDE,
        VK::F1, VK::F2, VK::F3, VK::F4, VK::F5, VK::F6, VK::F7, VK::F8, VK::F9, VK::F10, VK::F11,
        VK::F12, VK::F13, VK::F14, VK::F15, VK::F16, VK::F17, VK::F18, VK::F19, VK::F20, VK::F21,
        VK::F22, VK::F23, VK::F24, VK::NUMLOCK, VK::SCROLL, VK::LSHIFT, VK::RSHIFT, VK::LCONTROL,
        VK::RCONTROL, VK::LMENU, VK::RMENU, VK::OEM_1, VK::OEM_PLUS, VK::OEM_COMMA, VK::OEM_MINUS,
        VK::OEM_PERIOD, VK::OEM_2, VK::OEM_3, VK::OEM_4, VK::OEM_5, VK::OEM_6, VK::OEM_7,
        VK::OEM_102,
    ];
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_key_has_its_own_name() {
        let names: HashSet<_> = choosable().map(|key| name(key).unwrap()).collect();
        assert_eq!(names.len(), choosable().count());
        assert_eq!(name(b'V').unwrap(), "V");
        assert_eq!(name(0x7c).unwrap(), "F13");
        assert_eq!(name(0x65).unwrap(), "5 справа");
    }

    #[test]
    fn clicks_and_escape_cannot_be_chosen() {
        let (left, right) = (0x01, 0x02);
        assert!(!choosable().any(|key| [left, right, ESCAPE].contains(&key)));
        // Both hands press these, together with the one of the hand itself.
        let any_shift_control_or_alt = 0x10..=0x12;
        assert!(!choosable().any(|key| any_shift_control_or_alt.contains(&key)));
    }

    #[cfg(windows)]
    #[test]
    fn system_can_be_asked_about_every_key() {
        let is_known = |key: u8| windows::KEYS.iter().any(|vk| vk.raw() == u16::from(key));
        assert!(choosable().chain([ESCAPE]).all(is_known));
    }

    /// It only grows until somebody comes.
    #[cfg(windows)]
    #[test]
    fn system_tells_how_long_nobody_was_here() {
        let before = Keyboard.idle().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let after = Keyboard.idle().unwrap();
        assert!(after >= before + Duration::from_millis(30) || after < Duration::from_millis(60));
    }
}
