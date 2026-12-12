//! Desktop: wallpaper + icons from the user and public Desktop folders, with the
//! real shell context menu on items. Medium icons (48) in a 76×102 grid, like Windows 11.
#![allow(static_mut_refs)]

use crate::apps;
use crate::gfx::{col, Align, Canvas};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;

const CELL_W: f32 = 76.0;
const CELL_H: f32 = 102.0;
const ICON: f32 = 48.0;
const WM_DESKTOP_CHANGED: u32 = WM_APP + 10;
const RECYCLE: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

struct Item {
    name: String,
    path: String,
}

struct Dk {
    hwnd: HWND,
    canvas: Canvas,
    items: Vec<Item>,
    sel: Option<usize>,
    hover: Option<usize>,
    wallpaper: Option<IWICBitmap>,
    wall_serial: u32,
    menu2: Option<IContextMenu2>,
}

static mut DK: Option<Dk> = None;

fn dk() -> &'static mut Dk {
    unsafe { DK.as_mut().unwrap() }
}

pub fn hwnd() -> HWND {
    unsafe { DK.as_ref().map(|d| d.hwnd).unwrap_or_default() }
}

pub fn create() {
    unsafe {
        crate::register_class(w!("Progman"), Some(proc_), false);
        let h = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("Progman"),
            w!("Program Manager"),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            None,
            None,
            crate::hinstance(),
            None,
        )
        .unwrap_or_default();
        DK = Some(Dk {
            hwnd: h,
            canvas: Canvas::new(h),
            items: vec![],
            sel: None,
            hover: None,
            wallpaper: None,
            wall_serial: 0,
            menu2: None,
        });
        place();
        reload();
        watch();
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    }
}

pub fn place() {
    unsafe {
        let r = crate::screen_rect();
        let _ = SetWindowPos(dk().hwnd, HWND_BOTTOM, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
        dk().canvas.resize();
    }
    reload_wallpaper();
}

pub fn reload_wallpaper() {
    let d = dk();
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(d.hwnd, &mut rc);
        let mut buf = [0u16; 260];
        let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        let path = String::from_utf16_lossy(&buf[..n]);
        d.wallpaper = if path.is_empty() {
            None
        } else {
            crate::gfx::load_cover(&path, (rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32)
        };
        d.wall_serial += 1;
        d.canvas.forget_all();
        let _ = InvalidateRect(d.hwnd, None, false);
    }
}

fn hidden_recycle_bin() -> bool {
    crate::theme::reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel",
        "{645FF040-5081-101B-9F08-00AA002F954E}",
    )
    .unwrap_or(0)
        == 1
}

fn display_name(path: &str) -> String {
    unsafe {
        let mut fi = SHFILEINFOW::default();
        let r = SHGetFileInfoW(
            &HSTRING::from(path),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut fi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME,
        );
        if r != 0 {
            let n = fi.szDisplayName.iter().position(|&c| c == 0).unwrap_or(0);
            return String::from_utf16_lossy(&fi.szDisplayName[..n]);
        }
        std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    }
}

fn known_path(id: &GUID) -> Option<String> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(apps::pwstr_take) }
}

pub fn reload() {
    use std::os::windows::fs::MetadataExt;
    let d = dk();
    d.items.clear();
    if !hidden_recycle_bin() {
        d.items.push(Item { name: "Recycle Bin".into(), path: RECYCLE.into() });
    }
    let mut files: Vec<Item> = Vec::new();
    for dir in [known_path(&FOLDERID_Desktop), known_path(&FOLDERID_PublicDesktop)].into_iter().flatten() {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let attrs = e.metadata().map(|m| m.file_attributes()).unwrap_or(0);
                if attrs & 0x6 != 0 {
                    continue; // hidden / system
                }
                let p = e.path().to_string_lossy().to_string();
                files.push(Item { name: display_name(&p), path: p });
            }
        }
    }
    files.sort_by_key(|i| i.name.to_lowercase());
    d.items.extend(files);
    d.sel = None;
    d.hover = None;
    d.canvas.forget_all();
    unsafe {
        let _ = InvalidateRect(d.hwnd, None, false);
    }
}

