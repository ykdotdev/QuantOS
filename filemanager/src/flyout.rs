//! Taskbar flyouts: calendar, quick settings, hidden tray icons, and live window previews.
#![allow(static_mut_refs)]

use crate::gfx::{col, Align, Canvas};
use crate::{apps, sys, taskbar, tray};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetCapture, ReleaseCapture};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    None,
    Calendar,
    Quick,
    Overflow,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum FHit {
    None,
    Prev,
    Next,
    Today,
    Tile(usize),
    Mute,
    Slider,
    Settings,
    Tray(usize),
}

struct Fl {
    hwnd: HWND,
    canvas: Canvas,
    kind: Kind,
    last_hide: u32,
    last_kind: Kind,
    hover: FHit,
    month: (i32, i32), // (year, month 1..12) shown in the calendar
    dragging: bool,
}

struct Pv {
    hwnd: HWND,
    canvas: Canvas,
    group: usize,
    wins: Vec<HWND>,
    thumbs: Vec<isize>,
    hover: Option<usize>,
    hover_close: bool,
    sticky: bool,
}

static mut FL: Option<Fl> = None;
static mut PV: Option<Pv> = None;

fn fl() -> &'static mut Fl {
    unsafe { FL.as_mut().unwrap() }
}
fn pv() -> &'static mut Pv {
    unsafe { PV.as_mut().unwrap() }
}

pub fn open_kind() -> Kind {
    unsafe { FL.as_ref().map(|f| f.kind).unwrap_or(Kind::None) }
}

pub fn create() {
    unsafe {
        crate::register_class(w!("SlimFlyout"), Some(proc_), false);
        let h = crate::create_popup(w!("SlimFlyout"), WS_EX_TOPMOST | WS_EX_LAYERED);
        let now = sys::now();
        FL = Some(Fl {
            hwnd: h,
            canvas: Canvas::new_layered(h, 8.0),
            kind: Kind::None,
            last_hide: 0,
            last_kind: Kind::None,
            hover: FHit::None,
            month: (now.wYear as i32, now.wMonth as i32),
            dragging: false,
        });
        crate::register_class(w!("SlimPreview"), Some(pv_proc), false);
        let p = crate::create_popup(w!("SlimPreview"), WS_EX_TOPMOST | WS_EX_NOACTIVATE);
        crate::round_corners(p, false);
        PV = Some(Pv {
            hwnd: p,
            canvas: Canvas::new(p),
            group: 0,
            wins: vec![],
            thumbs: vec![],
            hover: None,
            hover_close: false,
            sticky: false,
        });
    }
}

pub fn on_theme() {
    crate::round_corners(pv().hwnd, false);
    fl().canvas.forget_all();
    pv().canvas.forget_all();
}

fn size_of(k: Kind) -> (f32, f32) {
    match k {
        Kind::Calendar => (334.0, 520.0),
        Kind::Quick => (360.0, 252.0),
        Kind::Overflow => {
            let n = tray::visible().len().max(1);
            let cols = n.min(5);
            let rows = n.div_ceil(5);
            (cols as f32 * 40.0 + 16.0, rows as f32 * 40.0 + 16.0)
        }
        Kind::None => (10.0, 10.0),
    }
}

pub fn toggle(k: Kind) {
    let f = fl();
    if f.kind == k {
        hide();
        return;
    }
    if f.last_kind == k && unsafe { GetTickCount() }.wrapping_sub(f.last_hide) < 250 {
        return;
    }
    show(k);
}

fn show(k: Kind) {
    crate::start::hide();
    hide_preview();
    let f = fl();
    f.kind = k;
    f.hover = FHit::None;
    if k == Kind::Calendar {
        let now = sys::now();
        f.month = (now.wYear as i32, now.wMonth as i32);
    }
    let (w, h) = size_of(k);
    unsafe {
        let r = crate::screen_rect();
        let sc = crate::system_scale();
        let (wp, hp) = ((w * sc).round() as i32, (h * sc).round() as i32);
        let bottom = r.bottom - taskbar::height_px() - (12.0 * sc) as i32;
        let x = match k {
            Kind::Overflow => taskbar::item_rect_px(taskbar::Hit::Chevron)
                .map(|c| (c.left + c.right) / 2 - wp / 2)
                .unwrap_or(r.right - wp),
            _ => r.right - (12.0 * sc) as i32 - wp,
        };
        let m = f.canvas.margin_px();
        let _ = SetWindowPos(f.hwnd, HWND_TOPMOST, x - m, bottom - hp - m, wp + 2 * m, hp + 2 * m, SWP_NOACTIVATE);
        f.canvas.resize();
        paint();
        let _ = ShowWindow(f.hwnd, SW_SHOW);
        sys::activate(f.hwnd);
        let _ = crate::invalidate(f.hwnd);
        let _ = InvalidateRect(taskbar::hwnd(), None, false);
    }
}

