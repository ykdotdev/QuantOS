//! The taskbar: Start button, pinned/running apps, notification area and clock.
//! Measurements (DIPs) taken from Windows 11 at 125%: height 48, 44-wide slots,
//! 40×40 buttons with radius 4, 24px icons, 3px indicator pills.
#![allow(static_mut_refs)]

use crate::apps::{self, Identity};
use crate::gfx::{col, Align, Canvas};
use crate::{flyout, menu, start, sys, theme, tray};
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;

pub const H: f32 = 48.0;
const SLOT: f32 = 44.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hit {
    None,
    Start,
    Group(usize),
    Chevron,
    Lang,
    System,
    Clock,
    ShowDesktop,
}

pub struct Group {
    pub key: String,
    pub app_id: Option<String>,
    pub name: String,
    pub icon: Option<String>, // shell parsing name for the icon
    pub fallback: Option<IWICBitmap>,
    pub wins: Vec<HWND>,
    pub pinned: bool,
}

struct Tb {
    hwnd: HWND,
    canvas: Canvas,
    groups: Vec<Group>,
    running_order: Vec<String>,
    idents: HashMap<isize, Identity>,
    fallback_icons: HashMap<String, Option<IWICBitmap>>,
    hover: Hit,
    press: Hit,
    foreground: HWND,
    clock: (String, String),
    lang: Option<(String, String)>,
    vol: u32,
    net: (u32, bool),
    bat: Option<(u8, bool)>,
    shellhook: u32,
    taskbar_created: u32,
    signature: String,
    topmost: bool,
    hover_since: u32,
}

static mut TB: Option<Tb> = None;

fn tb() -> &'static mut Tb {
    unsafe { TB.as_mut().unwrap() }
}

pub fn hwnd() -> HWND {
    unsafe { TB.as_ref().map(|t| t.hwnd).unwrap_or_default() }
}

pub fn height_px() -> i32 {
    (H * crate::system_scale()).round() as i32
}

pub fn groups() -> &'static Vec<Group> {
    &tb().groups
}

pub fn create() {
    unsafe {
        crate::register_class(w!("Shell_TrayWnd"), Some(proc_), false);
        let h = crate::create_popup(w!("Shell_TrayWnd"), WS_EX_TOPMOST);
        TB = Some(Tb {
            hwnd: h,
            canvas: Canvas::new(h),
            groups: vec![],
            running_order: vec![],
            idents: HashMap::new(),
            fallback_icons: HashMap::new(),
            hover: Hit::None,
            press: Hit::None,
            foreground: HWND::default(),
            clock: sys::clock(),
            lang: sys::input_language(),
            vol: sys::volume_glyph(),
            net: sys::network_glyph(),
            bat: sys::battery(),
            shellhook: RegisterWindowMessageW(w!("SHELLHOOK")),
            taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
            signature: String::new(),
            topmost: true,
            hover_since: 0,
        });
        place();
        let _ = RegisterShellHookWindow(h);
        refresh(true);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        SetTimer(h, crate::TIMER_CLOCK, 1000, None);
    }
}

fn place() {
    unsafe {
        let r = crate::screen_rect();
        let hp = height_px();
        let _ = SetWindowPos(
            tb().hwnd,
            HWND_TOPMOST,
            r.left,
            r.bottom - hp,
            r.right - r.left,
            hp,
            SWP_NOACTIVATE,
        );
        tb().canvas.resize();
    }
}