fn watch() {
    unsafe {
        let mut entries = Vec::new();
        for id in [FOLDERID_Desktop, FOLDERID_PublicDesktop] {
            if let Ok(p) = SHGetKnownFolderIDList(&id, 0, None) {
                entries.push(SHChangeNotifyEntry { pidl: p, fRecursive: FALSE });
            }
        }
        let ev = SHCNE_CREATE.0 | SHCNE_DELETE.0 | SHCNE_RENAMEITEM.0 | SHCNE_MKDIR.0 | SHCNE_RMDIR.0 | SHCNE_RENAMEFOLDER.0
            | SHCNE_UPDATEDIR.0 | SHCNE_UPDATEITEM.0 | SHCNE_UPDATEIMAGE.0;
        SHChangeNotifyRegister(
            dk().hwnd,
            SHCNRF_ShellLevel | SHCNRF_InterruptLevel,
            ev as i32,
            WM_DESKTOP_CHANGED,
            entries.len() as i32,
            entries.as_ptr(),
        );
    }
}

fn rows_per_col() -> usize {
    let (_, h) = dk().canvas.size();
    (((h - crate::taskbar::H) / CELL_H).floor() as usize).max(1)
}

fn cell(i: usize) -> (f32, f32) {
    let r = rows_per_col();
    (2.0 + (i / r) as f32 * CELL_W, 2.0 + (i % r) as f32 * CELL_H)
}

fn hit(x: f32, y: f32) -> Option<usize> {
    let n = dk().items.len();
    (0..n).find(|&i| {
        let (cx, cy) = cell(i);
        x >= cx && x < cx + CELL_W && y >= cy && y < cy + CELL_H - 8.0
    })
}

fn paint() {
    let d = dk();
    if !d.canvas.begin() {
        return;
    }
    let (w, h) = d.canvas.size();
    let wall = d.wallpaper.clone();
    let serial = d.wall_serial;
    let (sel, hover) = (d.sel, d.hover);
    let items: Vec<(String, String)> = d.items.iter().map(|i| (i.name.clone(), i.path.clone())).collect();
    let c = &mut d.canvas;
    c.clear(col(0x1F4E8C, 1.0));
    if wall.is_some() {
        c.image(&format!("wall{}", serial), wall.as_ref(), 0.0, 0.0, w, h, 1.0);
    }
    let px = (ICON * c.scale).round() as u32;
    for (i, (name, path)) in items.iter().enumerate() {
        let (x, y) = cell(i);
        let selected = sel == Some(i);
        let lines = if selected { 5.0 } else { 2.0 };
        let label_h = 16.0 * lines;
        if selected || hover == Some(i) {
            let bh = (ICON + 10.0 + label_h).min(CELL_H - 6.0 + if selected { 48.0 } else { 0.0 });
            c.rrect(x + 1.0, y, CELL_W - 2.0, bh, 2.0, col(0xFFFFFF, if selected { 0.28 } else { 0.14 }));
            if selected {
                c.rrect_stroke(x + 1.0, y, CELL_W - 2.0, bh, 2.0, col(0xFFFFFF, 0.40), 1.0);
            }
        }
        let bmp = apps::a().icon(path, px);
        c.image(&format!("{}@{}", path, px), bmp.as_ref(), x + (CELL_W - ICON) / 2.0, y + 4.0, ICON, ICON, 1.0);
        let ty = y + ICON + 6.0;
        for (dx, dy, colr) in [(1.0, 1.0, col(0x000000, 0.75)), (0.0, 0.0, col(0xFFFFFF, 1.0))] {
            c.text_ex(name, x + 2.0 + dx, ty + dy, CELL_W - 4.0, label_h, "Segoe UI", 12.0, 400, colr, Align::Center, Align::Start, true);
        }
    }
    c.end();
}

// ------------------------------------------------------------------ context menus