pub fn hide() {
    let f = fl();
    if f.kind == Kind::None {
        return;
    }
    f.last_kind = f.kind;
    f.kind = Kind::None;
    f.last_hide = unsafe { GetTickCount() };
    unsafe {
        let _ = ShowWindow(f.hwnd, SW_HIDE);
        let _ = InvalidateRect(taskbar::hwnd(), None, false);
    }
}

pub fn on_tray_changed() {
    if fl().kind == Kind::Overflow {
        if tray::visible().is_empty() {
            hide();
        } else {
            show(Kind::Overflow);
        }
    }
}

// ------------------------------------------------------------------ calendar

fn days_in(y: i32, m: i32) -> i32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

/// 0 = Monday … 6 = Sunday (Zeller-style)
fn weekday(y: i32, m: i32, d: i32) -> i32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let yy = if m < 3 { y - 1 } else { y };
    let sun0 = (yy + yy / 4 - yy / 100 + yy / 400 + t[(m - 1) as usize] + d) % 7; // 0 = Sunday
    (sun0 + 6) % 7
}

fn first_day_of_week() -> i32 {
    unsafe {
        let mut buf = [0u16; 4];
        let n = GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut buf));
        if n > 1 {
            return (buf[0] as i32 - '0' as i32).clamp(0, 6); // 0 = Monday
        }
        0
    }
}

fn month_name(y: i32, m: i32) -> String {
    unsafe {
        let st = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: 1, ..Default::default() };
        let mut d = [0u16; 64];
        let n = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(&st), w!("MMMM yyyy"), Some(&mut d), PCWSTR::null());
        String::from_utf16_lossy(&d[..(n.max(1) - 1) as usize])
    }
}

const CAL_TOP: f32 = 140.0;

fn paint_calendar(c: &mut Canvas, hover: FHit, month: (i32, i32)) {
    let th = crate::theme();
    let (w, _) = c.size();
    // notifications card
    c.text("Notifications", 16.0, 12.0, 200.0, 28.0, 14.0, 600, th.text(), Align::Start);
    c.text("No new notifications", 16.0, 52.0, w - 32.0, 60.0, 14.0, 400, th.text2(), Align::Center);
    c.rect(0.0, 124.0, w, 1.0, th.panel_line());
    // date header
    let ht = hover == FHit::Today;
    if ht {
        c.rrect(8.0, CAL_TOP - 8.0, w - 16.0, 40.0, 4.0, th.item_hover());
    }
    c.text(&sys::long_date(), 16.0, CAL_TOP - 8.0, w - 60.0, 40.0, 14.0, 600, th.text(), Align::Start);
    c.rect(0.0, CAL_TOP + 40.0, w, 1.0, th.panel_line());
    // month row
    let my = CAL_TOP + 52.0;
    c.text(&month_name(month.0, month.1), 20.0, my, 200.0, 32.0, 14.0, 600, th.text(), Align::Start);
    for (hit, x, g) in [(FHit::Prev, w - 84.0, 0xE70E), (FHit::Next, w - 48.0, 0xE70D)] {
        if hover == hit {
            c.rrect(x, my, 32.0, 32.0, 4.0, th.item_hover());
        }
        c.glyph(g, x + 16.0, my + 16.0, 12.0, th.text());
    }
    // weekday letters
    let fd = first_day_of_week();
    let names = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    let gx = (w - 7.0 * 40.0) / 2.0;
    let gy = my + 44.0;
    for i in 0..7 {
        let d = ((fd + i) % 7) as usize;
        c.text(names[d], gx + i as f32 * 40.0, gy, 40.0, 32.0, 12.0, 400, th.text(), Align::Center);
    }
    // days
    let (y, m) = month;
    let first = weekday(y, m, 1);
    let offset = (first - fd + 7) % 7;
    let now = sys::now();
    let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    let prev_days = days_in(py, pm);
    for cell in 0..42 {
        let day = cell - offset + 1;
        let (label, inside) = if day < 1 {
            (prev_days + day, false)
        } else if day > days_in(y, m) {
            (day - days_in(y, m), false)
        } else {
            (day, true)
        };
        let cx = gx + (cell % 7) as f32 * 40.0 + 20.0;
        let cy = gy + 32.0 + (cell / 7) as f32 * 40.0 + 20.0;
        let today = inside && y == now.wYear as i32 && m == now.wMonth as i32 && day == now.wDay as i32;
        if today {
            c.circle(cx, cy, 16.0, th.accent());
        }
        let colr = if today { th.on_accent() } else if inside { th.text() } else { th.text3() };
        c.text(&label.to_string(), cx - 20.0, cy - 16.0, 40.0, 32.0, 14.0, if today { 600 } else { 400 }, colr, Align::Center);
    }
}

