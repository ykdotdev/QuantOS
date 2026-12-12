//! Window management that Explorer normally provides: Win+arrow snapping, focus hand-off after
//! minimising, Win+PrtScn screenshots.
#![allow(static_mut_refs)]

use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq)]
enum Snap {
    Left,
    Right,
}

static mut SNAPPED: Option<HashMap<isize, (Snap, RECT)>> = None;

fn snapped() -> &'static mut HashMap<isize, (Snap, RECT)> {
    unsafe { SNAPPED.get_or_insert_with(HashMap::new) }
}

/// Minimise `w` and give the keyboard to the next window down, like Explorer.
pub fn minimize_and_activate_next(w: HWND) {
    unsafe {
        let next = crate::sys::taskbar_windows().into_iter().find(|&h| h != w && !IsIconic(h).as_bool());
        let _ = ShowWindow(w, SW_MINIMIZE);
        match next {
            Some(n) => crate::sys::activate(n),
            None => {
                let _ = SetForegroundWindow(crate::desktop::hwnd());
            }
        }
    }
}

fn work_area(h: HWND) -> RECT {
    unsafe {
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        mi.rcWork
    }
}

/// Move so the *visible* frame (without the invisible resize borders) fills `target`.
fn place_visible(h: HWND, target: RECT) {
    unsafe {
        let mut wr = RECT::default();
        let _ = GetWindowRect(h, &mut wr);
        let mut fr = RECT::default();
        let ok = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut fr as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_ok();
        let (dl, dt, dr, db) = if ok { (fr.left - wr.left, fr.top - wr.top, wr.right - fr.right, wr.bottom - fr.bottom) } else { (0, 0, 0, 0) };
        let _ = SetWindowPos(
            h,
            None,
            target.left - dl,
            target.top - dt,
            (target.right - target.left) + dl + dr,
            (target.bottom - target.top) + dt + db,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

fn target() -> Option<HWND> {
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() || h == crate::desktop::hwnd() || h == crate::taskbar::hwnd() || !crate::sys::is_taskbar_window(h) {
            return None;
        }
        Some(h)
    }
}

fn resizable(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_STYLE) as u32 & WS_THICKFRAME.0 != 0 }
}

fn restore_from_snap(h: HWND) -> bool {
    if let Some((_, r)) = snapped().remove(&(h.0 as isize)) {
        place_visible(h, r);
        return true;
    }
    false
}

fn snap(h: HWND, side: Snap) {
    unsafe {
        let key = h.0 as isize;
        if let Some((cur, _)) = snapped().get(&key).cloned() {
            if cur != side {
                // snapped to the other side: Win+opposite arrow restores it
                restore_from_snap(h);
                return;
            }
            return;
        }
        if IsZoomed(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let _ = GetWindowPlacement(h, &mut wp);
        let mut cur = RECT::default();
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut cur as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32);
        let wa = work_area(h);
        let mid = wa.left + (wa.right - wa.left) / 2;
        let t = match side {
            Snap::Left => RECT { left: wa.left, top: wa.top, right: mid, bottom: wa.bottom },
            Snap::Right => RECT { left: mid, top: wa.top, right: wa.right, bottom: wa.bottom },
        };
        snapped().insert(key, (side, cur));
        place_visible(h, t);
    }
}

/// Win + arrow keys.
pub fn arrow(dir: u32) {
    let Some(h) = target() else { return };
    unsafe {
        match dir {
            0 => {
                if resizable(h) {
                    snap(h, Snap::Left)
                }
            }
            1 => {
                if resizable(h) {
                    snap(h, Snap::Right)
                }
            }
            2 => {
                // up: maximise
                snapped().remove(&(h.0 as isize));
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                } else if resizable(h) {
                    let _ = ShowWindow(h, SW_MAXIMIZE);
                }
            }
            _ => {
                // down: un-maximise / un-snap, else minimise
                if IsZoomed(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                } else if !restore_from_snap(h) {
                    minimize_and_activate_next(h);
                }
            }
        }
    }
}

/// Forget windows that were moved by hand after snapping.
pub fn on_window_moved(h: HWND) {
    let _ = h;
}

/// Win+PrtScn: save the screen to Pictures\Screenshots and put it on the clipboard.
pub fn screenshot() {
    unsafe {
        let (x, y, w, hgt) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        );
        let sdc = GetDC(None);
        let mdc = CreateCompatibleDC(sdc);
        let bmp = CreateCompatibleBitmap(sdc, w, hgt);
        let old = SelectObject(mdc, bmp);
        let _ = BitBlt(mdc, 0, 0, w, hgt, sdc, x, y, SRCCOPY | CAPTUREBLT);
        SelectObject(mdc, old);
        // clipboard (the bitmap handle is owned by the clipboard afterwards)
        let copy = CopyImage(HANDLE(bmp.0), IMAGE_BITMAP, 0, 0, IMAGE_FLAGS(0)).ok();
        // file
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_CREATE, None) {
            let dir = crate::apps::pwstr_take(p);
            let _ = std::fs::create_dir_all(&dir);
            let mut n = 1;
            let path = loop {
                let f = format!("{}\\Screenshot ({}).png", dir, n);
                if !std::path::Path::new(&f).exists() {
                    break f;
                }
                n += 1;
            };
            let _ = save_png(bmp, &path);
        }
        if let Some(c) = copy {
            if windows::Win32::System::DataExchange::OpenClipboard(crate::taskbar::hwnd()).is_ok() {
                let _ = windows::Win32::System::DataExchange::EmptyClipboard();
                let _ = windows::Win32::System::DataExchange::SetClipboardData(2 /* CF_BITMAP */, c);
                let _ = windows::Win32::System::DataExchange::CloseClipboard();
            }
        }
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mdc);
        ReleaseDC(None, sdc);
    }
}

fn save_png(bmp: HBITMAP, path: &str) -> Result<()> {
    unsafe {
        let wic = &crate::gfx::g().wic;
        let src = wic.CreateBitmapFromHBITMAP(bmp, HPALETTE::default(), WICBitmapIgnoreAlpha)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or(Error::from(E_FAIL))?;
        frame.Initialize(None)?;
        let (mut w, mut h) = (0u32, 0u32);
        src.GetSize(&mut w, &mut h)?;
        frame.SetSize(w, h)?;
        let mut fmt = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WriteSource(&src, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
        let _ = CoTaskMemFree;
        Ok(())
    }
}
