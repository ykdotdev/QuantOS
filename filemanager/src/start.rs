//! Start menu, laid out like the Windows 11 (2025) Start: search band, Pinned grid,
//! "All" apps list, account + power footer. Search is local and instant (no web, no WebView2).
#![allow(static_mut_refs)]

use crate::apps;
use crate::gfx::{Align, Canvas};
use crate::sys;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;

const W: f32 = 640.0;
const BAND: f32 = 64.0;
const FOOT: f32 = 64.0;
const COLS: usize = 6;
const TILE_W: f32 = 96.0;
const TILE_H: f32 = 84.0;
const ROW: f32 = 40.0;
const LETTER_ROW: f32 = 36.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum SHit {
    None,
    Search,
    Pin(usize),
    App(usize),
    Result(usize),
    User,
    Power,
    View,
}

struct St {
    hwnd: HWND,
    canvas: Canvas,
    open: bool,
    query: String,
    results: Vec<usize>,
    sel: usize,
    scroll: f32,
    content_h: f32,
    hover: SHit,
    press: SHit,
    last_hide: u32,
    keyboard: bool,
    user: String,
}

static mut ST: Option<St> = None;

fn st() -> &'static mut St {
    unsafe { ST.as_mut().unwrap() }
}

pub fn is_open() -> bool {
    unsafe { ST.as_ref().map(|s| s.open).unwrap_or(false) }
}

fn user_name() -> String {
    std::env::var("USERNAME").unwrap_or_else(|_| "User".into())
}

pub fn create() {
    unsafe {
        crate::register_class(w!("SlimStart"), Some(proc_), false);
        let h = crate::create_popup(w!("SlimStart"), WS_EX_TOPMOST | WS_EX_LAYERED);
        ST = Some(St {
            hwnd: h,
            canvas: Canvas::new_layered(h, 8.0),
            open: false,
            query: String::new(),
            results: vec![],
            sel: 0,
            scroll: 0.0,
            content_h: 0.0,
            hover: SHit::None,
            press: SHit::None,
            last_hide: 0,
            keyboard: false,
            user: user_name(),
        });
    }
}

pub fn on_theme() {
    let s = st();
    s.canvas.forget_all();
    unsafe {
        let _ = crate::invalidate(s.hwnd);
    }
}

fn height() -> f32 {
    let r = crate::screen_rect();
    let sc = crate::system_scale();
    let avail = (r.bottom - r.top) as f32 / sc - crate::taskbar::H;
    (avail - 12.0 - 48.0).clamp(360.0, 760.0)
}

pub fn toggle() {
    let s = st();
    if s.open {
        hide();
    } else if unsafe { GetTickCount() }.wrapping_sub(s.last_hide) > 250 {
        show();
    }
}

pub fn show() {
    crate::flyout::hide();
    let s = st();
    s.query.clear();
    s.results.clear();
    s.sel = 0;
    s.scroll = 0.0;
    s.hover = SHit::None;
    s.keyboard = false;
    apps::a().reload_if_stale();
    unsafe {
        let r = crate::screen_rect();
        let sc = crate::system_scale();
        let (wpx, hpx) = ((W * sc).round() as i32, (height() * sc).round() as i32);
        let centered = crate::theme::reg_dword(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "TaskbarAl").unwrap_or(1) == 1;
        let x = if centered { r.left + (r.right - r.left - wpx) / 2 } else { r.left + (12.0 * sc) as i32 };
        let y = r.bottom - crate::taskbar::height_px() - (12.0 * sc) as i32 - hpx;
        let m = s.canvas.margin_px();
        let _ = SetWindowPos(s.hwnd, HWND_TOPMOST, x - m, y - m, wpx + 2 * m, hpx + 2 * m, SWP_NOACTIVATE);
        s.canvas.resize();
        s.open = true;
        paint();
        let _ = ShowWindow(s.hwnd, SW_SHOW);
        sys::activate(s.hwnd);
        let _ = SetFocus(s.hwnd);
        let _ = crate::invalidate(s.hwnd);
        let _ = InvalidateRect(crate::taskbar::hwnd(), None, false);
    }
}

