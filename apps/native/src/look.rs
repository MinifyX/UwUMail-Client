//! How the app looks before any setting exists: theme, contrast, motion and form factor from the
//! system and the environment, and a title bar that follows the app's theme (Windows).
//!
//! `UWUMAIL_THEME=light|dark|high-light|high-dark` overrides the theme, `UWUMAIL_MOTION=reduced|full`
//! the system's animation setting, `UWUMAIL_FORM=phone|tablet|desktop` simulates a form factor
//! (window size, 44 px targets, the layout).

/// The four themes of `Tokens` (uwu-slint): light, dark, high contrast light, high contrast dark.
pub const THEMES: [&str; 4] = ["light", "dark", "high-light", "high-dark"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Desktop,
    Tablet,
    Phone,
}

impl Form {
    pub fn parse(name: &str) -> Option<Form> {
        match name {
            "desktop" => Some(Form::Desktop),
            "tablet" => Some(Form::Tablet),
            "phone" => Some(Form::Phone),
            _ => None,
        }
    }

    /// The value of the windows' `forced-form` (Form in theme.slint).
    pub fn index(self) -> i32 {
        self as i32
    }

    /// A window of the size of such a device, in logical pixels.
    pub fn size(self) -> (f32, f32) {
        match self {
            Form::Desktop => (1280.0, 820.0),
            Form::Tablet => (1024.0, 768.0),
            Form::Phone => (400.0, 860.0),
        }
    }

    /// Phones and tablets are touched: every target grows to 44 px.
    pub fn touch(self) -> bool {
        self != Form::Desktop
    }
}

/// The settings the windows start with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// An index into THEMES, or `None` to keep what the window picked from the system's scheme.
    pub theme: Option<i32>,
    /// The system's high contrast is on: the window's light or dark theme becomes high contrast.
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub form: Option<Form>,
}

impl Look {
    pub fn from_env() -> Look {
        Look::resolve(
            std::env::var("UWUMAIL_THEME").ok().as_deref(),
            std::env::var("UWUMAIL_MOTION").ok().as_deref(),
            std::env::var("UWUMAIL_FORM").ok().as_deref(),
            system::high_contrast(),
            system::reduced_motion(),
        )
    }

    pub fn resolve(
        theme: Option<&str>,
        motion: Option<&str>,
        form: Option<&str>,
        high_contrast: bool,
        reduced_motion: bool,
    ) -> Look {
        let theme = theme.and_then(|t| THEMES.iter().position(|name| *name == t)).map(|i| i as i32);
        Look {
            theme,
            high_contrast: theme.is_none() && high_contrast,
            reduced_motion: match motion {
                Some("reduced") => true,
                Some("full") => false,
                _ => reduced_motion,
            },
            form: form.and_then(Form::parse),
        }
    }

    /// The theme to use when the window picked `scheme` (0 light, 1 dark) from the system.
    pub fn theme_for(&self, scheme: i32) -> i32 {
        match (self.theme, self.high_contrast) {
            (Some(theme), _) => theme,
            (None, true) => {
                if scheme == 1 {
                    3
                } else {
                    2
                }
            }
            (None, false) => scheme,
        }
    }
}

/// Theme 1 and 3 are dark.
pub fn is_dark(theme: i32) -> bool {
    theme == 1 || theme == 3
}

/// Paints the native title bar like the app: dark mode, the caption in `surface`, the title in
/// `ink`. Windows 11 only (older versions ignore the colours); a no-op elsewhere. Needs the
/// window to exist, so call it once it is shown.
pub fn title_bar(window: &slint::Window, theme: i32, caption: slint::Color, text: slint::Color) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use slint::winit_030::WinitWindowAccessor;
        use windows_sys::Win32::Graphics::Dwm::{
            DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
        };

        let hwnd = window.with_winit_window(|w| match w.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => Some(handle.hwnd.get()),
            _ => None,
        });
        let Some(Some(hwnd)) = hwnd else { return };
        let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
        let dark: i32 = is_dark(theme).into();
        let caption = colorref(caption);
        let text = colorref(text);
        // SAFETY: hwnd is the live top-level window winit made; each attribute gets a pointer to
        // a value of the size it expects (BOOL, COLORREF), valid for the duration of the call.
        unsafe {
            let size = std::mem::size_of::<u32>() as u32;
            DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), size);
            DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR as u32, (&raw const caption).cast(), size);
            DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR as u32, (&raw const text).cast(), size);
        }
    }
    #[cfg(not(windows))]
    let _ = (window, theme, caption, text);
}

/// 0x00BBGGRR.
pub fn colorref(color: slint::Color) -> u32 {
    u32::from(color.red()) | u32::from(color.green()) << 8 | u32::from(color.blue()) << 16
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
    };

    pub fn high_contrast() -> bool {
        let mut info = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        // SAFETY: SPI_GETHIGHCONTRAST fills a HIGHCONTRASTW whose cbSize is set.
        let ok = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, info.cbSize, (&raw mut info).cast(), 0) };
        ok != 0 && info.dwFlags & HCF_HIGHCONTRASTON != 0
    }

    /// "Animationen in Windows anzeigen" is off.
    pub fn reduced_motion() -> bool {
        let mut on: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL.
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        ok != 0 && on == 0
    }
}

#[cfg(not(windows))]
mod system {
    // shortcut: macOS, Linux and the phones get their settings in Phase 7 (accessibility
    // settings of each platform); until then UWUMAIL_THEME and UWUMAIL_MOTION.
    pub fn high_contrast() -> bool {
        false
    }

    pub fn reduced_motion() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_wins_over_the_system() {
        let look = Look::resolve(Some("high-dark"), Some("full"), Some("phone"), false, true);
        assert_eq!(look.theme, Some(3));
        assert!(!look.reduced_motion);
        assert_eq!(look.form, Some(Form::Phone));
        assert_eq!(look.theme_for(0), 3);
    }

    #[test]
    fn system_high_contrast_keeps_light_or_dark() {
        let look = Look::resolve(None, None, None, true, true);
        assert_eq!(look.theme_for(0), 2);
        assert_eq!(look.theme_for(1), 3);
        assert!(look.reduced_motion);
        assert_eq!(Look::resolve(Some("nonsense"), None, Some("watch"), false, false).theme_for(1), 1);
    }

    #[test]
    fn forms() {
        assert!(Form::Phone.touch() && Form::Tablet.touch() && !Form::Desktop.touch());
        assert!(Form::Phone.size().0 < 700.0);
        assert!(Form::Tablet.size().0 >= 700.0 && Form::Tablet.size().0 < 1100.0);
        assert_eq!(Form::Tablet.index(), 1);
    }

    #[test]
    fn colorref_is_bgr() {
        assert_eq!(colorref(slint::Color::from_rgb_u8(0x11, 0x22, 0x33)), 0x0033_2211);
    }
}