// ------------------------------------------------------------------ quick settings

const TILES: [(u32, &str, &str); 3] = [
    (0xE839, "Network", "ms-settings:network"),
    (0xE702, "Bluetooth", "ms-settings:bluetooth"),
    (0xE776, "Accessibility", "ms-settings:easeofaccess"),
];

fn tile_x(i: usize) -> f32 {
    24.0 + i as f32 * 108.0
}

fn slider_geom(w: f32) -> (f32, f32, f32) {
    // (track x, track width, centre y)
    (64.0, w - 64.0 - 32.0, 136.0)
}

fn paint_quick(c: &mut Canvas, hover: FHit) {
    let th = crate::theme();
    let (w, h) = c.size();
    let (ng, online) = sys::network_glyph();
    for (i, (g, label, _)) in TILES.iter().enumerate() {
        let x = tile_x(i);
        let on = i == 0 && online;
        let bg = if on { th.accent() } else if hover == FHit::Tile(i) { th.item_hover() } else { th.card() };
        c.rrect(x, 20.0, 96.0, 48.0, 6.0, bg);
        if !on {
            c.rrect_stroke(x, 20.0, 96.0, 48.0, 6.0, th.card_border(), 1.0);
        }
        let glyph = if i == 0 { ng } else { *g };
        c.glyph(glyph, x + 48.0, 44.0, 16.0, if on { th.on_accent() } else { th.text() });
        c.text(label, x - 6.0, 72.0, 108.0, 20.0, 12.0, 400, th.text(), Align::Center);
    }
    // volume slider
    let (tx, tw, cy) = slider_geom(w);
    let vol = sys::volume();
    let (lvl, muted) = vol.unwrap_or((0.0, true));
    if hover == FHit::Mute {
        c.rrect(20.0, cy - 18.0, 36.0, 36.0, 4.0, th.item_hover());
    }
    c.glyph(sys::volume_glyph(), 38.0, cy, 16.0, th.text());
    c.rrect(tx, cy - 2.0, tw, 4.0, 2.0, th.slider_track());
    let fx = tx + tw * if muted { 0.0 } else { lvl };
    c.rrect(tx, cy - 2.0, (fx - tx).max(0.0), 4.0, 2.0, th.accent());
    c.circle(fx, cy, 10.0, th.input());
    c.circle_stroke(fx, cy, 10.0, th.card_border(), 1.0);
    c.circle(fx, cy, if hover == FHit::Slider { 7.0 } else { 5.0 }, th.accent());
    if vol.is_none() {
        c.text("No audio output device is installed", tx, cy + 10.0, tw, 20.0, 12.0, 400, th.text2(), Align::Start);
    }
    // footer
    let fy = h - 48.0;
    c.rect(0.0, fy, w, 48.0, th.panel_band());
    c.rect(0.0, fy, w, 1.0, th.panel_line());
    if let Some((p, ch)) = sys::battery() {
        c.battery(34.0, fy + 24.0, p, ch, th.text(), th.panel_band());
        c.text(&format!("{}%", p), 52.0, fy, 80.0, 48.0, 12.0, 400, th.text(), Align::Start);
    }
    if hover == FHit::Settings {
        c.rrect(w - 52.0, fy + 6.0, 36.0, 36.0, 4.0, th.item_hover());
    }
    c.glyph(0xE713, w - 34.0, fy + 24.0, 16.0, th.text());
}

// ------------------------------------------------------------------ overflow