pub fn hide() {
    let s = st();
    if !s.open {
        return;
    }
    s.open = false;
    s.last_hide = unsafe { GetTickCount() };
    unsafe {
        let _ = ShowWindow(s.hwnd, SW_HIDE);
        let _ = InvalidateRect(crate::taskbar::hwnd(), None, false);
    }
}

// ------------------------------------------------------------------ search

fn search() {
    let s = st();
    let q = s.query.to_lowercase();
    s.results.clear();
    s.sel = 0;
    s.scroll = 0.0;
    if q.trim().is_empty() {
        return;
    }
    let mut scored: Vec<(i32, usize)> = Vec::new();
    for (i, a) in apps::a().list.iter().enumerate() {
        let n = a.name.to_lowercase();
        let score = if n.starts_with(&q) {
            0
        } else if n.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) {
            1
        } else if n.contains(&q) {
            2
        } else if initials(&n).starts_with(&q) {
            3
        } else {
            continue;
        };
        scored.push((score, i));
    }
    scored.sort();
    s.results = scored.into_iter().map(|(_, i)| i).take(40).collect();
}

fn initials(n: &str) -> String {
    n.split_whitespace().filter_map(|w| w.chars().next()).collect()
}

// ------------------------------------------------------------------ layout

struct Row {
    hit: SHit,
    y: f32, // content coordinates (before scroll)
    h: f32,
    letter: Option<char>,
}

fn pins() -> Vec<String> {
    let a = apps::a();
    a.start_pins.iter().filter(|p| a.get(p).is_some()).cloned().collect()
}

fn letter_of(name: &str) -> char {
    let c = name.chars().next().unwrap_or('#').to_ascii_uppercase();
    if c.is_ascii_alphabetic() {
        c
    } else {
        '#'
    }
}

/// Everything in the scrolling body, in content coordinates.
fn rows() -> (Vec<Row>, f32, f32, f32) {
    let s = st();
    let mut v = Vec::new();
    if !s.query.is_empty() {
        let mut y = 48.0;
        for (n, _) in s.results.iter().enumerate() {
            v.push(Row { hit: SHit::Result(n), y, h: ROW + 8.0, letter: None });
            y += ROW + 8.0;
        }
        return (v, 0.0, 0.0, y + 16.0);
    }
    let np = pins().len();
    let prow = np.div_ceil(COLS).max(1);
    let tiles_top = 64.0;
    for i in 0..np {
        let r = (i / COLS) as f32;
        v.push(Row { hit: SHit::Pin(i), y: tiles_top + r * TILE_H, h: TILE_H, letter: None });
    }
    let all_header = tiles_top + prow as f32 * TILE_H + 50.0;
    let mut y = all_header + 28.0;
    let mut last = ' ';
    for (i, a) in apps::a().list.iter().enumerate() {
        let l = letter_of(&a.name);
        if l != last {
            v.push(Row { hit: SHit::None, y, h: LETTER_ROW, letter: Some(l) });
            y += LETTER_ROW;
            last = l;
        }
        v.push(Row { hit: SHit::App(i), y, h: ROW, letter: None });
        y += ROW;
    }
    (v, tiles_top, all_header, y + 24.0)
}

fn body_h() -> f32 {
    st().canvas.size().1 - BAND - FOOT
}

fn clamp_scroll() {
    let s = st();
    let max = (s.content_h - body_h()).max(0.0);
    s.scroll = s.scroll.clamp(0.0, max);
}

fn pin_rect(i: usize, y: f32) -> (f32, f32) {
    (32.0 + (i % COLS) as f32 * TILE_W, y)
}

