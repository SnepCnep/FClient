//! The in-game overlay's pure parts: the shortcut text and where its windows go. The overlay itself is ordinary
//! always-on-top windows over the game's window (the app's `overlay` module) and a Windows hotkey (RegisterHotKey,
//! not a keyboard hook): nothing is drawn in, injected into or read from FiveM.

use crate::settings::Position;

/// The shortcut v1 used.
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+F";

/// A shortcut as the hotkey registration reads it ("Ctrl+Shift+F"; Win is called Super there), or None when it isn't
/// one: at least one of Ctrl / Shift / Alt / Win, then exactly one other key (a letter, digit, F-key or key name).
pub fn hotkey_for_registration(text: &str) -> Option<String> {
    let mut modifiers = Vec::new();
    let mut key = None;
    for part in text.split('+').map(str::trim) {
        if part.is_empty() || key.is_some() {
            return None;
        }
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers.push("Ctrl"),
            "shift" => modifiers.push("Shift"),
            "alt" => modifiers.push("Alt"),
            "win" | "windows" | "super" => modifiers.push("Super"),
            _ => key = Some(part),
        }
    }
    let key = key?;
    if modifiers.is_empty() || key.len() > 16 || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    modifiers.dedup();
    Some(format!("{}+{key}", modifiers.join("+")))
}

/// A rectangle on the screen, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    fn right(&self) -> i32 {
        self.x + self.width
    }
    fn bottom(&self) -> i32 {
        self.y + self.height
    }
}

/// Where a window of `size` goes: where it was dragged to (kept on a screen, after a resolution or monitor change),
/// or else its default spot in the work area (the screen without the taskbar). `corner`: "top-left", "top-right",
/// "bottom-left" or "bottom-right"; `margin` keeps it off the edges.
pub fn place(saved: Option<Position>, size: (i32, i32), corner: &str, area: Rect, screens: &[Rect], margin: i32) -> Position {
    let (width, height) = size;
    if let Some(saved) = saved {
        // The screen it's (mostly) on, or else the one it was nearest to.
        let centre = (saved.x + width / 2, saved.y + height / 2);
        let screen = screens
            .iter()
            .min_by_key(|s| {
                let dx = (s.x - centre.0).max(centre.0 - s.right()).max(0) as i64;
                let dy = (s.y - centre.1).max(centre.1 - s.bottom()).max(0) as i64;
                dx * dx + dy * dy
            })
            .copied()
            .unwrap_or(area);
        return Position {
            x: saved.x.clamp(screen.x, (screen.right() - width).max(screen.x)),
            y: saved.y.clamp(screen.y, (screen.bottom() - height).max(screen.y)),
        };
    }
    let x = if corner.ends_with("left") { area.x + margin } else { area.right() - width - margin };
    let y = if corner.starts_with("bottom") { area.bottom() - height - margin } else { area.y + margin };
    Position { x: x.max(area.x), y: y.max(area.y) }
}

/// Shows a window without taking focus from the one in front (the game), on top of other always-on-top windows; or
/// hides it. For the widget and notifications, which must never take the keyboard or mouse from the game.
pub fn show_without_focus(window: isize, show: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
        };
        if window == 0 {
            return;
        }
        let hwnd = window as windows_sys::Win32::Foundation::HWND;
        // SAFETY: a window handle of our own; Windows ignores one that no longer exists.
        unsafe {
            if show {
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (window, show);
}

/// Whether a window is on screen right now, as Windows says (not what we last asked for: the widget and notifications
/// are shown with [`show_without_focus`], so the window library's own idea of it is wrong for them).
pub fn is_visible(window: isize) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        // SAFETY: a window handle of our own; false for one that no longer exists.
        window != 0 && unsafe { IsWindowVisible(window as windows_sys::Win32::Foundation::HWND) } != 0
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        false
    }
}

/// Lets clicks go through a window to whatever is under it (the game), or not (to drag it). Done here rather than with
/// the window library: any window setting changed there makes it also show or hide the window by its own record of
/// whether it's visible, which hides a window shown with [`show_without_focus`] (or takes focus for it).
pub fn set_click_through(window: isize, through: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SWP_NOZORDER, WS_EX_LAYERED, WS_EX_TRANSPARENT,
        };
        if window == 0 {
            return;
        }
        let hwnd = window as windows_sys::Win32::Foundation::HWND;
        // The same two styles the window library uses for "ignore the mouse".
        let bits = WS_EX_TRANSPARENT | WS_EX_LAYERED;
        // SAFETY: a window handle of our own; Windows ignores one that no longer exists. Only the two styles change.
        unsafe {
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            let wanted = if through { style | bits } else { style & !bits };
            if wanted != style {
                SetWindowLongW(hwnd, GWL_EXSTYLE, wanted as i32);
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, flags);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = (window, through);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_need_a_modifier_and_one_key() {
        assert_eq!(hotkey_for_registration("Ctrl+Shift+F").as_deref(), Some("Ctrl+Shift+F"));
        assert_eq!(hotkey_for_registration(" ctrl + alt + F5 ").as_deref(), Some("Ctrl+Alt+F5"));
        assert_eq!(hotkey_for_registration("Win+Home").as_deref(), Some("Super+Home"));
        assert_eq!(hotkey_for_registration("Ctrl+1").as_deref(), Some("Ctrl+1"));
        for bad in ["", "F", "Ctrl", "Ctrl+Shift", "Ctrl+F+G", "Ctrl++F", "Ctrl+F;rm", "Ctrl+ÿ"] {
            assert_eq!(hotkey_for_registration(bad), None, "{bad}");
        }
    }

    const SCREEN: Rect = Rect { x: 0, y: 0, width: 1920, height: 1080 };
    const AREA: Rect = Rect { x: 0, y: 0, width: 1920, height: 1040 };

    #[test]
    fn windows_go_to_their_corner_by_default() {
        assert_eq!(place(None, (300, 100), "top-right", AREA, &[SCREEN], 8), Position { x: 1612, y: 8 });
        assert_eq!(place(None, (300, 100), "bottom-left", AREA, &[SCREEN], 8), Position { x: 8, y: 932 });
    }

    #[test]
    fn a_dragged_window_stays_on_a_screen() {
        assert_eq!(place(Some(Position { x: 100, y: 200 }), (300, 100), "top-left", AREA, &[SCREEN], 8), Position { x: 100, y: 200 });
        // Off the right edge (a smaller resolution now): pulled back in.
        assert_eq!(place(Some(Position { x: 2500, y: 200 }), (300, 100), "top-left", AREA, &[SCREEN], 8), Position { x: 1620, y: 200 });
        // On a second screen to the left: stays there.
        let left = Rect { x: -1280, y: 0, width: 1280, height: 1024 };
        assert_eq!(place(Some(Position { x: -1000, y: 50 }), (300, 100), "top-left", AREA, &[SCREEN, left], 8), Position { x: -1000, y: 50 });
        // That screen is gone: onto the one left.
        assert_eq!(place(Some(Position { x: -1000, y: 50 }), (300, 100), "top-left", AREA, &[SCREEN], 8), Position { x: 0, y: 50 });
    }
}