fn paint_overflow(c: &mut Canvas, hover: FHit) {
    let th = crate::theme();
    for (n, idx) in tray::visible().into_iter().enumerate() {
        let x = 8.0 + (n % 5) as f32 * 40.0;
        let y = 8.0 + (n / 5) as f32 * 40.0;
        if hover == FHit::Tray(n) {
            c.rrect(x, y, 40.0, 40.0, 4.0, th.item_hover());
        }
        let ic = &tray::icons()[idx];
        let key = format!("tray{}", ic.serial);
        let bmp = ic.bmp.clone();
        c.image(&key, bmp.as_ref(), x + 12.0, y + 12.0, 16.0, 16.0, 1.0);
    }
}

// ------------------------------------------------------------------ flyout window

fn hit_test(x: f32, y: f32) -> FHit {
    let f = fl();
    let (w, h) = f.canvas.size();
    match f.kind {
        Kind::Calendar => {
            let my = CAL_TOP + 52.0;
            if (my..my + 32.0).contains(&y) {
                if (w - 84.0..w - 52.0).contains(&x) {
                    return FHit::Prev;
                }
                if (w - 48.0..w - 16.0).contains(&x) {
                    return FHit::Next;
                }
            }
            if (CAL_TOP - 8.0..CAL_TOP + 32.0).contains(&y) {
                return FHit::Today;
            }
            FHit::None
        }
        Kind::Quick => {
            for i in 0..TILES.len() {
                if (tile_x(i)..tile_x(i) + 96.0).contains(&x) && (20.0..68.0).contains(&y) {
                    return FHit::Tile(i);
                }
            }
            let (tx, tw, cy) = slider_geom(w);
            if (cy - 18.0..cy + 18.0).contains(&y) {
                if (20.0..56.0).contains(&x) {
                    return FHit::Mute;
                }
                if (tx - 12.0..tx + tw + 12.0).contains(&x) {
                    return FHit::Slider;
                }
            }
            if y > h - 48.0 && x > w - 56.0 {
                return FHit::Settings;
            }
            FHit::None
        }
        Kind::Overflow => {
            let n = tray::visible().len();
            let col_ = ((x - 8.0) / 40.0).floor();
            let row = ((y - 8.0) / 40.0).floor();
            if col_ >= 0.0 && col_ < 5.0 && row >= 0.0 {
                let i = row as usize * 5 + col_ as usize;
                if i < n {
                    return FHit::Tray(i);
                }
            }
            FHit::None
        }
        Kind::None => FHit::None,
    }
}

fn set_volume_from(x: f32) {
    let (w, _) = fl().canvas.size();
    let (tx, tw, _) = slider_geom(w);
    sys::set_volume((x - tx) / tw);
    let _ = unsafe { InvalidateRect(taskbar::hwnd(), None, false) };
}

