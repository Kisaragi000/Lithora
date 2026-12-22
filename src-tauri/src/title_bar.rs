//! The window frame on Windows.
//!
//! The system title bar is turned off: it repeated Lithora's logo and name right above the
//! app's own header, which now carries minimize, maximize and close (WindowControls.tsx) and
//! moves the window when dragged. The window keeps its shadow and resize edges, and on
//! Windows 11 its thin border gets the header's border color. If the frame ever comes back
//! (an old system), the window's theme and these caption colors keep it in Lithora's style.

/// Light or dark, as chosen in Settings ("system" follows the computer), for the window's frame
/// and the system's dialogs. `dark` is what the choice comes to now.
#[tauri::command]
pub fn window_theme(window: tauri::WebviewWindow, choice: String, dark: bool) {
    let theme = match choice.as_str() {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        _ => None,
    };
    let _ = window.set_theme(theme);
    set_colors(&window, dark);
}

#[cfg(windows)]
pub fn apply(window: &tauri::WebviewWindow) {
    let _ = window.set_decorations(false);
    let _ = window.set_shadow(true);
}

#[cfg(windows)]
fn set_colors(window: &tauri::WebviewWindow, dark: bool) {
    use std::ffi::c_void;
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute,
    };

    // COLORREF is 0x00BBGGRR.
    const fn colorref(rgb: u32) -> u32 {
        ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)
    }
    // The app header's background, its text (the logo's navy) and its bottom border, as in
    // index.css.
    let [caption, text, border] = if dark { [0x1B222B, 0xCFE1F3, 0x333F4C] } else { [0xFFFFFF, 0x083B69, 0xE2E8F0] }.map(colorref);

    let Ok(hwnd) = window.hwnd() else { return };
    for (attribute, color) in [
        (DWMWA_CAPTION_COLOR, caption),
        (DWMWA_TEXT_COLOR, text),
        (DWMWA_BORDER_COLOR, border),
    ] {
        // Windows 10 doesn't know these attributes and returns an error; the theme covers it.
        unsafe {
            DwmSetWindowAttribute(
                hwnd.0 as _,
                attribute as u32,
                &color as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn apply(_window: &tauri::WebviewWindow) {}

#[cfg(not(windows))]
fn set_colors(_window: &tauri::WebviewWindow, _dark: bool) {}
