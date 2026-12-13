//! Windows 11 colours, measured from the real shell at light/dark, solid (no transparency).
use crate::gfx::col;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Gdi::{GetSysColor, COLOR_WINDOW, COLOR_WINDOWTEXT};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub accent: u32, // AccentFillColorDefault for the current mode
    pub hc: Option<(u32, u32)>, // Windows high contrast is on: its (window, text) colours
}

/// File manager process: follow the apps' light/dark setting and text size instead of the taskbar's.
pub static FILES: AtomicBool = AtomicBool::new(false);
/// Windows Settings > Accessibility > Text size, in percent (100 to 225). Stays 100 for the shell.
static TEXT: AtomicU32 = AtomicU32::new(100);

pub fn text_scale() -> f32 {
    TEXT.load(Relaxed) as f32 / 100.0
}

/// Read the text size again. True when it changed.
pub fn reload_text() -> bool {
    if !FILES.load(Relaxed) {
        return false;
    }
    let v = std::env::var("QUANTOS_TEXT").ok().and_then(|v| v.parse().ok()); // for tests
    let v = v.or_else(|| reg_dword(r"Software\Microsoft\Accessibility", "TextScaleFactor")).unwrap_or(100).clamp(100, 225);
    TEXT.swap(v, Relaxed) != v
}

fn high_contrast() -> Option<(u32, u32)> {
    if std::env::var("QUANTOS_THEME").map(|v| v == "contrast").unwrap_or(false) {
        return Some((0x000000, 0xFFFFFF)); // for tests
    }
    unsafe {
        let mut h = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some(&mut h as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        if h.dwFlags.0 & HCF_HIGHCONTRASTON.0 == 0 {
            return None;
        }
        let rgb = |i| {
            let c = GetSysColor(i); // 0x00BBGGRR
            (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF)
        };
        Some((rgb(COLOR_WINDOW), rgb(COLOR_WINDOWTEXT)))
    }
}

pub fn reg_dword(path: &str, name: &str) -> Option<u32> {
    unsafe {
        let mut v = 0u32;
        let mut sz = 4u32;
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as *mut _),
            Some(&mut sz),
        )
        .ok()
        .ok()?;
        Some(v)
    }
}

fn reg_binary(path: &str, name: &str) -> Option<Vec<u8>> {
    unsafe {
        let mut buf = vec![0u8; 64];
        let mut sz = buf.len() as u32;
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            &HSTRING::from(name),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut sz),
        )
        .ok()
        .ok()?;
        buf.truncate(sz as usize);
        Some(buf)
    }
}

