//! Windows 11 (Fluent) context menus: rounded, shadowed, 14px text, 16px icons, check marks,
//! keyboard navigation and an optional row of icon buttons on top (Explorer's Cut/Copy/Rename/
//! Share/Delete row). Modal like TrackPopupMenu: `show` returns the chosen id, or 0.
#![allow(static_mut_refs)]

use crate::gfx::{col, Align, Canvas, TEXT_FONT};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const ITEM_H: f32 = 32.0;
const SEP_H: f32 = 9.0;
const TOOL: f32 = 40.0;
const PAD: f32 = 4.0;

#[derive(Clone, Default)]
pub struct Item {
    pub id: u32,
    pub label: String,
    pub glyph: u32,
    pub icon: Option<IWICBitmap>,
    pub accel: String,
    pub checked: bool,
    pub disabled: bool,
    pub tool: bool,
}

impl Item {
    pub fn new(id: u32, label: &str) -> Item {
        Item { id, label: label.to_string(), ..Default::default() }
    }
    pub fn sep() -> Item {
        Item::default()
    }
    pub fn glyph(mut self, g: u32) -> Item {
        self.glyph = g;
        self
    }
    pub fn icon(mut self, b: Option<IWICBitmap>) -> Item {
        self.icon = b;
        self
    }
    pub fn accel(mut self, a: &str) -> Item {
        self.accel = a.to_string();
        self
    }
    pub fn checked(mut self, c: bool) -> Item {
        self.checked = c;
        self
    }
    pub fn disabled(mut self, d: bool) -> Item {
        self.disabled = d;
        self
    }
    /// Shown as an icon button in the row at the top of the menu.
    pub fn tool(mut self) -> Item {
        self.tool = true;
        self
    }
    fn is_sep(&self) -> bool {
        self.id == 0 && !self.tool
    }
}

#[derive(Clone, Copy)]
pub enum Place {
    /// content's top-left corner at this screen point (flips to stay on screen)
    Point(i32, i32),
    /// just above the taskbar; `x` is the left edge, or the centre when `centered`
    Above { x: i32, centered: bool },
}

struct Menu {
    hwnd: HWND,
    canvas: Canvas,
    items: Vec<Item>,
    hover: Option<usize>,
    press: Option<usize>,
    result: u32,
    done: bool,
    text_x: f32,
}

static mut M: Option<Menu> = None;

fn m() -> &'static mut Menu {
    unsafe {
        if M.is_none() {
            crate::register_class(w!("SlimMenu"), Some(proc_), false);
            let h = crate::create_popup(w!("SlimMenu"), WS_EX_TOPMOST | WS_EX_LAYERED);
            M = Some(Menu { hwnd: h, canvas: Canvas::new_layered(h, 8.0), items: vec![], hover: None, press: None, result: 0, done: true, text_x: 12.0 });
        }
        M.as_mut().unwrap()
    }
}

pub fn is_menu(h: HWND) -> bool {
    unsafe { M.as_ref().map(|m| m.hwnd == h && !h.0.is_null()).unwrap_or(false) }
}

pub fn is_open() -> bool {
    unsafe { M.as_ref().map(|m| !m.done).unwrap_or(false) }
}

fn tools(items: &[Item]) -> Vec<usize> {
    items.iter().enumerate().filter(|(_, i)| i.tool).map(|(n, _)| n).collect()
}

/// (x, y, w, h) of every item in content DIPs.
fn layout(items: &[Item], width: f32) -> Vec<(f32, f32, f32, f32)> {
    let mut out = vec![(0.0, 0.0, 0.0, 0.0); items.len()];
    let t = tools(items);
    let mut y = PAD;
    if !t.is_empty() {
        let total = t.len() as f32 * TOOL;
        let mut x = ((width - total) / 2.0).max(PAD);
        for &n in &t {
            out[n] = (x, y, TOOL, TOOL);
            x += TOOL;
        }
        y += TOOL + 1.0;
        y += SEP_H - 1.0;
    }
    for (n, it) in items.iter().enumerate() {
        if it.tool {
            continue;
        }
        let h = if it.is_sep() { SEP_H } else { ITEM_H };
        out[n] = (0.0, y, width, h);
        y += h;
    }
    out
}