fn hit_test(x: f32, y: f32) -> SHit {
    let s = st();
    let (_, h) = s.canvas.size();
    if y < BAND {
        return if (32.0..W - 32.0).contains(&x) && (14.0..50.0).contains(&y) { SHit::Search } else { SHit::None };
    }
    if y >= h - FOOT {
        let fy = y - (h - FOOT);
        if (12.0..52.0).contains(&fy) {
            let tw = crate::gfx::measure(&s.user, crate::gfx::TEXT_FONT, 12.0, 400).0;
            if (56.0..108.0 + tw + 12.0).contains(&x) {
                return SHit::User;
            }
            if (W - 92.0..W - 52.0).contains(&x) {
                return SHit::Power;
            }
        }
        return SHit::None;
    }
    let cy = y - BAND + s.scroll;
    let (rows, _, all_header, _) = rows();
    if s.query.is_empty() && (all_header - 16.0..all_header + 16.0).contains(&cy) && (W - 200.0..W - 52.0).contains(&x) {
        return SHit::View;
    }
    for r in rows {
        if cy < r.y || cy >= r.y + r.h || r.letter.is_some() {
            continue;
        }
        match r.hit {
            SHit::Pin(i) => {
                let (px, _) = pin_rect(i, r.y);
                if x >= px && x < px + TILE_W {
                    return r.hit;
                }
            }
            _ => {
                if (32.0..W - 32.0).contains(&x) {
                    return r.hit;
                }
            }
        }
    }
    SHit::None
}

// ------------------------------------------------------------------ paint

fn icon(c: &mut Canvas, id: &str, x: f32, y: f32, size: f32) {
    let px = (size * c.scale).round() as u32;
    let parsing = format!("shell:AppsFolder\\{}", id);
    let key = format!("{}@{}", parsing, px);
    let bmp = apps::a().icon(&parsing, px);
    c.image(&key, bmp.as_ref(), x, y, size, size, 1.0);
}