impl Theme {
    pub fn load() -> Theme {
        let p = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        let key = if FILES.load(Relaxed) { "AppsUseLightTheme" } else { "SystemUsesLightTheme" };
        let hc = high_contrast();
        let dark = match hc {
            Some((bg, _)) => (bg >> 16 & 0xFF) + (bg >> 8 & 0xFF) + (bg & 0xFF) < 384,
            None => reg_dword(p, key).map(|v| v == 0).unwrap_or(false),
        };
        // AccentPalette = 8 RGBA entries: light3 light2 light1 base dark1 dark2 dark3 ...
        let pal = reg_binary(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Accent", "AccentPalette");
        let pick = |i: usize, def: u32| -> u32 {
            match &pal {
                Some(p) if p.len() >= (i + 1) * 4 => {
                    ((p[i * 4] as u32) << 16) | ((p[i * 4 + 1] as u32) << 8) | p[i * 4 + 2] as u32
                }
                _ => def,
            }
        };
        let accent = if dark { pick(1, 0x60CDFF) } else { pick(4, 0x005FB8) };
        let accent = hc.map(|h| h.1).unwrap_or(accent);
        Theme { dark, accent, hc }
    }

    /// High contrast: the text colour at `a` over the window colour. None otherwise.
    pub fn hc_mix(&self, a: f32) -> Option<D2D1_COLOR_F> {
        self.hc.map(|(bg, fg)| {
            let ch = |s: u32| ((fg >> s & 0xFF) as f32 * a + (bg >> s & 0xFF) as f32 * (1.0 - a)).round() as u32;
            col(ch(16) << 16 | ch(8) << 8 | ch(0), 1.0)
        })
    }

    fn m(&self, light: u32, dark: u32) -> D2D1_COLOR_F {
        col(if self.dark { dark } else { light }, 1.0)
    }
    fn ma(&self, light: (u32, f32), dark: (u32, f32)) -> D2D1_COLOR_F {
        let (c, a) = if self.dark { dark } else { light };
        col(c, a)
    }

    // ---- taskbar ----
    pub fn taskbar(&self) -> D2D1_COLOR_F {
        self.m(0xEEEEEE, 0x1C1C1C)
    }
    pub fn taskbar_line(&self) -> D2D1_COLOR_F {
        self.ma((0x000000, 0.08), (0xFFFFFF, 0.08))
    }
    pub fn btn_hover(&self) -> D2D1_COLOR_F {
        self.ma((0xFFFFFF, 0.55), (0xFFFFFF, 0.06))
    }
    pub fn btn_active(&self) -> D2D1_COLOR_F {
        self.ma((0xFFFFFF, 0.70), (0xFFFFFF, 0.09))
    }
    pub fn btn_border(&self) -> D2D1_COLOR_F {
        self.ma((0x000000, 0.06), (0xFFFFFF, 0.05))
    }
    pub fn pill(&self) -> D2D1_COLOR_F {
        self.m(0x898989, 0x9D9D9D)
    }
    pub fn accent(&self) -> D2D1_COLOR_F {
        col(self.accent, 1.0)
    }
    pub fn on_accent(&self) -> D2D1_COLOR_F {
        self.m(0xFFFFFF, 0x000000)
    }

    // ---- text ----
    pub fn text(&self) -> D2D1_COLOR_F {
        self.m(0x1A1A1A, 0xFFFFFF)
    }
    pub fn text2(&self) -> D2D1_COLOR_F {
        self.m(0x5F5F5F, 0xC8C8C8)
    }
    pub fn text3(&self) -> D2D1_COLOR_F {
        self.m(0x5F5F5F, 0xB4B4B4)
    }

    // ---- start / flyouts ----
    pub fn panel(&self) -> D2D1_COLOR_F {
        self.m(0xF2F2F2, 0x242424)
    }
    pub fn panel_band(&self) -> D2D1_COLOR_F {
        self.m(0xEEEEEE, 0x1F1F1F)
    }
    pub fn panel_line(&self) -> D2D1_COLOR_F {
        self.m(0xE0E0E0, 0x161616)
    }
    pub fn panel_border(&self) -> D2D1_COLOR_F {
        self.ma((0x000000, 0.12), (0x000000, 0.45))
    }
    pub fn item_hover(&self) -> D2D1_COLOR_F {
        self.ma((0xFFFFFF, 0.70), (0xFFFFFF, 0.06))
    }
    pub fn item_press(&self) -> D2D1_COLOR_F {
        self.ma((0xFFFFFF, 0.40), (0xFFFFFF, 0.04))
    }
    pub fn card(&self) -> D2D1_COLOR_F {
        self.ma((0xFFFFFF, 0.50), (0xFFFFFF, 0.05))
    }
    pub fn card_border(&self) -> D2D1_COLOR_F {
        self.ma((0x000000, 0.06), (0x000000, 0.10))
    }
    pub fn input(&self) -> D2D1_COLOR_F {
        self.m(0xFBFBFB, 0x2D2D2D)
    }
    pub fn input_border(&self) -> D2D1_COLOR_F {
        self.ma((0x000000, 0.08), (0xFFFFFF, 0.07))
    }
    pub fn avatar(&self) -> D2D1_COLOR_F {
        self.m(0xFAFAFA, 0x3A3A3A)
    }
    pub fn focus(&self) -> D2D1_COLOR_F {
        self.m(0x000000, 0xFFFFFF)
    }
    pub fn slider_track(&self) -> D2D1_COLOR_F {
        self.ma((0x000000, 0.45), (0xFFFFFF, 0.55))
    }
}
