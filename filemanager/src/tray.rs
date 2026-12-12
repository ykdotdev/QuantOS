//! Notification-area icons: the Shell_NotifyIcon protocol (WM_COPYDATA to "Shell_TrayWnd").
#![allow(static_mut_refs)]

use crate::gfx;
use windows::core::GUID;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;

#[repr(C)]
struct NotifyIconData32 {
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    flags: u32,
    callback: u32,
    hicon: u32,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: GUID,
    balloon_icon: u32,
}

#[repr(C)]
struct TrayData {
    signature: u32,
    message: u32,
    nid: NotifyIconData32,
}

const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_STATE: u32 = 8;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 1;

pub struct TrayIcon {
    pub hwnd: HWND,
    pub uid: u32,
    pub guid: Option<GUID>,
    pub callback: u32,
    pub version: u32,
    pub tip: String,
    pub hidden: bool,
    pub bmp: Option<IWICBitmap>,
    pub serial: u64, // changes when the icon image changes
}

static mut ICONS: Vec<TrayIcon> = Vec::new();
static mut SERIAL: u64 = 0;

pub fn icons() -> &'static mut Vec<TrayIcon> {
    unsafe { &mut ICONS }
}

pub fn visible() -> Vec<usize> {
    unsafe {
        ICONS.retain(|i| IsWindow(i.hwnd).as_bool());
        ICONS.iter().enumerate().filter(|(_, i)| !i.hidden && i.bmp.is_some()).map(|(n, _)| n).collect()
    }
}

fn utf16(s: &[u16]) -> String {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n])
}

/// Handle WM_COPYDATA sent to the taskbar. Returns Some(result) when it was a tray message.
pub fn on_copydata(lp: LPARAM) -> Option<LRESULT> {
    unsafe {
        let cds = &*(lp.0 as *const COPYDATASTRUCT);
        if cds.dwData != 1 || (cds.cbData as usize) < std::mem::size_of::<TrayData>() - 64 {
            return if cds.dwData == 0 || cds.dwData == 3 { Some(LRESULT(0)) } else { None };
        }
        let d = &*(cds.lpData as *const TrayData);
        if d.signature != 0x34753423 {
            return Some(LRESULT(0));
        }
        let n = &d.nid;
        let hwnd = HWND(n.hwnd as i32 as isize as *mut _);
        let guid = if n.flags & NIF_GUID != 0 { Some(n.guid) } else { None };
        let pos = ICONS.iter().position(|i| match (guid, i.guid) {
            (Some(a), Some(b)) => a == b,
            _ => i.hwnd == hwnd && i.uid == n.uid,
        });
        match d.message {
            0 | 1 => {
                // NIM_ADD / NIM_MODIFY
                if d.message == 0 && pos.is_some() {
                    return Some(LRESULT(0));
                }
                if d.message == 1 && pos.is_none() {
                    return Some(LRESULT(0));
                }
                let idx = match pos {
                    Some(p) => p,
                    None => {
                        ICONS.push(TrayIcon {
                            hwnd,
                            uid: n.uid,
                            guid,
                            callback: 0,
                            version: 0,
                            tip: String::new(),
                            hidden: false,
                            bmp: None,
                            serial: 0,
                        });
                        ICONS.len() - 1
                    }
                };
                let ic = &mut ICONS[idx];
                ic.hwnd = hwnd;
                if n.flags & NIF_MESSAGE != 0 {
                    ic.callback = n.callback;
                }
                if n.flags & NIF_TIP != 0 {
                    ic.tip = utf16(&n.tip);
                }
                if n.flags & NIF_STATE != 0 && n.state_mask & NIS_HIDDEN != 0 {
                    ic.hidden = n.state & NIS_HIDDEN != 0;
                }
                if n.flags & NIF_ICON != 0 {
                    let h = HICON(n.hicon as i32 as isize as *mut _);
                    ic.bmp = if h.0.is_null() { None } else { gfx::from_hicon(h) };
                    SERIAL += 1;
                    ic.serial = SERIAL;
                }
            }
            2 => {
                if let Some(p) = pos {
                    ICONS.remove(p);
                }
            }
            4 => {
                if let Some(p) = pos {
                    ICONS[p].version = n.version;
                }
            }
            _ => {}
        }
        let _ = PostMessageW(crate::taskbar::hwnd(), crate::WM_TRAY_CHANGED, WPARAM(0), LPARAM(0));
        Some(LRESULT(1))
    }
}

/// Forward a click to the icon's owner. `msg` is WM_LBUTTONUP / WM_RBUTTONUP / WM_LBUTTONDBLCLK.
pub fn click(idx: usize, msg: u32, screen: POINT) {
    unsafe {
        let Some(ic) = ICONS.get(idx) else { return };
        if ic.callback == 0 {
            return;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(ic.hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let send = |m: u32| {
            if ic.version >= 4 {
                let wp = ((screen.y as u32 & 0xFFFF) << 16) | (screen.x as u32 & 0xFFFF);
                let lp = ((ic.uid & 0xFFFF) << 16) | (m & 0xFFFF);
                let _ = PostMessageW(ic.hwnd, ic.callback, WPARAM(wp as usize), LPARAM(lp as isize));
            } else {
                let _ = PostMessageW(ic.hwnd, ic.callback, WPARAM(ic.uid as usize), LPARAM(m as isize));
            }
        };
        match msg {
            WM_LBUTTONUP => {
                send(WM_LBUTTONDOWN);
                send(WM_LBUTTONUP);
                if ic.version >= 4 {
                    send(WM_USER); // NIN_SELECT
                }
            }
            WM_RBUTTONUP => {
                send(WM_RBUTTONDOWN);
                send(WM_RBUTTONUP);
                if ic.version >= 4 {
                    send(WM_CONTEXTMENU);
                }
            }
            WM_LBUTTONDBLCLK => send(WM_LBUTTONDBLCLK),
            _ => {}
        }
    }
}