fn content_size(items: &[Item]) -> (f32, f32, f32) {
    let has_icon = items.iter().any(|i| !i.tool && (i.glyph != 0 || i.icon.is_some() || i.checked));
    let text_x = if has_icon { 40.0 } else { 12.0 };
    let mut w: f32 = 160.0;
    for it in items.iter().filter(|i| !i.tool && !i.is_sep()) {
        let tw = crate::gfx::measure(&it.label, TEXT_FONT, 14.0, 400).0;
        let aw = if it.accel.is_empty() { 0.0 } else { crate::gfx::measure(&it.accel, TEXT_FONT, 12.0, 400).0 + 28.0 };
        w = w.max(text_x + tw + aw + 20.0);
    }
    let nt = tools(items).len() as f32;
    w = w.max(nt * TOOL + 2.0 * PAD).min(420.0).ceil();
    let l = layout(items, w);
    let h = l.iter().map(|r| r.1 + r.3).fold(0.0f32, f32::max) + PAD;
    (w, h.ceil(), text_x)
}

fn selectable(n: usize) -> bool {
    let it = &m().items[n];
    !it.is_sep() && !it.disabled && it.id != 0
}

pub fn show(owner: HWND, items: Vec<Item>, place: Place) -> u32 {
    if items.iter().all(|i| i.is_sep()) || is_open() {
        return 0;
    }
    unsafe {
        // Windows destroys the menu's window together with the window that owns it
        if M.as_ref().map(|m| !IsWindow(m.hwnd).as_bool()).unwrap_or(false) {
            M = None;
        }
    }
    let me = m();
    let h = me.hwnd;
    let (cw, ch, text_x) = content_size(&items);
    me.items = items;
    me.text_x = text_x;
    me.hover = None;
    me.press = None;
    me.result = 0;
    me.done = false;
    me.canvas.forget_all();
    unsafe {
        // position on the monitor of the anchor point
        let anchor = match place {
            Place::Point(x, y) => POINT { x, y },
            Place::Above { x, .. } => {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                POINT { x, y: p.y }
            }
        };
        let mon = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;
        let s = crate::dpi_scale(h).max(crate::system_scale());
        let (wpx, hpx) = ((cw * s).round() as i32, (ch * s).round() as i32);
        let mpx = (16.0 * s).round() as i32;
        let gap = (8.0 * s).round() as i32;
        let (mut x, mut y) = match place {
            Place::Point(x, y) => {
                let mut x = x;
                let mut y = y;
                if x + wpx > work.right {
                    x -= wpx;
                }
                if y + hpx > work.bottom {
                    y -= hpx;
                }
                (x, y)
            }
            Place::Above { x, centered } => (if centered { x - wpx / 2 } else { x }, work.bottom - gap - hpx),
        };
        x = x.clamp(work.left + gap, (work.right - gap - wpx).max(work.left));
        y = y.clamp(work.top, (work.bottom - hpx).max(work.top));
        let _ = SetWindowLongPtrW(h, GWLP_HWNDPARENT, owner.0 as isize);
        let _ = SetWindowPos(h, HWND_TOPMOST, x - mpx, y - mpx, wpx + 2 * mpx, hpx + 2 * mpx, SWP_NOACTIVATE);
        paint();
        let prev = GetForegroundWindow();
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(h);
        SetCapture(h);
        let mut msg = MSG::default();
        while m().hwnd == h && !m().done {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let me = m();
        if me.hwnd != h {
            return 0; // this menu died with its window and another one has opened since
        }
        me.done = true;
        if GetCapture() == h {
            let _ = ReleaseCapture();
        }
        let _ = ShowWindow(h, SW_HIDE);
        // let go of the owner, so that closing it later leaves the menu alone
        let _ = SetWindowLongPtrW(h, GWLP_HWNDPARENT, 0);
        if !prev.0.is_null() && prev != h && IsWindowVisible(prev).as_bool() {
            let _ = SetForegroundWindow(prev);
        }
        me.result
    }
}

/// First answer wins: releasing capture and hiding the window afterwards also report "cancel".
fn finish(result: u32) {
    let me = m();
    if !me.done {
        me.result = result;
        me.done = true;
    }
}

fn hit(x: f32, y: f32) -> Option<usize> {
    let me = m();
    let (w, h) = me.canvas.size();
    if x < 0.0 || y < 0.0 || x >= w || y >= h {
        return None;
    }
    layout(&me.items, w).iter().position(|&(ix, iy, iw, ih)| x >= ix && x < ix + iw && y >= iy && y < iy + ih)
}

fn outside(x: f32, y: f32) -> bool {
    let (w, h) = m().canvas.size();
    x < 0.0 || y < 0.0 || x >= w || y >= h
}

fn paint() {
    let th = crate::theme();
    let me = m();
    if !me.canvas.begin() {
        return;
    }
    let (w, _) = me.canvas.size();
    let lay = layout(&me.items, w);
    let c = &mut me.canvas;
    let hc = |a: f32, normal| th.hc_mix(a).unwrap_or(normal);
    c.clear(hc(0.0, if th.dark { col(0x2C2C2C, 1.0) } else { col(0xF9F9F9, 1.0) }));
    let hover_c = hc(0.35, if th.dark { col(0xFFFFFF, 0.0605) } else { col(0x000000, 0.0373) });
    let press_c = hc(0.25, if th.dark { col(0xFFFFFF, 0.0419) } else { col(0x000000, 0.0241) });
    let line_c = hc(1.0, if th.dark { col(0xFFFFFF, 0.0837) } else { col(0x000000, 0.0803) });
    let text_c = hc(1.0, th.text());
    let dis_c = hc(0.6, if th.dark { col(0xFFFFFF, 0.3628) } else { col(0x000000, 0.3614) });
    let px16 = (16.0 * c.scale).round();
    let has_tools = me.items.iter().any(|i| i.tool);
    if has_tools {
        let ty = PAD + TOOL + 4.0;
        c.rect(0.0, ty, w, 1.0, line_c);
    }
    for (n, it) in me.items.iter().enumerate() {
        let (x, y, iw, ih) = lay[n];
        if it.is_sep() {
            c.rect(0.0, y + 4.0, w, 1.0, line_c);
            continue;
        }
        let hot = me.hover == Some(n) && !it.disabled;
        if hot {
            let bg = if me.press == Some(n) { press_c } else { hover_c };
            if it.tool {
                c.rrect(x + 2.0, y + 2.0, iw - 4.0, ih - 4.0, 4.0, bg);
            } else {
                c.rrect(x + 4.0, y + 2.0, iw - 8.0, ih - 4.0, 4.0, bg);
            }
        }
        let fg = if it.disabled { dis_c } else { text_c };
        if it.tool {
            c.glyph(it.glyph, x + iw / 2.0, y + ih / 2.0, 16.0, fg);
            continue;
        }
        let cy = y + ih / 2.0;
        if let Some(b) = &it.icon {
            let key = format!("mi{:?}", b.as_raw());
            c.image(&key, Some(b), 12.0, cy - 8.0, 16.0, 16.0, if it.disabled { 0.4 } else { 1.0 });
            let _ = px16;
        } else if it.glyph != 0 {
            c.glyph(it.glyph, 20.0, cy, 16.0, fg);
        } else if it.checked {
            c.glyph(0xE73E, 20.0, cy, 14.0, fg);
        }
        let tx = me.text_x;
        c.text(&it.label, tx, y, w - tx - 12.0, ih, 14.0, 400, fg, Align::Start);
        if !it.accel.is_empty() {
            c.text(&it.accel, tx, y, w - tx - 12.0, ih, 12.0, 400, hc(1.0, th.text3()), Align::End);
        }
    }
    c.end();
}

fn step(dir: i32) {
    let me = m();
    let n = me.items.len();
    if n == 0 {
        return;
    }
    let mut i = me.hover.map(|h| h as i32).unwrap_or(if dir > 0 { -1 } else { n as i32 });
    for _ in 0..n {
        i = (i + dir).rem_euclid(n as i32);
        if selectable(i as usize) {
            me.hover = Some(i as usize);
            crate::invalidate(me.hwnd);
            return;
        }
    }
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(me) = M.as_mut() else { return DefWindowProcW(h, msg, wp, lp) };
    match msg {
        WM_TIMER if wp.0 == crate::TIMER_REPAINT => {
            let _ = KillTimer(h, crate::TIMER_REPAINT);
            if !me.done {
                paint();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = me.canvas.mouse(lp);
            let n = hit(x, y).filter(|&n| selectable(n));
            if n != me.hover && (n.is_some() || !outside(x, y)) {
                me.hover = n;
                crate::invalidate(h);
            } else if n.is_none() && outside(x, y) && me.hover.is_some() && me.press.is_none() {
                me.hover = None;
                crate::invalidate(h);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let (x, y) = me.canvas.mouse(lp);
            if outside(x, y) {
                finish(0);
            } else {
                me.press = hit(x, y).filter(|&n| selectable(n));
                crate::invalidate(h);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let (x, y) = me.canvas.mouse(lp);
            let n = hit(x, y).filter(|&n| selectable(n));
            me.press = None;
            if let Some(n) = n {
                finish(me.items[n].id);
            }
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            match vk {
                VK_ESCAPE => finish(0),
                VK_MENU | VK_F10 => finish(0),
                VK_UP => step(-1),
                VK_DOWN | VK_TAB => step(1),
                VK_LEFT => step(-1),
                VK_RIGHT => step(1),
                VK_HOME => {
                    me.hover = None;
                    step(1)
                }
                VK_END => {
                    me.hover = None;
                    step(-1)
                }
                VK_RETURN | VK_SPACE => {
                    if let Some(n) = me.hover {
                        finish(me.items[n].id);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wp.0 as u32) {
                let ch = ch.to_ascii_lowercase();
                let hits: Vec<usize> = (0..me.items.len())
                    .filter(|&n| selectable(n) && me.items[n].label.to_lowercase().starts_with(ch))
                    .collect();
                if hits.len() == 1 {
                    finish(me.items[hits[0]].id);
                } else if !hits.is_empty() {
                    let cur = me.hover.unwrap_or(usize::MAX);
                    me.hover = Some(*hits.iter().find(|&&n| n > cur || cur == usize::MAX).unwrap_or(&hits[0]));
                    crate::invalidate(h);
                }
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                finish(0);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if HWND(lp.0 as _) != h {
                finish(0);
            }
            LRESULT(0)
        }
        WM_CANCELMODE => {
            finish(0);
            LRESULT(0)
        }
        WM_DESTROY => {
            finish(0);
            let _ = PostMessageW(None, WM_NULL, WPARAM(0), LPARAM(0)); // wake the loop in show()
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

/// Icons for the common labels used around the shell.
pub fn glyph_for(label: &str) -> u32 {
    match label {
        "Taskbar settings" | "App settings" | "Change account settings" => 0xE713,
        "Unpin from taskbar" | "Unpin from Start" | "Unpin from Quick access" => 0xE77A,
        "Pin to taskbar" | "Pin to Start" | "Pin to Quick access" => 0xE718,
        "Close window" | "Close all windows" => 0xE8BB,
        "Run as administrator" => 0xE7EF,
        "Open file location" => 0xE838,
        "Uninstall" => 0xE74D,
        "Sleep" => 0xE708,
        "Shut down" => 0xE7E8,
        "Restart" => 0xE777,
        "Refresh" => 0xE72C,
        "New folder" => 0xE8F4,
        "Open in Terminal" => 0xE756,
        "Display settings" => 0xE7F4,
        "Personalise" | "Personalize" => 0xE771,
        "Properties" => 0xE946,
        "Open" => 0xE8E5,
        "Copy as path" => 0xE62F,
        "Show more options" => 0xE8A7,
        _ => 0,
    }
}

/// Convenience for simple label lists: (id, label), id 0 = separator.
pub fn simple(items: &[(u32, &str)], icons: bool) -> Vec<Item> {
    items
        .iter()
        .map(|&(id, l)| if id == 0 { Item::sep() } else { Item::new(id, l).glyph(if icons { glyph_for(l) } else { 0 }) })
        .collect()
}