fn paint() {
    let th = crate::theme();
    let (rows, tiles_top, all_header, content_h) = rows();
    let pins = pins();
    let s = st();
    s.content_h = content_h;
    clamp_scroll();
    if !s.canvas.begin() {
        return;
    }
    let (w, h) = s.canvas.size();
    let scroll = s.scroll;
    let hover = s.hover;
    let press = s.press;
    let query = s.query.clone();
    let results = s.results.clone();
    let sel = s.sel;
    let keyboard = s.keyboard;
    let user = s.user.clone();
    let c = &mut s.canvas;
    c.clear(th.panel());

    // ---- search band
    c.rect(0.0, 0.0, w, BAND, th.panel_band());
    c.rect(0.0, BAND - 1.0, w, 1.0, th.panel_line());
    c.rrect(32.0, 14.0, w - 64.0, 36.0, 18.0, th.input());
    c.rrect_stroke(32.0, 14.0, w - 64.0, 36.0, 18.0, th.input_border(), 1.0);
    c.glyph(0xE721, 54.0, 32.0, 14.0, th.text2());
    if query.is_empty() {
        c.text("Search for apps", 74.0, 14.0, w - 140.0, 36.0, 14.0, 400, th.text3(), Align::Start);
    } else {
        c.text(&query, 74.0, 14.0, w - 140.0, 36.0, 14.0, 400, th.text(), Align::Start);
        let tw = crate::gfx::measure(&query, crate::gfx::TEXT_FONT, 14.0, 400).0;
        c.rect(74.0 + tw + 1.0, 23.0, 1.0, 18.0, th.text());
    }

    // ---- body
    c.clip(0.0, BAND, w, h - BAND - FOOT);
    let oy = BAND - scroll;
    if !query.is_empty() {
        c.text("Best match", 64.0, oy + 16.0, 300.0, 24.0, 14.0, 600, th.text(), Align::Start);
        if results.is_empty() {
            c.text("No apps match your search", 64.0, oy + 56.0, w - 128.0, 24.0, 14.0, 400, th.text2(), Align::Start);
        }
    } else {
        c.text("Pinned", 64.0, oy + 40.0 - 12.0, 200.0, 24.0, 14.0, 600, th.text(), Align::Start);
        c.text("All", 64.0, oy + all_header - 12.0, 200.0, 24.0, 14.0, 600, th.text(), Align::Start);
        let vh = hover == SHit::View;
        if vh {
            c.rrect(w - 200.0, oy + all_header - 16.0, 148.0, 32.0, 4.0, th.item_hover());
        }
        c.text("View: List", w - 196.0, oy + all_header - 12.0, 120.0, 24.0, 14.0, 400, th.text(), Align::End);
        c.glyph(0xE70D, w - 64.0, oy + all_header, 10.0, th.text());
        let _ = tiles_top;
    }
    let ap = apps::a();
    for r in &rows {
        let y = oy + r.y;
        if y + r.h < BAND || y > h - FOOT {
            continue;
        }
        if let Some(l) = r.letter {
            c.text(&l.to_string(), 44.0, y, 40.0, r.h, 14.0, 600, th.text(), Align::Start);
            continue;
        }
        let hovered = hover == r.hit;
        let pressed = hovered && press == r.hit;
        match r.hit {
            SHit::Pin(i) => {
                let Some(app) = ap.get(&pins[i]).cloned() else { continue };
                let (px, _) = pin_rect(i, r.y);
                if hovered {
                    c.rrect(px, y, TILE_W, TILE_H, 4.0, if pressed { th.item_press() } else { th.item_hover() });
                }
                let isz = if pressed { 28.0 } else { 32.0 };
                icon(c, &app.id, px + 48.0 - isz / 2.0, y + 28.0 - isz / 2.0, isz);
                c.text_ex(&app.name, px + 4.0, y + 48.0, TILE_W - 8.0, 32.0, crate::gfx::TEXT_FONT, 12.0, 400, th.text(), Align::Center, Align::Start, true);
            }
            SHit::App(i) => {
                let app = &ap.list[i];
                let (id, name) = (app.id.clone(), app.name.clone());
                if hovered {
                    c.rrect(32.0, y, w - 64.0, r.h, 4.0, if pressed { th.item_press() } else { th.item_hover() });
                }
                icon(c, &id, 44.0, y + 8.0, 24.0);
                c.text(&name, 80.0, y, w - 150.0, r.h, 14.0, 400, th.text(), Align::Start);
            }
            SHit::Result(n) => {
                let app = &ap.list[results[n]];
                let (id, name) = (app.id.clone(), app.name.clone());
                let selected = n == sel;
                if selected || hovered {
                    c.rrect(32.0, y, w - 64.0, r.h, 4.0, if pressed { th.item_press() } else { th.item_hover() });
                }
                if selected && keyboard {
                    c.rrect_stroke(32.0, y, w - 64.0, r.h, 4.0, th.focus(), 2.0);
                }
                if selected {
                    c.rrect(32.0, y + 14.0, 3.0, r.h - 28.0, 1.5, th.accent());
                }
                icon(c, &id, 48.0, y + 8.0, 32.0);
                c.text(&name, 92.0, y + 4.0, w - 160.0, 22.0, 14.0, 400, th.text(), Align::Start);
                c.text("App", 92.0, y + 24.0, w - 160.0, 18.0, 12.0, 400, th.text2(), Align::Start);
            }
            _ => {}
        }
    }
    c.unclip();

    // ---- footer
    let fy = h - FOOT;
    c.rect(0.0, fy, w, FOOT, th.panel_band());
    c.rect(0.0, fy, w, 1.0, th.panel_line());
    let tw = crate::gfx::measure(&user, crate::gfx::TEXT_FONT, 12.0, 400).0;
    if hover == SHit::User {
        c.rrect(56.0, fy + 12.0, 108.0 + tw + 12.0 - 56.0, 40.0, 4.0, th.item_hover());
    }
    c.circle(80.0, fy + 32.0, 16.0, th.avatar());
    c.circle_stroke(80.0, fy + 32.0, 16.0, th.card_border(), 1.0);
    c.glyph(0xEA8C, 80.0, fy + 33.0, 16.0, th.text3());
    c.text(&user, 108.0, fy + 12.0, 300.0, 40.0, 12.0, 400, th.text(), Align::Start);
    if hover == SHit::Power {
        c.rrect(w - 92.0, fy + 12.0, 40.0, 40.0, 4.0, th.item_hover());
    }
    c.glyph(0xE7E8, w - 72.0, fy + 32.0, 16.0, th.text());
    c.end();
}

// ------------------------------------------------------------------ actions