pub fn reserve_work_area() {
    unsafe {
        let r = crate::screen_rect();
        let mut wa = RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom - height_px() };
        let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, Some(&mut wa as *mut RECT as *mut _), SPIF_SENDCHANGE);
        // minimized windows disappear instead of piling up at the bottom of the screen
        let mut mm = MINIMIZEDMETRICS { cbSize: std::mem::size_of::<MINIMIZEDMETRICS>() as u32, ..Default::default() };
        let _ = SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, mm.cbSize, Some(&mut mm as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        mm.iArrange = MINIMIZEDMETRICS_ARRANGE(8); // ARW_HIDE
        let _ = SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, mm.cbSize, Some(&mut mm as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
}

fn centered() -> bool {
    theme::reg_dword(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", "TaskbarAl").unwrap_or(1) == 1
}

/// Rebuild the button list from pins + running windows. Repaints only if something changed.
pub fn refresh(force: bool) {
    let t = tb();
    let wins = sys::taskbar_windows();
    let ap = apps::a();
    unsafe {
        t.foreground = GetForegroundWindow();
    }
    // identity cache
    t.idents.retain(|k, _| wins.iter().any(|w| w.0 as isize == *k));
    let mut groups: Vec<Group> = Vec::new();
    for pin in ap.taskbar_pins.clone() {
        if let Some(app) = ap.get(&pin) {
            groups.push(Group {
                key: app.id.to_lowercase(),
                app_id: Some(app.id.clone()),
                name: app.name.clone(),
                icon: Some(app.parsing()),
                fallback: None,
                wins: vec![],
                pinned: true,
            });
        }
    }
    // windows: oldest first so new apps append at the end
    for &w in wins.iter().rev() {
        let id = t.idents.entry(w.0 as isize).or_insert_with(|| apps::window_identity(w)).clone();
        let (key, app_id, name, icon) = match ap.for_identity(&id) {
            Some(app) => (app.id.to_lowercase(), Some(app.id.clone()), app.name.clone(), Some(app.parsing())),
            None => {
                let k = id.aumid.clone().or(id.exe.clone()).unwrap_or_else(|| format!("hwnd{}", w.0 as isize)).to_lowercase();
                (k, None, sys::window_title(w), id.exe.clone())
            }
        };
        if let Some(g) = groups.iter_mut().find(|g| g.key == key) {
            g.wins.push(w);
            continue;
        }
        let fallback = if icon.is_none() || app_id.is_none() && id.exe.is_none() {
            let fk = format!("{}", w.0 as isize);
            t.fallback_icons.entry(fk).or_insert_with(|| sys::window_icon(w).and_then(crate::gfx::from_hicon)).clone()
        } else {
            None
        };
        groups.push(Group { key: key.clone(), app_id, name, icon, fallback, wins: vec![w], pinned: false });
        if !t.running_order.contains(&key) {
            t.running_order.push(key);
        }
    }
    // stable order for unpinned running apps
    let (mut pinned, mut running): (Vec<Group>, Vec<Group>) = groups.into_iter().partition(|g| g.pinned);
    t.running_order.retain(|k| running.iter().any(|g| &g.key == k));
    running.sort_by_key(|g| t.running_order.iter().position(|k| k == &g.key).unwrap_or(usize::MAX));
    pinned.extend(running);
    t.groups = pinned;

    let sig: String = t
        .groups
        .iter()
        .map(|g| format!("{}:{}:{};", g.key, g.wins.len(), g.wins.contains(&t.foreground)))
        .collect::<String>()
        + &format!("{}{:?}{:?}{}{:?}{:?}{}", t.clock.0, t.lang, t.bat, t.vol, t.net, t.hover, tray::visible().len());
    if force || sig != t.signature {
        t.signature = sig;
        unsafe {
            let _ = InvalidateRect(t.hwnd, None, false);
        }
    }
    fullscreen_check();
}

/// Drop below a fullscreen app (games, video) like Explorer does.
fn fullscreen_check() {
    unsafe {
        let t = tb();
        let fg = t.foreground;
        let mut full = false;
        if !fg.0.is_null() && fg != crate::desktop::hwnd() && fg != t.hwnd {
            let mut r = RECT::default();
            let _ = GetWindowRect(fg, &mut r);
            let m = crate::screen_rect();
            let style = GetWindowLongW(fg, GWL_STYLE) as u32;
            full = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
                && style & WS_CAPTION.0 != WS_CAPTION.0;
        }
        if full == t.topmost {
            t.topmost = !full;
            let _ = SetWindowPos(
                t.hwnd,
                if full { HWND_BOTTOM } else { HWND_TOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

// ------------------------------------------------------------------ layout

struct Item {
    hit: Hit,
    x: f32,
    w: f32,
}

fn layout() -> Vec<Item> {
    let t = tb();
    let (w, _) = t.canvas.size();
    let mut v = Vec::new();
    // right side, right to left
    let mut x = w - 12.0;
    v.push(Item { hit: Hit::ShowDesktop, x, w: 12.0 });
    let tw = crate::gfx::measure(&t.clock.0, crate::gfx::TEXT_FONT, 12.0, 400)
        .0
        .max(crate::gfx::measure(&t.clock.1, crate::gfx::TEXT_FONT, 12.0, 400).0);
    let cw = (tw + 16.0).ceil();
    x -= cw;
    v.push(Item { hit: Hit::Clock, x, w: cw });
    let n_sys = if t.bat.is_some() { 3.0 } else { 2.0 };
    let sw = 38.0 + (n_sys - 1.0) * 29.0;
    x -= sw;
    v.push(Item { hit: Hit::System, x, w: sw });
    if let Some((a, b)) = &t.lang {
        let lw = (crate::gfx::measure(a, crate::gfx::TEXT_FONT, 12.0, 400).0.max(crate::gfx::measure(b, crate::gfx::TEXT_FONT, 12.0, 400).0) + 10.0).ceil();
        x -= lw;
        v.push(Item { hit: Hit::Lang, x, w: lw });
    }
    if !tray::visible().is_empty() {
        x -= 5.0 + 32.0;
        v.push(Item { hit: Hit::Chevron, x, w: 32.0 });
    }
    // left / centre: Start + groups
    let n = 1 + t.groups.len();
    let total = n as f32 * SLOT;
    let x0 = if centered() { ((w - total) / 2.0).max(0.0).min((x - total).max(0.0)) } else { 0.0 };
    v.push(Item { hit: Hit::Start, x: x0, w: SLOT });
    for i in 0..t.groups.len() {
        v.push(Item { hit: Hit::Group(i), x: x0 + SLOT * (i + 1) as f32, w: SLOT });
    }
    v
}

fn hit_test(x: f32, y: f32) -> Hit {
    if !(0.0..=H).contains(&y) {
        return Hit::None;
    }
    for it in layout() {
        if x >= it.x && x < it.x + it.w {
            return it.hit;
        }
    }
    Hit::None
}

pub fn item_rect_px(hit: Hit) -> Option<RECT> {
    let t = tb();
    let s = t.canvas.scale;
    let mut wr = RECT::default();
    unsafe {
        let _ = GetWindowRect(t.hwnd, &mut wr);
    }
    layout().into_iter().find(|i| i.hit == hit).map(|i| RECT {
        left: wr.left + (i.x * s) as i32,
        top: wr.top,
        right: wr.left + ((i.x + i.w) * s) as i32,
        bottom: wr.bottom,
    })
}

// ------------------------------------------------------------------ paint

fn paint() {
    let th = crate::theme();
    let items = layout();
    let t = tb();
    let start_open = start::is_open();
    let fly = flyout::open_kind();
    if !t.canvas.begin() {
        return;
    }
    let (w, _) = t.canvas.size();
    let c = &mut t.canvas;
    c.clear(th.taskbar());
    c.rect(0.0, 0.0, w, 1.0, th.taskbar_line());
    let s = c.scale;
    for it in &items {
        let hovered = t.hover == it.hit;
        let pressed = t.press == it.hit && hovered;
        let bx = it.x + 2.0;
        match it.hit {
            Hit::Start => {
                if start_open {
                    c.rrect(bx, 4.0, 40.0, 40.0, 4.0, th.btn_active());
                    c.rrect_stroke(bx, 4.0, 40.0, 40.0, 4.0, th.btn_border(), 1.0);
                } else if hovered {
                    c.rrect(bx, 4.0, 40.0, 40.0, 4.0, th.btn_hover());
                }
                c.win_logo(bx + 20.0, 24.0, if pressed { 19.0 } else { 22.0 }, pressed);
            }
            Hit::Group(i) => {
                let g = &t.groups[i];
                let active = g.wins.contains(&t.foreground);
                if active {
                    c.rrect(bx, 4.0, 40.0, 40.0, 4.0, th.btn_active());
                    c.rrect_stroke(bx, 4.0, 40.0, 40.0, 4.0, th.btn_border(), 1.0);
                } else if hovered {
                    c.rrect(bx, 4.0, 40.0, 40.0, 4.0, th.btn_hover());
                }
                let size = if pressed { 20.0 } else { 24.0 };
                let px = (24.0 * s).round() as u32;
                let (key, bmp) = match (&g.icon, &g.fallback) {
                    (_, Some(f)) => (format!("hwnd:{}", g.key), Some(f.clone())),
                    (Some(p), None) => (format!("{}@{}", p, px), apps::a().icon(p, px)),
                    _ => (String::new(), None),
                };
                if bmp.is_some() {
                    c.image(&key, bmp.as_ref(), bx + 20.0 - size / 2.0, 24.0 - size / 2.0, size, size, 1.0);
                } else {
                    c.glyph(0xE737, bx + 20.0, 24.0, 18.0, th.text());
                }
                if !g.wins.is_empty() {
                    if active {
                        c.rrect(bx + 12.0, 41.0, 16.0, 3.0, 1.5, th.accent());
                    } else {
                        c.rrect(bx + 17.0, 41.0, 6.0, 3.0, 1.5, th.pill());
                    }
                }
            }
            Hit::Chevron => {
                if hovered || fly == flyout::Kind::Overflow {
                    c.rrect(it.x, 4.0, it.w, 40.0, 4.0, th.btn_hover());
                }
                c.glyph(0xE70E, it.x + it.w / 2.0, 24.0, 12.0, th.text());
            }
            Hit::Lang => {
                if hovered {
                    c.rrect(it.x, 4.0, it.w, 40.0, 4.0, th.btn_hover());
                }
                if let Some((a, b)) = &t.lang {
                    c.text(a, it.x, 7.0, it.w, 16.0, 12.0, 400, th.text(), Align::Center);
                    c.text(b, it.x, 23.0, it.w, 16.0, 12.0, 400, th.text(), Align::Center);
                }
            }
            Hit::System => {
                if hovered || fly == flyout::Kind::Quick {
                    c.rrect(it.x, 4.0, it.w, 40.0, 4.0, th.btn_hover());
                }
                let mut cx = it.x + 19.0;
                let (ng, online) = t.net;
                c.glyph(ng, cx, 24.0, 16.0, if online { th.text() } else { th.text() });
                cx += 29.0;
                c.glyph(t.vol, cx, 24.0, 16.0, th.text());
                if let Some((p, ch)) = t.bat {
                    cx += 29.0;
                    c.battery(cx, 24.0, p, ch, th.text(), th.taskbar());
                }
            }
            Hit::Clock => {
                if hovered || fly == flyout::Kind::Calendar {
                    c.rrect(it.x, 4.0, it.w, 40.0, 4.0, th.btn_hover());
                }
                c.text(&t.clock.0, it.x, 7.0, it.w - 8.0, 16.0, 12.0, 400, th.text(), Align::End);
                c.text(&t.clock.1, it.x, 23.0, it.w - 8.0, 16.0, 12.0, 400, th.text(), Align::End);
            }
            Hit::ShowDesktop => {
                if hovered {
                    c.rect(it.x, 12.0, 1.0, 24.0, col(0x808080, 0.6));
                }
            }
            Hit::None => {}
        }
    }
    c.end();
}

// ------------------------------------------------------------------ actions

fn group_click(i: usize) {
    let Some(g) = tb().groups.get(i) else { return };
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
    if g.wins.is_empty() || shift {
        launch_group(g);
        return;
    }
    if g.wins.len() == 1 {
        let w = g.wins[0];
        if w == tb().foreground && unsafe { !IsIconic(w).as_bool() } {
            crate::wm::minimize_and_activate_next(w);
        } else {
            sys::activate(w);
        }
        return;
    }
    // several windows: show their live previews to choose from
    flyout::show_preview(i, true);
}

fn launch_group(g: &Group) {
    if g.app_id.as_deref() == Some("Microsoft.Windows.Explorer") {
        crate::files::open(crate::fsx::Loc::Home, None);
        return;
    }
    if let Some(id) = &g.app_id {
        apps::launch_app(id);
    } else if let Some(p) = &g.icon {
        apps::launch(p, "open");
    }
}

fn group_menu(i: usize, _pt: POINT) {
    let Some(g) = tb().groups.get(i) else { return };
    let name = g.name.clone();
    let app_id = g.app_id.clone();
    let wins = g.wins.clone();
    let px = (16.0 * crate::system_scale()).round() as u32;
    let icon = match (&g.icon, &g.fallback) {
        (_, Some(f)) => Some(f.clone()),
        (Some(p), None) => apps::a().icon(p, px),
        _ => None,
    };
    // Windows 11 jump list: app, pin toggle, close
    let mut items = vec![menu::Item::new(1, &name).icon(icon)];
    if let Some(id) = &app_id {
        let l = if apps::a().is_taskbar_pinned(id) { "Unpin from taskbar" } else { "Pin to taskbar" };
        items.push(menu::Item::new(2, l).glyph(menu::glyph_for(l)));
    }
    if !wins.is_empty() {
        let l = if wins.len() == 1 { "Close window" } else { "Close all windows" };
        items.push(menu::Item::new(3, l).glyph(0xE8BB));
    }
    let x = item_rect_px(Hit::Group(i)).map(|r| (r.left + r.right) / 2).unwrap_or(cursor().x);
    match menu::show(tb().hwnd, items, menu::Place::Above { x, centered: true }) {
        1 => launch_group(&tb().groups[i]),
        2 => {
            if let Some(id) = app_id {
                apps::a().toggle_taskbar_pin(&id);
                refresh(true);
            }
        }
        3 => wins.iter().for_each(|w| sys::close(*w)),
        _ => {}
    }
}

fn bar_menu(pt: POINT) {
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
    let px = (16.0 * crate::system_scale()).round() as u32;
    let tm = apps::shell_icon(r"C:\Windows\System32\Taskmgr.exe", px);
    let mut items = vec![menu::Item::new(1, "Task Manager").icon(tm), menu::Item::sep(), menu::Item::new(2, "Taskbar settings").glyph(0xE713)];
    if shift {
        items.push(menu::Item::sep());
        items.push(menu::Item::new(3, "Restart QuantOS").glyph(0xE72C));
        items.push(menu::Item::new(4, "Exit to Explorer").glyph(0xE7E8));
    }
    match menu::show(tb().hwnd, items, menu::Place::Above { x: pt.x, centered: false }) {
        1 => crate::shell_exec("taskmgr.exe", ""),
        2 => crate::shell_exec("ms-settings:taskbar", ""),
        3 => {
            if let Ok(exe) = std::env::current_exe() {
                crate::shell_exec(&exe.to_string_lossy(), "--restart");
            }
            unsafe { PostQuitMessage(0) };
        }
        4 => {
            unsafe { PostQuitMessage(0) };
            crate::shell_exec("explorer.exe", "");
        }
        _ => {}
    }
}

pub fn show_desktop() {
    let wins = sys::taskbar_windows();
    let any_open = wins.iter().any(|w| unsafe { !IsIconic(*w).as_bool() });
    for w in wins {
        unsafe {
            if any_open {
                let _ = ShowWindowAsync(w, SW_MINIMIZE);
            } else {
                let _ = ShowWindowAsync(w, SW_RESTORE);
            }
        }
    }
}

fn hotkey(id: i32) {
    match id {
        crate::HK_EXPLORER => crate::files::open(crate::fsx::Loc::Home, None),
        crate::HK_DESKTOP => show_desktop(),
        crate::HK_MINIMIZE => sys::taskbar_windows().into_iter().for_each(sys::minimize),
        crate::HK_RUN => crate::run_dialog(),
        crate::HK_SETTINGS => crate::shell_exec("ms-settings:", ""),
        crate::HK_SEARCH | crate::HK_CTRL_ESC => start::toggle(),
        crate::HK_TASKMGR => crate::shell_exec("taskmgr.exe", ""),
        id if (crate::HK_LEFT..crate::HK_LEFT + 4).contains(&id) => crate::wm::arrow((id - crate::HK_LEFT) as u32),
        crate::HK_WIN_X => {
            let r = item_rect_px(Hit::Start).unwrap_or_default();
            start::power_user_menu(POINT { x: r.left, y: r.top });
        }
        crate::HK_WIN_A => flyout::toggle(flyout::Kind::Quick),
        crate::HK_WIN_N => flyout::toggle(flyout::Kind::Calendar),
        crate::HK_WIN_B => flyout::toggle(flyout::Kind::Overflow),
        crate::HK_SNIP => crate::shell_exec("ms-screenclip:", ""),
        crate::HK_WIN_P => crate::shell_exec("DisplaySwitch.exe", ""),
        crate::HK_PRTSC => crate::wm::screenshot(),
        crate::HK_WIN_TAB => unsafe {
            // Explorer's Task View is gone; Windows' own persistent window switcher instead
            let keys = [VK_CONTROL, VK_MENU, VK_TAB];
            let mut inputs = vec![];
            for k in keys.iter() {
                inputs.push(key_input(*k, false));
            }
            for k in keys.iter().rev() {
                inputs.push(key_input(*k, true));
            }
            SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        },
        id if (crate::HK_NUM..crate::HK_NUM + 9).contains(&id) => activate_nth((id - crate::HK_NUM) as usize),
        _ => {}
    }
}

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } },
    }
}

/// Win+1..9: like clicking the nth taskbar button.
fn activate_nth(n: usize) {
    if n < tb().groups.len() {
        group_click(n);
    }
}

fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    p
}

fn update_status() {
    let t = tb();
    t.clock = sys::clock();
    t.lang = sys::input_language();
    t.vol = sys::volume_glyph();
    t.net = sys::network_glyph();
    t.bat = sys::battery();
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(t) = TB.as_mut() else { return DefWindowProcW(h, msg, wp, lp) };
    if msg == t.shellhook && t.shellhook != 0 {
        refresh(false);
        flyout::on_windows_changed();
        return LRESULT(0);
    }
    if msg == t.taskbar_created && t.taskbar_created != 0 {
        return LRESULT(0);
    }
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            paint();
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let (x, y) = crate::mouse_dip(h, lp);
            let hit = hit_test(x, y);
            if hit != t.hover {
                t.hover = hit;
                crate::track_leave(h);
                let _ = InvalidateRect(h, None, false);
                t.hover_since = windows::Win32::System::SystemInformation::GetTickCount();
                if let Hit::Group(_) = hit {
                    SetTimer(h, crate::TIMER_HOVER, 450, None);
                } else {
                    flyout::hover_left_taskbar();
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            t.hover = Hit::None;
            t.press = Hit::None;
            flyout::hover_left_taskbar();
            let _ = InvalidateRect(h, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let (x, y) = crate::mouse_dip(h, lp);
            t.press = hit_test(x, y);
            let _ = KillTimer(h, crate::TIMER_HOVER);
            let _ = InvalidateRect(h, None, false);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = crate::mouse_dip(h, lp);
            let hit = hit_test(x, y);
            let pressed = t.press;
            t.press = Hit::None;
            let _ = InvalidateRect(h, None, false);
            if hit != pressed {
                return LRESULT(0);
            }
            match hit {
                Hit::Start => start::toggle(),
                Hit::Group(i) => group_click(i),
                Hit::ShowDesktop => show_desktop(),
                Hit::Lang => {
                    sys::next_input_language();
                }
                Hit::Chevron => flyout::toggle(flyout::Kind::Overflow),
                Hit::System => flyout::toggle(flyout::Kind::Quick),
                Hit::Clock => flyout::toggle(flyout::Kind::Calendar),
                Hit::None => {}
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let (x, y) = crate::mouse_dip(h, lp);
            if let Hit::Group(i) = hit_test(x, y) {
                if let Some(g) = tb().groups.get(i) {
                    launch_group(g);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = crate::mouse_dip(h, lp);
            t.press = Hit::None;
            flyout::hide();
            match hit_test(x, y) {
                Hit::Group(i) => group_menu(i, cursor()),
                Hit::Start => start::power_user_menu(cursor()),
                _ => bar_menu(cursor()),
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wp.0 == crate::TIMER_TRIM {
                let _ = KillTimer(h, crate::TIMER_TRIM);
                if crate::files::count() == 0 && !start::is_open() && flyout::open_kind() == flyout::Kind::None {
                    crate::trim_memory();
                }
                return LRESULT(0);
            }
            if wp.0 == crate::TIMER_HOVER {
                let _ = KillTimer(h, crate::TIMER_HOVER);
                if let Hit::Group(i) = t.hover {
                    if !t.groups.get(i).map(|g| g.wins.is_empty()).unwrap_or(true) {
                        flyout::show_preview(i, false);
                    }
                }
            } else {
                update_status();
                refresh(false);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            hotkey(wp.0 as i32);
            LRESULT(0)
        }
        crate::WM_TOGGLE_START => {
            start::toggle();
            LRESULT(0)
        }
        crate::WM_TRAY_CHANGED => {
            refresh(false);
            flyout::on_tray_changed();
            LRESULT(0)
        }
        WM_COPYDATA => crate::files::on_copydata(lp).or_else(|| tray::on_copydata(lp)).unwrap_or_else(|| DefWindowProcW(h, msg, wp, lp)),
        crate::WM_OPEN_FILES => {
            crate::files::on_open_message(lp);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            place();
            reserve_work_area();
            crate::desktop::place();
            let _ = InvalidateRect(h, None, false);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let what = if lp.0 != 0 { PCWSTR(lp.0 as *const u16).to_string().unwrap_or_default() } else { String::new() };
            if what == "ImmersiveColorSet" {
                crate::reload_theme();
                start::on_theme();
                flyout::on_theme();
            }
            if wp.0 as u32 == SPI_SETWORKAREA.0 {
                // someone else changed it (e.g. a display change): put ours back
                let r = crate::screen_rect();
                let mut wa = RECT::default();
                let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
                if wa.bottom != r.bottom - height_px() {
                    reserve_work_area();
                }
            }
            if wp.0 as u32 == SPI_SETDESKWALLPAPER.0 {
                crate::desktop::reload_wallpaper();
            }
            let _ = InvalidateRect(h, None, false);
            LRESULT(0)
        }
        WM_SIZE => {
            t.canvas.resize();
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => LRESULT(0),
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