fn item_menu(i: usize, pt: POINT) {
    let path = dk().items[i].path.clone();
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(path.as_str()), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
            return;
        }
        let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
        let folder: Result<IShellFolder> = SHBindToParent(pidl, Some(&mut child));
        if let Ok(folder) = folder {
            let cm: Result<IContextMenu> = folder.GetUIObjectOf(dk().hwnd, &[child as *const _], None);
            if let Ok(cm) = cm {
                if let Ok(m) = CreatePopupMenu() {
                    if cm.QueryContextMenu(m, 0, 1, 0x7FFF, CMF_NORMAL | CMF_CANRENAME).is_ok() {
                        dk().menu2 = cm.cast().ok();
                        let _ = SetForegroundWindow(dk().hwnd);
                        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, dk().hwnd, None).0;
                        dk().menu2 = None;
                        if cmd > 0 {
                            let info = CMINVOKECOMMANDINFO {
                                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                                hwnd: dk().hwnd,
                                lpVerb: PCSTR((cmd - 1) as usize as *const u8),
                                nShow: SW_SHOWNORMAL.0,
                                ..Default::default()
                            };
                            let _ = cm.InvokeCommand(&info);
                        }
                    }
                    let _ = DestroyMenu(m);
                }
            }
        }
        ILFree(Some(pidl));
    }
}

fn background_menu(pt: POINT) {
    let items = [
        (1, "Refresh"),
        (0, ""),
        (2, "New folder"),
        (0, ""),
        (3, "Open in Terminal"),
        (0, ""),
        (4, "Display settings"),
        (5, "Personalise"),
    ];
    match crate::popup_menu(dk().hwnd, &items, pt.x, pt.y, false) {
        1 => reload(),
        2 => {
            if let Some(dir) = known_path(&FOLDERID_Desktop) {
                let mut n = 1;
                loop {
                    let name = if n == 1 { "New folder".to_string() } else { format!("New folder ({})", n) };
                    let p = std::path::Path::new(&dir).join(&name);
                    if !p.exists() {
                        let _ = std::fs::create_dir(&p);
                        break;
                    }
                    n += 1;
                }
                reload();
            }
        }
        3 => {
            if let Some(dir) = known_path(&FOLDERID_Desktop) {
                crate::shell_exec("wt.exe", &format!("-d \"{}\"", dir));
            }
        }
        4 => crate::shell_exec("ms-settings:display", ""),
        5 => crate::shell_exec("ms-settings:personalization", ""),
        _ => {}
    }
}

fn open(i: usize) {
    if let Some(it) = dk().items.get(i) {
        apps::launch(&it.path.clone(), "open");
    }
}

unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(d) = DK.as_mut() else { return DefWindowProcW(h, msg, wp, lp) };
    if let Some(m2) = &d.menu2 {
        if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM) {
            let _ = m2.HandleMenuMsg(msg, wp, lp);
            return LRESULT(0);
        }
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
        WM_SIZE => {
            d.canvas.resize();
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGING => {
            let wp_ = &mut *(lp.0 as *mut WINDOWPOS);
            wp_.hwndInsertAfter = HWND_BOTTOM;
            wp_.flags &= !SWP_NOZORDER;
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = crate::mouse_dip(h, lp);
            let ht = hit(x, y);
            if ht != d.hover {
                d.hover = ht;
                crate::track_leave(h);
                let _ = InvalidateRect(h, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            d.hover = None;
            let _ = InvalidateRect(h, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            let (x, y) = crate::mouse_dip(h, lp);
            d.sel = hit(x, y);
            let _ = SetFocus(h);
            let _ = InvalidateRect(h, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = crate::mouse_dip(h, lp);
            if let Some(i) = hit(x, y) {
                open(i);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = crate::mouse_dip(h, lp);
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            match hit(x, y) {
                Some(i) => item_menu(i, p),
                None => background_menu(p),
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wp.0 as u16 == VK_RETURN.0 {
                if let Some(i) = d.sel {
                    open(i);
                }
            } else if wp.0 as u16 == VK_F5.0 {
                reload();
            }
            LRESULT(0)
        }
        WM_DESKTOP_CHANGED => {
            reload();
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
            if msg == WM_DISPLAYCHANGE {
                place();
            }
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
        WM_CLOSE => {
            // Alt+F4 on the desktop: the Shut Down dialog, like Explorer
            if let Ok(m) = windows::Win32::System::LibraryLoader::LoadLibraryW(w!("shell32.dll")) {
                if let Some(f) = windows::Win32::System::LibraryLoader::GetProcAddress(m, PCSTR(60 as *const u8)) {
                    let f: extern "system" fn(HWND) = std::mem::transmute(f);
                    f(h);
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