fn launch_hit(hit: SHit) {
    let ap = apps::a();
    let id = match hit {
        SHit::Pin(i) => pins().get(i).cloned(),
        SHit::App(i) => ap.list.get(i).map(|a| a.id.clone()),
        SHit::Result(n) => st().results.get(n).and_then(|&i| ap.list.get(i)).map(|a| a.id.clone()),
        _ => None,
    };
    if let Some(id) = id {
        hide();
        apps::launch_app(&id);
    }
}

fn app_menu(hit: SHit, pt: POINT) {
    let ap = apps::a();
    let app = match hit {
        SHit::Pin(i) => pins().get(i).and_then(|p| ap.get(p)).cloned(),
        SHit::App(i) => ap.list.get(i).cloned(),
        SHit::Result(n) => st().results.get(n).and_then(|&i| ap.list.get(i)).cloned(),
        _ => None,
    };
    let Some(app) = app else { return };
    let sp = if ap.is_start_pinned(&app.id) { "Unpin from Start" } else { "Pin to Start" };
    let tp = if ap.is_taskbar_pinned(&app.id) { "Unpin from taskbar" } else { "Pin to taskbar" };
    let mut items = vec![(1, sp), (2, tp), (0, "")];
    if app.target.is_some() {
        items.push((3, "Run as administrator"));
        items.push((4, "Open file location"));
    }
    items.push((5, "Uninstall"));
    let r = crate::popup_menu(st().hwnd, &items, pt.x, pt.y, false);
    match r {
        1 => ap.toggle_start_pin(&app.id),
        2 => {
            ap.toggle_taskbar_pin(&app.id);
            crate::taskbar::refresh(true);
        }
        3 => {
            hide();
            apps::launch(&app.parsing(), "runas");
        }
        4 => {
            hide();
            if let Some(t) = &app.target {
                crate::files::open_select(&t);
            }
        }
        5 => {
            hide();
            crate::shell_exec("ms-settings:appsfeatures", "");
        }
        _ => {}
    }
    unsafe {
        let _ = crate::invalidate(st().hwnd);
    }
}

fn power_menu(pt: POINT) {
    let items = [(1, "Sleep"), (2, "Shut down"), (3, "Restart")];
    match crate::popup_menu(st().hwnd, &items, pt.x, pt.y, true) {
        1 => {
            hide();
            sys::sleep()
        }
        2 => sys::shutdown(false),
        3 => sys::shutdown(true),
        _ => {}
    }
}

fn user_menu(pt: POINT) {
    let items = [(1, "Change account settings"), (0, ""), (2, "Lock"), (3, "Sign out")];
    match crate::popup_menu(st().hwnd, &items, pt.x, pt.y, true) {
        1 => {
            hide();
            crate::shell_exec("ms-settings:accounts", "")
        }
        2 => {
            hide();
            sys::lock()
        }
        3 => sys::sign_out(),
        _ => {}
    }
}

/// Right-click on Start (Win+X style menu).
pub fn power_user_menu(pt: POINT) {
    let items = [
        (1, "Installed apps"),
        (2, "Power Options"),
        (3, "Event Viewer"),
        (4, "System"),
        (5, "Device Manager"),
        (6, "Network Connections"),
        (7, "Disk Management"),
        (8, "Computer Management"),
        (9, "Terminal"),
        (10, "Terminal (Admin)"),
        (0, ""),
        (11, "Task Manager"),
        (12, "Settings"),
        (13, "File Explorer"),
        (14, "Run"),
        (0, ""),
        (15, "Sign out"),
        (16, "Shut down"),
        (17, "Restart"),
        (0, ""),
        (18, "Desktop"),
    ];
    let x = crate::taskbar::item_rect_px(crate::taskbar::Hit::Start).map(|r| r.left).unwrap_or(pt.x);
    let r = crate::menu::show(crate::taskbar::hwnd(), crate::menu::simple(&items, false), crate::menu::Place::Above { x, centered: false });
    match r {
        1 => crate::shell_exec("ms-settings:appsfeatures", ""),
        2 => crate::shell_exec("ms-settings:powersleep", ""),
        3 => crate::shell_exec("eventvwr.msc", ""),
        4 => crate::shell_exec("ms-settings:about", ""),
        5 => crate::shell_exec("devmgmt.msc", ""),
        6 => crate::shell_exec("ms-settings:network", ""),
        7 => crate::shell_exec("diskmgmt.msc", ""),
        8 => crate::shell_exec("compmgmt.msc", ""),
        9 => crate::shell_exec("wt.exe", ""),
        10 => apps::launch("wt.exe", "runas"),
        11 => crate::shell_exec("taskmgr.exe", ""),
        12 => crate::shell_exec("ms-settings:", ""),
        13 => crate::files::open(crate::fsx::Loc::Home, None),
        14 => crate::run_dialog(),
        15 => sys::sign_out(),
        16 => sys::shutdown(false),
        17 => sys::shutdown(true),
        18 => crate::taskbar::show_desktop(),
        _ => {}
    }
}