fn paint() {
    let th = crate::theme();
    let f = fl();
    if !f.canvas.begin() {
        return;
    }
    let (kind, hover, month) = (f.kind, f.hover, f.month);
    let c = &mut f.canvas;
    c.clear(th.panel());
    match kind {
        Kind::Calendar => paint_calendar(c, hover, month),
        Kind::Quick => paint_quick(c, hover),
        Kind::Overflow => paint_overflow(c, hover),
        Kind::None => {}
    }
    c.end();
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(f) = FL.as_mut() else { return DefWindowProcW(h, msg, wp, lp) };
    match msg {
        WM_TIMER if wp.0 == crate::TIMER_REPAINT => {
            let _ = KillTimer(h, crate::TIMER_REPAINT);
            paint();
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            paint();
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            f.canvas.resize();
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE && !crate::menu::is_menu(HWND(lp.0 as _)) {
                hide();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = canvas_of().mouse(lp);
            if f.dragging {
                set_volume_from(x);
            }
            let hit = hit_test(x, y);
            if hit != f.hover || f.dragging {
                f.hover = hit;
                crate::track_leave(h);
                let _ = crate::invalidate(h);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            f.hover = FHit::None;
            let _ = crate::invalidate(h);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = canvas_of().mouse(lp);
            if hit_test(x, y) == FHit::Slider {
                f.dragging = true;
                SetCapture(h);
                set_volume_from(x);
                let _ = crate::invalidate(h);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = canvas_of().mouse(lp);
            if f.dragging {
                f.dragging = false;
                let _ = ReleaseCapture();
                return LRESULT(0);
            }
            match hit_test(x, y) {
                FHit::Prev => {
                    f.month = if f.month.1 == 1 { (f.month.0 - 1, 12) } else { (f.month.0, f.month.1 - 1) };
                }
                FHit::Next => {
                    f.month = if f.month.1 == 12 { (f.month.0 + 1, 1) } else { (f.month.0, f.month.1 + 1) };
                }
                FHit::Today => {
                    hide();
                    crate::shell_exec("ms-settings:dateandtime", "");
                }
                FHit::Tile(i) => {
                    hide();
                    crate::shell_exec(TILES[i].2, "");
                }
                FHit::Mute => sys::toggle_mute(),
                FHit::Settings => {
                    hide();
                    crate::shell_exec("ms-settings:", "");
                }
                FHit::Tray(n) => {
                    let idx = tray::visible().get(n).copied();
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    hide();
                    if let Some(idx) = idx {
                        tray::click(idx, if msg == WM_LBUTTONUP { WM_LBUTTONUP } else { WM_RBUTTONUP }, p);
                    }
                }
                _ => {}
            }
            let _ = crate::invalidate(h);
            let _ = InvalidateRect(taskbar::hwnd(), None, false);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = canvas_of().mouse(lp);
            if let FHit::Tray(n) = hit_test(x, y) {
                if let Some(idx) = tray::visible().get(n).copied() {
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    tray::click(idx, WM_LBUTTONDBLCLK, p);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL if f.kind == Kind::Quick => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            if let Some((l, _)) = sys::volume() {
                sys::set_volume(l + d / 120.0 * 0.02);
            }
            let _ = crate::invalidate(h);
            let _ = InvalidateRect(taskbar::hwnd(), None, false);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ------------------------------------------------------------------ window previews

const CARD_W: f32 = 216.0;
const CARD_H: f32 = 156.0;
const TITLE_H: f32 = 32.0;

pub fn show_preview(group: usize, sticky: bool) {
    let Some(g) = taskbar::groups().get(group) else { return };
    if g.wins.is_empty() {
        return;
    }
    if fl().kind != Kind::None {
        return;
    }
    let p = pv();
    let wins = g.wins.clone();
    unregister_thumbs();
    p.group = group;
    p.wins = wins;
    p.hover = None;
    p.sticky = sticky;
    let n = p.wins.len() as f32;
    let (w, h) = (n * CARD_W + 8.0, CARD_H + 8.0);
    unsafe {
        let sc = crate::system_scale();
        let (wp, hp) = ((w * sc).round() as i32, (h * sc).round() as i32);
        let r = crate::screen_rect();
        let anchor = taskbar::item_rect_px(taskbar::Hit::Group(group)).unwrap_or_default();
        let mut x = (anchor.left + anchor.right) / 2 - wp / 2;
        x = x.clamp(r.left + 8, r.right - 8 - wp);
        let y = r.bottom - taskbar::height_px() - (8.0 * sc) as i32 - hp;
        let _ = SetWindowPos(p.hwnd, HWND_TOPMOST, x, y, wp, hp, SWP_SHOWWINDOW | SWP_NOACTIVATE);
        p.canvas.resize();
        for &win in &p.wins.clone() {
            if let Ok(t) = DwmRegisterThumbnail(p.hwnd, win) {
                p.thumbs.push(t);
            } else {
                p.thumbs.push(0);
            }
        }
        update_thumbs();
        let _ = InvalidateRect(p.hwnd, None, false);
        SetTimer(p.hwnd, 1, 150, None);
    }
}

fn unregister_thumbs() {
    let p = pv();
    for t in p.thumbs.drain(..) {
        if t != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(t);
            }
        }
    }
}

fn update_thumbs() {
    let p = pv();
    let s = p.canvas.scale;
    for (i, &t) in p.thumbs.iter().enumerate() {
        if t == 0 {
            continue;
        }
        unsafe {
            let src = DwmQueryThumbnailSourceSize(t).unwrap_or_default();
            let (bw, bh) = (CARD_W - 24.0, CARD_H - TITLE_H - 16.0);
            let (sw, sh) = (src.cx.max(1) as f32, src.cy.max(1) as f32);
            let k = (bw / sw).min(bh / sh);
            let (dw, dh) = (sw * k, sh * k);
            let x = 4.0 + i as f32 * CARD_W + 12.0 + (bw - dw) / 2.0;
            let y = 4.0 + TITLE_H + 4.0 + (bh - dh) / 2.0;
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | DWM_TNP_OPACITY,
                rcDestination: RECT {
                    left: (x * s) as i32,
                    top: (y * s) as i32,
                    right: ((x + dw) * s) as i32,
                    bottom: ((y + dh) * s) as i32,
                },
                fVisible: TRUE,
                fSourceClientAreaOnly: FALSE,
                opacity: 255,
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(t, &props);
        }
    }
}

pub fn hide_preview() {
    unsafe {
        if let Some(p) = PV.as_mut() {
            if IsWindowVisible(p.hwnd).as_bool() {
                let _ = KillTimer(p.hwnd, 1);
                unregister_thumbs();
                let _ = ShowWindow(p.hwnd, SW_HIDE);
            }
        }
    }
}

pub fn hover_left_taskbar() {
    // the preview's own timer decides; nothing to do immediately
}

pub fn on_windows_changed() {
    unsafe {
        if let Some(p) = PV.as_mut() {
            if IsWindowVisible(p.hwnd).as_bool() {
                let g = p.group;
                let same = taskbar::groups().get(g).map(|x| x.wins == p.wins).unwrap_or(false);
                if !same {
                    if taskbar::groups().get(g).map(|x| x.wins.is_empty()).unwrap_or(true) {
                        hide_preview();
                    } else {
                        show_preview(g, p.sticky);
                    }
                }
            }
        }
    }
}

fn pv_paint() {
    let th = crate::theme();
    let p = pv();
    if !p.canvas.begin() {
        return;
    }
    let wins = p.wins.clone();
    let (hover, hover_close) = (p.hover, p.hover_close);
    let group = taskbar::groups().get(p.group).map(|g| (g.icon.clone(), g.key.clone()));
    let c = &mut p.canvas;
    c.clear(th.panel());
    for (i, &w) in wins.iter().enumerate() {
        let x = 4.0 + i as f32 * CARD_W;
        if hover == Some(i) {
            c.rrect(x, 4.0, CARD_W, CARD_H, 6.0, th.item_hover());
        }
        if let Some((Some(icon), _)) = &group {
            let px = (16.0 * c.scale).round() as u32;
            let bmp = apps::a().icon(icon, px);
            c.image(&format!("{}@{}", icon, px), bmp.as_ref(), x + 12.0, 4.0 + 8.0, 16.0, 16.0, 1.0);
        }
        c.text(&sys::window_title(w), x + 36.0, 4.0, CARD_W - 76.0, TITLE_H, 12.0, 400, th.text(), Align::Start);
        if hover == Some(i) {
            if hover_close {
                c.rrect(x + CARD_W - 36.0, 4.0 + 4.0, 28.0, 24.0, 4.0, col(0xC42B1C, 1.0));
            }
            c.glyph(0xE8BB, x + CARD_W - 22.0, 4.0 + 16.0, 10.0, if hover_close { col(0xFFFFFF, 1.0) } else { th.text() });
        }
    }
    c.end();
}

fn pv_hit(x: f32, y: f32) -> (Option<usize>, bool) {
    let p = pv();
    if !(4.0..4.0 + CARD_H).contains(&y) || x < 4.0 {
        return (None, false);
    }
    let i = ((x - 4.0) / CARD_W) as usize;
    if i >= p.wins.len() {
        return (None, false);
    }
    let cx = x - 4.0 - i as f32 * CARD_W;
    let close = cx > CARD_W - 36.0 && y < 4.0 + TITLE_H;
    (Some(i), close)
}

fn cursor_in(r: RECT) -> bool {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

unsafe extern "system" fn pv_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(p) = PV.as_mut() else { return DefWindowProcW(h, msg, wp, lp) };
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            pv_paint();
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            p.canvas.resize();
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            let mut me = RECT::default();
            let _ = GetWindowRect(h, &mut me);
            let btn = taskbar::item_rect_px(taskbar::Hit::Group(p.group)).unwrap_or_default();
            if !cursor_in(me) && !cursor_in(btn) {
                hide_preview();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = crate::mouse_dip(h, lp);
            let (i, close) = pv_hit(x, y);
            if i != p.hover || close != p.hover_close {
                p.hover = i;
                p.hover_close = close;
                let _ = crate::invalidate(h);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = crate::mouse_dip(h, lp);
            let (i, close) = pv_hit(x, y);
            if let Some(i) = i {
                let w = p.wins[i];
                if close {
                    sys::close(w);
                } else {
                    hide_preview();
                    sys::activate(w);
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let (x, y) = crate::mouse_dip(h, lp);
            if let (Some(i), _) = pv_hit(x, y) {
                sys::close(p.wins[i]);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

fn canvas_of() -> &'static Canvas {
    &fl().canvas
}