fn ensure_visible(n: usize) {
    let s = st();
    let y = 48.0 + n as f32 * (ROW + 8.0);
    let bh = body_h();
    if y < s.scroll {
        s.scroll = y - 8.0;
    } else if y + ROW + 8.0 > s.scroll + bh {
        s.scroll = y + ROW + 16.0 - bh;
    }
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(s) = ST.as_mut() else { return DefWindowProcW(h, msg, wp, lp) };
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
            s.canvas.resize();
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
            let hit = hit_test(x, y);
            if hit != s.hover {
                s.hover = hit;
                if let SHit::Result(n) = hit {
                    s.sel = n;
                }
                s.keyboard = false;
                crate::track_leave(h);
                let _ = crate::invalidate(h);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            s.hover = SHit::None;
            let _ = crate::invalidate(h);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let (x, y) = canvas_of().mouse(lp);
            s.press = hit_test(x, y);
            let _ = crate::invalidate(h);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = canvas_of().mouse(lp);
            let hit = hit_test(x, y);
            let p = s.press;
            s.press = SHit::None;
            let _ = crate::invalidate(h);
            if hit == p {
                match hit {
                    SHit::Pin(_) | SHit::App(_) | SHit::Result(_) => launch_hit(hit),
                    SHit::Power => power_menu(cursor()),
                    SHit::User => user_menu(cursor()),
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = canvas_of().mouse(lp);
            s.press = SHit::None;
            let hit = hit_test(x, y);
            if matches!(hit, SHit::Pin(_) | SHit::App(_) | SHit::Result(_)) {
                app_menu(hit, cursor());
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            s.scroll -= d / 120.0 * 96.0;
            clamp_scroll();
            let _ = crate::invalidate(h);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            match vk {
                VK_ESCAPE => {
                    if s.query.is_empty() {
                        hide();
                    } else {
                        s.query.clear();
                        search();
                    }
                }
                VK_RETURN => {
                    if !s.results.is_empty() {
                        launch_hit(SHit::Result(s.sel));
                    }
                }
                VK_DOWN if !s.results.is_empty() => {
                    s.sel = (s.sel + 1).min(s.results.len() - 1);
                    s.keyboard = true;
                    ensure_visible(s.sel);
                }
                VK_UP if !s.results.is_empty() => {
                    s.sel = s.sel.saturating_sub(1);
                    s.keyboard = true;
                    ensure_visible(s.sel);
                }
                VK_NEXT => s.scroll += body_h() * 0.9,
                VK_PRIOR => s.scroll -= body_h() * 0.9,
                VK_HOME if s.query.is_empty() => s.scroll = 0.0,
                VK_END if s.query.is_empty() => s.scroll = f32::MAX,
                _ => return LRESULT(0),
            }
            clamp_scroll();
            let _ = crate::invalidate(h);
            LRESULT(0)
        }
        WM_CHAR => {
            let ch = wp.0 as u32;
            if ch == 8 {
                s.query.pop();
            } else if ch == 0x7F || ch < 0x20 {
                return LRESULT(0);
            } else if let Some(c) = char::from_u32(ch) {
                s.query.push(c);
            }
            search();
            let _ = crate::invalidate(h);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            apps::a().reload();
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

fn canvas_of() -> &'static Canvas {
    &st().canvas
}
