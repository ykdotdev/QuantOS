//! QuantOS Files: a Windows 11 File Explorer replica that lives in the shell process, so a
//! window opens in a few milliseconds. Listing runs FindFirstFileEx on worker threads, icons
//! come from the system image list (shared with every app), and file operations go
//! through the shell itself (IFileOperation, IContextMenu, SHDoDragDrop), except copies of many files (copy.rs): the
//! Recycle Bin, undo, "Send to", 7-Zip menus and drag and drop all behave like Explorer's.
#![allow(static_mut_refs)]

use crate::fsx::{self, Entry, Loc};
use crate::gfx::{col, Align, Canvas};
use crate::menu::{self, Item, Place};
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: PCWSTR = w!("QuantOSFiles");
pub const COPYDATA_OPEN: usize = 0x51F1E;

const TAB_H: f32 = 40.0;
const ADDR_Y: f32 = 40.0;
const ADDR_H: f32 = 48.0;
const CMD_Y: f32 = 89.0;
const CMD_H: f32 = 46.0;
const TOP: f32 = 136.0;
const STATUS_H: f32 = 28.0;
const ROW_H: f32 = 32.0;
const HDR_H: f32 = 32.0;
const PANE_W: f32 = 300.0;
const GROUP_H: f32 = 44.0;

const TIMER_RELOAD: usize = 11;
const TIMER_SEARCH: usize = 12;
const TIMER_SEARCH_DEBOUNCE: usize = 13;

const E_ADDR: usize = 0;
const E_SEARCH: usize = 1;
const E_RENAME: usize = 2;

const C_NEW: u8 = 0;
const C_CUT: u8 = 1;
const C_COPY: u8 = 2;
const C_PASTE: u8 = 3;
const C_RENAME: u8 = 4;
const C_SHARE: u8 = 5;
const C_DELETE: u8 = 6;
const C_SORT: u8 = 7;
const C_VIEW: u8 = 8;
const C_MORE: u8 = 9;
const C_DETAILS: u8 = 10;

type C = D2D1_COLOR_F;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Details,
    Tiles,
    Large,
    Medium,
    Drives,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Col {
    Name,
    Date,
    Type,
    Size,
    Folder,
}

impl Col {
    fn label(self, home: bool) -> &'static str {
        match self {
            Col::Name => "Name",
            Col::Date => {
                if home {
                    "Date accessed"
                } else {
                    "Date modified"
                }
            }
            Col::Type => "Type",
            Col::Size => "Size",
            Col::Folder => {
                if home {
                    "File location"
                } else {
                    "Folder"
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    None,
    Caption,
    Min,
    Max,
    Close,
    Tab(usize),
    TabClose(usize),
    NewTab,
    Back,
    Fwd,
    Up,
    Refresh,
    Crumb(usize),
    CrumbMenu(usize),
    CrumbRoot,
    AddrBlank,
    Search,
    Cmd(u8),
    Nav(usize),
    NavExpand(usize),
    NavSplit,
    Header(Col),
    HeaderSplit(Col),
    Group(usize),
    Item(usize),
    Blank,
    Scroll,
    ViewBtn(u8),
    Pane,
}

struct Section {
    title: String,
    y: f32,
    view: View,
    start: usize,
    end: usize,
    collapsed: bool,
    hdr_y: Option<f32>,
}

pub struct Tab {
    loc: Loc,
    title: String,
    icon: i32,
    crumbs: Vec<(String, Loc)>,
    back: Vec<Loc>,
    fwd: Vec<Loc>,
    items: Vec<Entry>,
    order: Vec<usize>,
    sel: Vec<bool>,
    focus: Option<usize>,
    anchor: Option<usize>,
    scroll: f32,
    gen: u64,
    loading: bool,
    keep: bool,
    search: Option<fsx::Search>,
    view: View,
    sort: (Col, bool),
    rects: Vec<[f32; 4]>,
    sections: Vec<Section>,
    content_h: f32,
    grid_cols: usize,
    collapsed: Vec<String>,
    select_after: Option<String>,
    rename_after: Option<String>,
    /// why the location couldn't be listed
    error: Option<String>,
}

impl Tab {
    fn new(loc: Loc) -> Tab {
        Tab {
            title: String::new(),
            icon: -1,
            crumbs: vec![],
            loc,
            back: vec![],
            fwd: vec![],
            items: vec![],
            order: vec![],
            sel: vec![],
            focus: None,
            anchor: None,
            scroll: 0.0,
            gen: 0,
            loading: false,
            keep: false,
            search: None,
            view: View::Details,
            sort: (Col::Name, true),
            rects: vec![],
            sections: vec![],
            content_h: 0.0,
            grid_cols: 1,
            collapsed: vec![],
            select_after: None,
            rename_after: None,
            error: None,
        }
    }

    fn selected(&self) -> Vec<String> {
        self.order.iter().filter(|&&i| self.is_sel(i)).map(|&i| self.items[i].path.clone()).collect()
    }

    /// Index into `items` (and `sel`) of the entry at a position on screen. None when the position is
    /// stale: the folder can change between drawing a row and clicking it, or while a menu is open.
    fn at(&self, pos: usize) -> Option<usize> {
        self.order.get(pos).copied().filter(|&i| i < self.items.len() && i < self.sel.len())
    }

    fn is_sel(&self, i: usize) -> bool {
        i < self.items.len() && self.sel.get(i).copied().unwrap_or(false)
    }

    /// The focused position, if it's still there and selected.
    fn focus_sel(&self) -> Option<usize> {
        self.focus.filter(|&p| self.at(p).map_or(false, |i| self.sel[i]))
    }

    fn sel_count(&self) -> usize {
        self.sel.iter().filter(|&&s| s).count()
    }

    fn clear_sel(&mut self) {
        self.sel.iter_mut().for_each(|s| *s = false);
    }

    fn is_fs(&self) -> bool {
        matches!(self.loc, Loc::Dir(_) | Loc::Search(..)) || (matches!(self.loc, Loc::Home) && true)
    }

    fn dir(&self) -> Option<String> {
        self.loc.dir().map(|s| s.to_string())
    }
}

struct NavItem {
    label: String,
    loc: Option<Loc>,
    icon: i32,
    depth: u8,
    expandable: bool,
    pinned: bool,
}

pub struct Win {
    hwnd: HWND,
    canvas: Option<Canvas>,
    tabs: Vec<Tab>,
    cur: usize,
    nav: Vec<NavItem>,
    nav_scroll: f32,
    nav_w: f32,
    pc_expanded: bool,
    hover: Hit,
    press: Hit,
    edits: [HWND; 3],
    edit_font: HFONT,
    edit_brush: HBRUSH,
    edit_visible: [bool; 3],
    search_text: String,
    rename_target: Option<String>,
    band: Option<[f32; 4]>,
    band_base: Vec<bool>,
    col_drag: Option<(Col, f32, f32)>,
    scroll_drag: Option<(f32, f32)>,
    nav_drag: Option<(f32, f32)>,
    cm2: Option<IContextMenu2>,
    gen: u64,
    col_w: HashMap<Col, f32>,
    show_hidden: bool,
    show_ext: bool,
    details_pane: bool,
    thumbs: HashMap<String, Option<IWICBitmap>>,
    cache: Vec<(String, Vec<Entry>)>,
    watch_id: u32,
    /// when the folder started changing, while a refresh is waiting
    changed: Option<std::time::Instant>,
    typeahead: (String, u32),
    crumb_hits: Vec<(f32, f32, Hit)>,
    focused: bool,
    drop: Option<IDropTarget>,
    nc_track: bool,
    dims: (f32, f32),
}

static mut WINS: Vec<Box<Win>> = Vec::new();
const WM_LOOK: u32 = WM_APP + 44;
/// Closed windows whose state may still be in use: menus, drags and file dialogs run their own message
/// loop inside a handler, and the window can close meanwhile. Freed when its own last handler returns.
static mut CLOSED: Vec<Box<Win>> = Vec::new();
/// Windows whose handlers are running now, outermost first.
static mut RUNNING: Vec<isize> = Vec::new();
/// What the nested message loops are waiting for (only for the log).
static mut WAITS: Vec<&'static str> = Vec::new();

/// Run something that has its own message loop.
pub fn waiting<T>(what: &'static str, f: impl FnOnce() -> T) -> T {
    unsafe {
        WAITS.push(what);
        let r = f();
        WAITS.pop();
        r
    }
}
static mut STANDALONE: bool = false;

pub fn count() -> usize {
    unsafe { WINS.len() }
}

pub fn is_files_window(h: HWND) -> bool {
    unsafe { WINS.iter().any(|w| w.hwnd == h) }
}

fn win(h: HWND) -> Option<&'static mut Win> {
    unsafe {
        let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Win;
        if p.is_null() {
            None
        } else {
            Some(&mut *p)
        }
    }
}

// ------------------------------------------------------------------ palette

struct Pal {
    strip: C,
    row: C,
    body: C,
    line: C,
    crumb: C,
    input: C,
    sel: C,
    sel_hot: C,
    hot: C,
    sel_dim: C,
    group: C,
    btn_hot: C,
    btn_down: C,
    text: C,
    text2: C,
    text3: C,
    dis: C,
    accent: C,
    dark: bool,
}

fn pal() -> Pal {
    let th = crate::theme();
    if th.hc.is_some() {
        let mix = |a: f32| th.hc_mix(a).unwrap_or(col(0, 1.0));
        Pal {
            strip: mix(0.0),
            row: mix(0.0),
            body: mix(0.0),
            line: mix(1.0),
            crumb: mix(0.0),
            input: mix(0.0),
            sel: mix(0.35),
            sel_hot: mix(0.42),
            hot: mix(0.2),
            sel_dim: mix(0.25),
            group: mix(1.0),
            btn_hot: mix(0.35),
            btn_down: mix(0.25),
            text: mix(1.0),
            text2: mix(1.0),
            text3: mix(1.0),
            dis: mix(0.6),
            accent: th.accent(),
            dark: th.dark,
        }
    } else if th.dark {
        Pal {
            strip: col(0x202020, 1.0),
            row: col(0x2B2B2B, 1.0),
            body: col(0x191919, 1.0),
            line: col(0x3A3A3A, 1.0),
            crumb: col(0x373737, 1.0),
            input: col(0x1F1F1F, 1.0),
            sel: col(0x4D4D4D, 1.0),
            sel_hot: col(0x5A5A5A, 1.0),
            hot: col(0x2D2D2D, 1.0),
            sel_dim: col(0x3A3A3A, 1.0),
            group: col(0x99D9FF, 1.0),
            btn_hot: col(0xFFFFFF, 0.0605),
            btn_down: col(0xFFFFFF, 0.0419),
            text: col(0xFFFFFF, 1.0),
            text2: col(0xFFFFFF, 0.786),
            text3: col(0xFFFFFF, 0.72),
            dis: col(0xFFFFFF, 0.3628),
            accent: th.accent(),
            dark: true,
        }
    } else {
        Pal {
            strip: col(0xE8E8E8, 1.0),
            row: col(0xF8F8F8, 1.0),
            body: col(0xFFFFFF, 1.0),
            line: col(0xE5E5E5, 1.0),
            crumb: col(0xFDFDFD, 1.0),
            input: col(0xFFFFFF, 1.0),
            sel: col(0xCCE8FF, 1.0),
            sel_hot: col(0xB9DFFF, 1.0),
            hot: col(0xE5F3FF, 1.0),
            sel_dim: col(0xD9D9D9, 1.0),
            group: col(0x1E3287, 1.0),
            btn_hot: col(0x000000, 0.0373),
            btn_down: col(0x000000, 0.0241),
            text: col(0x1A1A1A, 1.0),
            text2: col(0x5D5D5D, 1.0),
            text3: col(0x5F5F5F, 1.0),
            dis: col(0x000000, 0.3614),
            accent: th.accent(),
            dark: false,
        }
    }
}

// ------------------------------------------------------------------ opening

/// Parse Explorer-style command lines: `path`, `/select,path`, `/e,path`, `/root,path`, `shell:...`.
pub fn parse_args(args: &[String]) -> Option<(Loc, Option<String>)> {
    let joined = args.join(" ");
    let mut s = joined.trim().to_string();
    if s.is_empty() {
        return Some((Loc::Home, None));
    }
    let mut select = None;
    loop {
        let low = s.to_lowercase();
        if let Some(rest) = low.strip_prefix("/select,").map(|r| s[s.len() - r.len()..].to_string()) {
            select = Some(rest.trim().trim_matches('"').to_string());
            s = String::new();
            break;
        }
        let mut stripped = false;
        for p in ["/e,", "/n,", "/root,", "/separate,", "/e", "/n"] {
            if low.starts_with(p) {
                s = s[p.len()..].trim().to_string();
                stripped = true;
                break;
            }
        }
        if !stripped {
            break;
        }
    }
    if let Some(sel) = select {
        let parent = std::path::Path::new(&sel).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        return Some((Loc::from_arg(&parent), Some(sel)));
    }
    let t = s.trim().trim_matches('"');
    if t.to_lowercase().starts_with("shell:appsfolder\\microsoft.windows.explorer") {
        return Some((Loc::Home, None));
    }
    if !fsx::is_remote(t) && std::path::Path::new(t).is_file() && !t.to_lowercase().ends_with(".zip") {
        if let Some(parent) = std::path::Path::new(t).parent() {
            return Some((Loc::from_arg(&parent.to_string_lossy()), Some(t.to_string())));
        }
    }
    Some((Loc::from_arg(t), None))
}

/// Folders (and Explorer itself) open here; returns false for anything else.
pub fn try_open(parsing: &str) -> bool {
    let t = parsing.trim().trim_matches('"');
    let low = t.to_lowercase();
    if low == "explorer.exe" || low == "explorer" || low.starts_with("shell:appsfolder\\microsoft.windows.explorer") {
        open(Loc::Home, None);
        return true;
    }
    if std::path::Path::new(t).is_dir() {
        open(Loc::from_arg(t), None);
        return true;
    }
    if low.ends_with(".zip") && std::path::Path::new(t).is_file() {
        open(Loc::Shell(t.to_string()), None);
        return true;
    }
    if (t.starts_with("::") || low.starts_with("shell:")) && is_shell_folder(t) {
        open(Loc::from_arg(t), None);
        return true;
    }
    false
}

fn is_shell_folder(parsing: &str) -> bool {
    // Control Panel and Settings-like folders stay with Windows
    let low = parsing.to_lowercase();
    if low.contains("26ee0668-a00a-44d7-9371-beb064c98683") || low.contains("21ec2020-3aea-1069-a2dd-08002b30309d") {
        return false;
    }
    unsafe {
        fsx::item(parsing)
            .and_then(|i| i.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).ok())
            .map(|a| a.0 & SFGAO_FOLDER.0 != 0 && a.0 & SFGAO_STREAM.0 == 0)
            .unwrap_or(false)
    }
}

/// Open a window on `loc` (selecting `select` when it shows up).
pub fn open(loc: Loc, select: Option<String>) {
    unsafe {
        static mut REG: bool = false;
        if !REG {
            REG = true;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(proc_),
                hInstance: crate::hinstance(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&wc);
        }
        // cascade from the last window, or centre on the monitor under the cursor
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (0u32, 0u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let s = if dx == 0 { 1.0 } else { dx as f32 / 96.0 };
        let wa = mi.rcWork;
        // leave room on small screens so new windows can cascade instead of stacking
        let (aw, ah) = (wa.right - wa.left, wa.bottom - wa.top);
        let (ww, wh) = (((1100.0 * s) as i32).min(aw * 86 / 100), ((680.0 * s) as i32).min(ah * 86 / 100));
        let (mut x, mut y) = (wa.left + (wa.right - wa.left - ww) / 2, wa.top + (wa.bottom - wa.top - wh) / 2);
        if let Some(last) = WINS.last() {
            let mut r = RECT::default();
            if GetWindowRect(last.hwnd, &mut r).is_ok() && !IsIconic(last.hwnd).as_bool() && !IsZoomed(last.hwnd).as_bool() {
                x = r.left + (26.0 * s) as i32;
                y = r.top + (26.0 * s) as i32;
                if x + ww > wa.right || y + wh > wa.bottom {
                    x = wa.left + 20;
                    y = wa.top + 20;
                }
            }
        }
        let Ok(h) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("File Explorer"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            x,
            y,
            ww,
            wh,
            None,
            None,
            crate::hinstance(),
            None,
        ) else {
            return;
        };
        let (hidden, ext) = explorer_prefs();
        let mut col_w = HashMap::new();
        col_w.insert(Col::Name, 280.0);
        col_w.insert(Col::Date, 160.0);
        col_w.insert(Col::Type, 140.0);
        col_w.insert(Col::Size, 100.0);
        col_w.insert(Col::Folder, 260.0);
        let mut w = Box::new(Win {
            hwnd: h,
            canvas: Some(Canvas::new(h)),
            tabs: vec![Tab::new(loc.clone())],
            cur: 0,
            nav: vec![],
            nav_scroll: 0.0,
            nav_w: 200.0,
            pc_expanded: false,
            hover: Hit::None,
            press: Hit::None,
            edits: [HWND::default(); 3],
            edit_font: HFONT::default(),
            edit_brush: HBRUSH::default(),
            edit_visible: [false; 3],
            search_text: String::new(),
            rename_target: None,
            band: None,
            band_base: vec![],
            col_drag: None,
            scroll_drag: None,
            nav_drag: None,
            cm2: None,
            gen: 0,
            col_w,
            show_hidden: hidden,
            show_ext: ext,
            details_pane: false,
            thumbs: HashMap::new(),
            cache: vec![],
            watch_id: 0,
            changed: None,
            typeahead: (String::new(), 0),
            crumb_hits: vec![],
            focused: true,
            drop: None,
            nc_track: false,
            dims: (800.0, 600.0),
        });
        let p: *mut Win = &mut *w;
        SetWindowLongPtrW(h, GWLP_USERDATA, p as isize);
        WINS.push(w);
        let w = &mut *p;
        set_identity(h);
        // remove the caption but keep the frame (and Windows 11's snap, shadow and rounding)
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        create_edits(w);
        build_nav(w);
        w.cur = 0;
        navigate(w, loc, false);
        w.tabs[0].select_after = select;
        let ole: IDropTarget = fsx::DropTarget::create(h, drop_resolve);
        let _ = RegisterDragDrop(h, &ole);
        w.drop = Some(ole);
        let _ = ShowWindow(h, SW_SHOWNORMAL);
        crate::sys::activate(h);
        let _ = SetFocus(h);
    }
}

pub fn open_select(path: &str) {
    let parent = std::path::Path::new(path).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    open(Loc::from_arg(&parent), Some(path.to_string()));
}

/// `quantos.exe --open ...` from another process lands here.
pub fn on_copydata(lp: LPARAM) -> Option<LRESULT> {
    unsafe {
        let cds = &*(lp.0 as *const COPYDATASTRUCT);
        if cds.dwData != COPYDATA_OPEN {
            return None;
        }
        let n = cds.cbData as usize / 2;
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(cds.lpData as *const u16, n));
        let args: Vec<String> = s.split('\u{1}').map(|x| x.to_string()).collect();
        if let Some((loc, sel)) = parse_args(&args) {
            // post so the sender's SendMessage returns at once
            let b = Box::into_raw(Box::new((loc, sel)));
            let target = if STANDALONE { HOST } else { crate::taskbar::hwnd() };
            let _ = PostMessageW(target, crate::WM_OPEN_FILES, WPARAM(0), LPARAM(b as isize));
        }
        Some(LRESULT(1))
    }
}

pub fn on_open_message(lp: LPARAM) {
    unsafe {
        let b = Box::from_raw(lp.0 as *mut (Loc, Option<String>));
        open(b.0, b.1);
    }
}

/// Standalone mode (no QuantOS running): own message loop until the last window closes.
static mut HOST: HWND = HWND(std::ptr::null_mut());
/// Resident mode (Explorer is the shell): no windows needed, owns Win+E, stays running.
static mut RESIDENT: bool = false;
const HOST_CLASS: PCWSTR = w!("QuantOSFilesHost");

/// The hidden window of a file manager already running on its own (Explorer is the shell), if any.
pub fn running_host() -> Option<HWND> {
    unsafe { FindWindowExW(HWND_MESSAGE, None, HOST_CLASS, None).ok().filter(|h| !h.is_invalid()) }
}

unsafe extern "system" fn host_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => on_copydata(lp).unwrap_or(LRESULT(0)),
        crate::WM_OPEN_FILES => {
            on_open_message(lp);
            LRESULT(0)
        }
        WM_HOTKEY => {
            open(Loc::Home, None);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

pub fn run_standalone(loc: Option<Loc>, sel: Option<String>) {
    unsafe {
        crate::theme::FILES.store(true, std::sync::atomic::Ordering::Relaxed);
        crate::theme::reload_text();
        crate::reload_theme();
        STANDALONE = true;
        // later "--open" calls find this message-only window and hand their folder over to it,
        // so every folder opens in this one process
        let wc = WNDCLASSW { lpfnWndProc: Some(host_proc), hInstance: crate::hinstance(), lpszClassName: HOST_CLASS, ..Default::default() };
        RegisterClassW(&wc);
        HOST = CreateWindowExW(WINDOW_EX_STYLE(0), HOST_CLASS, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, crate::hinstance(), None).unwrap_or_default();
        if let Some(loc) = loc {
            open(loc, sel);
        } else {
            // resident: Win+E opens a window (Explorer gives the key up via DisabledHotkeys)
            RESIDENT = true;
            if RegisterHotKey(HOST, 1, MOD_WIN | MOD_NOREPEAT, 'E' as u32).is_err() {
                crate::log("files: Win+E is taken (Explorer still holds it?)");
            }
            crate::trim_memory();
        }
        let mut m = MSG::default();
        loop {
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            // the last window closed, but a copy may still be running: stay (and stay reachable for
            // new "--open" calls) until it is done
            while crate::copy::active() && WINS.is_empty() {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if WINS.is_empty() {
                break;
            }
        }
    }
}

fn explorer_prefs() -> (bool, bool) {
    let adv = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
    let hidden = crate::theme::reg_dword(adv, "Hidden").map(|v| v == 1).unwrap_or(false);
    let ext = crate::theme::reg_dword(adv, "HideFileExt").map(|v| v == 0).unwrap_or(false);
    (hidden, ext)
}

fn set_identity(h: HWND) {
    unsafe {
        if let Ok(store) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(h) {
            use windows::Win32::Storage::EnhancedStorage::*;
            if STANDALONE {
                // Explorer is the shell: own taskbar identity, so this button can be pinned in place of
                // File Explorer's and relaunches the file manager instead of explorer.exe
                let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let _ = store.SetValue(&PKEY_AppUserModel_RelaunchCommand, &PROPVARIANT::from(format!("\"{}\" --open", exe).as_str()));
                let _ = store.SetValue(&PKEY_AppUserModel_RelaunchDisplayNameResource, &PROPVARIANT::from("File Explorer"));
                let _ = store.SetValue(&PKEY_AppUserModel_RelaunchIconResource, &PROPVARIANT::from(r"C:\Windows\explorer.exe,0"));
                let _ = store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from("QuantOS.Files"));
            } else {
                let _ = store.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from("Microsoft.Windows.Explorer"));
            }
            let _ = store.Commit();
        }
        // one pair for every window: WM_SETICON doesn't take ownership, so a pair per window leaks
        static mut ICONS: Option<(HICON, HICON)> = None;
        if ICONS.is_none() {
            let mut large = HICON::default();
            let mut small = HICON::default();
            if ExtractIconExW(w!("C:\\Windows\\explorer.exe"), 0, Some(&mut large), Some(&mut small), 1) > 0 {
                ICONS = Some((large, small));
            }
        }
        if let Some((large, small)) = ICONS {
            SendMessageW(h, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(large.0 as isize));
            SendMessageW(h, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(small.0 as isize));
        }
    }
}

// ------------------------------------------------------------------ navigation pane

fn icon_of(parsing: &str) -> i32 {
    if fsx::is_remote(parsing) {
        return folder_icon();
    }
    unsafe {
        let Some(p) = fsx::pidl(parsing) else { return -1 };
        let mut fi = SHFILEINFOW::default();
        let r = SHGetFileInfoW(
            PCWSTR(p.0 as *const u16),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut fi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        );
        if r == 0 {
            -1
        } else {
            fi.iIcon
        }
    }
}

/// The plain folder icon, without touching the disk.
fn folder_icon() -> i32 {
    unsafe {
        let mut fi = SHFILEINFOW::default();
        let r = SHGetFileInfoW(
            w!("folder"),
            windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY,
            Some(&mut fi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_USEFILEATTRIBUTES | SHGFI_SYSICONINDEX,
        );
        if r == 0 {
            -1
        } else {
            fi.iIcon
        }
    }
}

fn build_nav(w: &mut Win) {
    let mut v = vec![
        NavItem { label: "Home".into(), loc: Some(Loc::Home), icon: icon_of(fsx::HOME), depth: 0, expandable: false, pinned: false },
        NavItem { label: "Gallery".into(), loc: Some(Loc::Shell(fsx::GALLERY.into())), icon: icon_of(fsx::GALLERY), depth: 0, expandable: false, pinned: false },
        NavItem { label: String::new(), loc: None, icon: -1, depth: 0, expandable: false, pinned: false },
    ];
    for p in fsx::quick_access() {
        let label = std::path::Path::new(&p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or(p.clone());
        v.push(NavItem { label, icon: icon_of(&p), loc: Some(Loc::Dir(p)), depth: 0, expandable: false, pinned: true });
    }
    v.push(NavItem { label: String::new(), loc: None, icon: -1, depth: 0, expandable: false, pinned: false });
    v.push(NavItem { label: "This PC".into(), loc: Some(Loc::ThisPc), icon: icon_of(fsx::THIS_PC), depth: 0, expandable: true, pinned: false });
    if w.pc_expanded {
        for d in fsx::list_drives() {
            v.push(NavItem { label: d.name.clone(), icon: icon_of(&d.path), loc: Some(Loc::Dir(d.path)), depth: 1, expandable: false, pinned: false });
        }
    }
    v.push(NavItem { label: "Network".into(), loc: Some(Loc::Shell(fsx::NETWORK.into())), icon: icon_of(fsx::NETWORK), depth: 0, expandable: false, pinned: false });
    w.nav = v;
}

// ------------------------------------------------------------------ edit boxes

fn create_edits(w: &mut Win) {
    unsafe {
        for i in 0..3 {
            let style = WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32) | if i == E_RENAME { WS_BORDER } else { WINDOW_STYLE(0) };
            let e = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), w!(""), style, 0, 0, 10, 10, w.hwnd, HMENU((100 + i) as _), crate::hinstance(), None)
                .unwrap_or_default();
            let _ = SetWindowSubclass(e, Some(edit_proc), i, w.hwnd.0 as usize);
            w.edits[i] = e;
        }
        let cue: Vec<u16> = "Search".encode_utf16().chain(std::iter::once(0)).collect();
        SendMessageW(w.edits[E_SEARCH], 0x1501 /* EM_SETCUEBANNER */, WPARAM(1), LPARAM(cue.as_ptr() as isize));
        apply_edit_font(w);
    }
}

fn apply_edit_font(w: &mut Win) {
    unsafe {
        let s = crate::dpi_scale(w.hwnd);
        if !w.edit_font.is_invalid() {
            let _ = DeleteObject(w.edit_font);
        }
        w.edit_font = CreateFontW(-(14.0 * s).round() as i32, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Segoe UI Variable Text"));
        for e in w.edits {
            SendMessageW(e, WM_SETFONT, WPARAM(w.edit_font.0 as usize), LPARAM(1));
        }
        let p = pal();
        if !w.edit_brush.is_invalid() {
            let _ = DeleteObject(w.edit_brush);
        }
        w.edit_brush = CreateSolidBrush(colorref(p.input));
    }
}

/// Outline of the address and search boxes.
fn field_edge(p: &Pal) -> C {
    crate::theme().hc_mix(1.0).unwrap_or(if p.dark { col(0xFFFFFF, 0.07) } else { col(0x000000, 0.06) })
}

/// Windows' colours, contrast theme or text size may have changed: redraw every window if so.
fn check_look() {
    let old = crate::theme();
    crate::reload_theme();
    let text = crate::theme::reload_text();
    if text || crate::theme() != old {
        unsafe {
            for w in WINS.iter() {
                let _ = PostMessageW(w.hwnd, WM_LOOK, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn colorref(c: C) -> COLORREF {
    let r = (c.r * 255.0) as u32;
    let g = (c.g * 255.0) as u32;
    let b = (c.b * 255.0) as u32;
    COLORREF(r | (g << 8) | (b << 16))
}

fn edit_text(e: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(e);
        let mut buf = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(e, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

fn show_edit(w: &mut Win, which: usize, text: &str, sel: Option<(usize, usize)>) {
    unsafe {
        let e = w.edits[which];
        let _ = SetWindowTextW(e, &HSTRING::from(text));
        w.edit_visible[which] = true;
        place_edits(w);
        let _ = ShowWindow(e, SW_SHOW);
        let _ = SetFocus(e);
        let (a, b) = sel.map(|(a, b)| (a as isize, b as isize)).unwrap_or((0, -1));
        SendMessageW(e, 0x00B1 /* EM_SETSEL */, WPARAM(a as usize), LPARAM(b));
        crate::invalidate(w.hwnd);
    }
}

fn hide_edit(w: &mut Win, which: usize) {
    if !w.edit_visible[which] {
        return;
    }
    w.edit_visible[which] = false;
    unsafe {
        let had = GetFocus() == w.edits[which];
        let _ = ShowWindow(w.edits[which], SW_HIDE);
        if had {
            let _ = SetFocus(w.hwnd);
        }
    }
    crate::invalidate(w.hwnd);
}

fn search_rect(w: &Win) -> [f32; 4] {
    let (cw, _) = size(w);
    let sw = (cw * 0.2).clamp(100.0, 360.0);
    [cw - 11.0 - sw, ADDR_Y + 8.0, sw, 32.0]
}

fn addr_rect(w: &Win) -> [f32; 4] {
    let s = search_rect(w);
    [201.0, ADDR_Y + 8.0, (s[0] - 10.0 - 201.0).max(40.0), 32.0]
}

fn place_edits(w: &mut Win) {
    unsafe {
        let s = crate::dpi_scale(w.hwnd);
        let px = |v: f32| (v * s).round() as i32;
        let eh = 20.0;
        if w.edit_visible[E_ADDR] {
            let r = addr_rect(w);
            let _ = MoveWindow(w.edits[E_ADDR], px(r[0] + 12.0), px(r[1] + (r[3] - eh) / 2.0), px(r[2] - 24.0), px(eh), true);
        }
        if w.edit_visible[E_SEARCH] {
            let r = search_rect(w);
            let _ = MoveWindow(w.edits[E_SEARCH], px(r[0] + 12.0), px(r[1] + (r[3] - eh) / 2.0), px(r[2] - 44.0), px(eh), true);
        }
        if w.edit_visible[E_RENAME] {
            if let Some(r) = rename_rect(w) {
                let _ = MoveWindow(w.edits[E_RENAME], px(r[0]), px(r[1]), px(r[2]), px(r[3]), true);
            }
        }
    }
}

fn rename_rect(w: &Win) -> Option<[f32; 4]> {
    let t = &w.tabs[w.cur];
    let target = w.rename_target.as_ref()?;
    let pos = t.order.iter().position(|&i| &t.items[i].path == target)?;
    let r = item_rect_client(w, pos)?;
    let view = section_view(t, pos);
    Some(match view {
        View::Details => [r[0] + 36.0, r[1] + 5.0, (w.col_w[&Col::Name] - 36.0).max(80.0), r[3] - 10.0],
        View::Tiles | View::Drives => [r[0] + 64.0, r[1] + 8.0, r[2] - 70.0, 22.0],
        _ => [r[0] + 2.0, r[1] + r[3] - 38.0, r[2] - 4.0, 22.0],
    })
}

unsafe extern "system" fn edit_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, data: usize) -> LRESULT {
    let parent = HWND(data as _);
    match msg {
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            if vk == VK_RETURN || vk == VK_ESCAPE {
                if let Some(w) = win(parent) {
                    edit_done(w, id, vk == VK_RETURN);
                }
                return LRESULT(0);
            }
            if vk == VK_A && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                SendMessageW(h, 0x00B1, WPARAM(0), LPARAM(-1));
                return LRESULT(0);
            }
            if vk == VK_DOWN && id == E_SEARCH {
                if let Some(w) = win(parent) {
                    let _ = SetFocus(w.hwnd);
                    move_focus(w, 1, false);
                }
                return LRESULT(0);
            }
        }
        WM_CHAR if wp.0 == 13 || wp.0 == 27 || wp.0 == 127 => return LRESULT(0),
        WM_KILLFOCUS => {
            let r = DefSubclassProc(h, msg, wp, lp);
            if let Some(w) = win(parent) {
                match id {
                    E_ADDR => hide_edit(w, E_ADDR),
                    E_RENAME => edit_done(w, E_RENAME, true),
                    _ => {
                        if edit_text(h).is_empty() {
                            hide_edit(w, E_SEARCH);
                        }
                        crate::invalidate(w.hwnd);
                    }
                }
            }
            return r;
        }
        WM_SETFOCUS => {
            let r = DefSubclassProc(h, msg, wp, lp);
            if let Some(w) = win(parent) {
                crate::invalidate(w.hwnd);
            }
            return r;
        }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

fn edit_done(w: &mut Win, id: usize, commit: bool) {
    let text = edit_text(w.edits[id]);
    match id {
        E_ADDR => {
            hide_edit(w, E_ADDR);
            if commit {
                go_address(w, &text);
            }
        }
        E_SEARCH => {
            unsafe {
                let _ = KillTimer(w.hwnd, TIMER_SEARCH_DEBOUNCE);
            }
            if commit {
                start_search(w, &text);
            } else {
                unsafe {
                    let _ = SetWindowTextW(w.edits[E_SEARCH], w!(""));
                }
                hide_edit(w, E_SEARCH);
                if let Loc::Search(base, _) = w.tabs[w.cur].loc.clone() {
                    navigate(w, *base, false);
                }
            }
        }
        _ => {
            let Some(target) = w.rename_target.take() else {
                hide_edit(w, E_RENAME);
                return;
            };
            hide_edit(w, E_RENAME);
            let old = std::path::Path::new(&target).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let new = text.trim().to_string();
            if commit && !new.is_empty() && new != old {
                let parent = std::path::Path::new(&target).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let final_name = if !w.show_ext && !old.contains('.') == false && !new.contains('.') && false { new.clone() } else { new.clone() };
                if fsx::rename(w.hwnd, &target, &final_name) {
                    let t = &mut w.tabs[w.cur];
                    t.select_after = Some(format!("{}\\{}", parent.trim_end_matches('\\'), final_name));
                    reload(w);
                }
            }
        }
    }
}

fn go_address(w: &mut Win, text: &str) {
    let t = text.trim().trim_matches('"');
    if t.is_empty() {
        return;
    }
    let expanded = expand(t);
    let low = expanded.to_lowercase();
    if low == "this pc" {
        navigate(w, Loc::ThisPc, true);
        return;
    }
    if low == "home" || low == "quick access" {
        navigate(w, Loc::Home, true);
        return;
    }
    let p = std::path::Path::new(&expanded);
    if p.is_dir() {
        navigate(w, Loc::from_arg(&expanded), true);
        return;
    }
    if (expanded.starts_with("::") || low.starts_with("shell:")) && is_shell_folder(&expanded) {
        navigate(w, Loc::from_arg(&expanded), true);
        return;
    }
    // a relative folder name inside the current one
    if let Some(d) = w.tabs[w.cur].dir() {
        let rel = format!("{}\\{}", d.trim_end_matches('\\'), expanded);
        if std::path::Path::new(&rel).is_dir() {
            navigate(w, Loc::Dir(rel), true);
            return;
        }
    }
    // anything else runs, like Explorer's address bar (cmd, URLs, programs)
    if let Some(d) = w.tabs[w.cur].dir() {
        if low == "cmd" || low == "powershell" || low == "pwsh" || low == "wt" {
            crate::shell_exec(&expanded, if low == "wt" { "" } else { "" });
            let _ = d;
            return;
        }
    }
    fsx::open_item(w.hwnd, &expanded, None);
}

fn expand(s: &str) -> String {
    unsafe {
        let src = HSTRING::from(s);
        let mut buf = vec![0u16; 2048];
        let n = windows::Win32::System::Environment::ExpandEnvironmentStringsW(&src, Some(&mut buf));
        if n == 0 || n as usize > buf.len() {
            return s.to_string();
        }
        String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
    }
}

// ------------------------------------------------------------------ navigation

fn crumbs_for(loc: &Loc) -> Vec<(String, Loc)> {
    match loc {
        Loc::Home => vec![("Home".into(), Loc::Home)],
        Loc::ThisPc => vec![("This PC".into(), Loc::ThisPc)],
        Loc::Dir(p) => {
            let mut v = vec![("This PC".to_string(), Loc::ThisPc)];
            let mut acc = String::new();
            for (i, part) in p.split('\\').filter(|s| !s.is_empty()).enumerate() {
                if i == 0 && p.starts_with("\\\\") {
                    acc = format!("\\\\{}", part);
                    v.push((part.to_string(), Loc::Shell(acc.clone())));
                } else if i == 0 {
                    acc = format!("{}\\", part);
                    let name = if fsx::is_remote(&acc) { acc.trim_end_matches('\\').to_string() } else { fsx::display_name(&acc) };
                    v.push((name, Loc::Dir(acc.clone())));
                } else {
                    if !acc.ends_with('\\') {
                        acc.push('\\');
                    }
                    acc.push_str(part);
                    v.push((part.to_string(), Loc::Dir(acc.clone())));
                }
            }
            v
        }
        Loc::Shell(p) if fsx::is_remote(p) => vec![(p.clone(), loc.clone())],
        Loc::Shell(p) => vec![(fsx::display_name(p), loc.clone())],
        Loc::Search(base, q) => {
            let mut v = crumbs_for(base);
            v.push((format!("Search Results in {}", base.title()), Loc::Search(base.clone(), q.clone())));
            v
        }
    }
}

fn navigate(w: &mut Win, loc: Loc, push: bool) {
    let h = w.hwnd;
    w.gen += 1;
    let gen = w.gen;
    if w.edit_visible[E_RENAME] {
        w.rename_target = None;
        hide_edit(w, E_RENAME);
    }
    let hidden = w.show_hidden;
    let cached = match &loc {
        Loc::Dir(p) => w.cache.iter().find(|(k, _)| k.eq_ignore_ascii_case(p)).map(|(_, v)| v.clone()),
        _ => None,
    };
    {
        let t = &mut w.tabs[w.cur];
        if push && t.loc != loc && !t.items.is_empty() || push && t.gen != 0 && t.loc != loc {
            let old = t.loc.clone();
            t.back.push(old);
            t.fwd.clear();
        }
        let same = t.loc == loc && t.gen != 0;
        t.loc = loc.clone();
        t.gen = gen;
        t.search = None;
        t.error = None;
        t.title = loc.title();
        t.crumbs = crumbs_for(&loc);
        t.icon = match &loc {
            Loc::Search(..) => -1,
            _ => icon_of(&loc.parsing()),
        };
        t.view = match &loc {
            Loc::Home | Loc::ThisPc => View::Details,
            _ => t.view,
        };
        if t.view == View::Drives {
            t.view = View::Details;
        }
        if !same {
            t.scroll = 0.0;
            t.focus = None;
            t.anchor = None;
        }
        t.keep = same;
        match cached {
            Some(items) if !same => {
                t.items = items;
                t.sel = vec![false; t.items.len()];
                t.order = (0..t.items.len()).collect(); // an empty folder isn't sorted below
                t.loading = true;
            }
            _ => {
                if !same {
                    t.items.clear();
                    t.sel.clear();
                    t.order.clear();
                }
                t.loading = true;
            }
        }
    }
    if !w.tabs[w.cur].items.is_empty() {
        sort_and_layout(w);
    }
    match &loc {
        Loc::Search(base, q) => {
            let roots = search_roots(base);
            let t = &mut w.tabs[w.cur];
            t.items.clear();
            t.sel.clear();
            t.order.clear();
            t.search = Some(fsx::search(roots, q, hidden));
            unsafe {
                SetTimer(h, TIMER_SEARCH, 100, None);
            }
        }
        _ => fsx::load(h, gen, loc.clone(), hidden),
    }
    // keep the search box in step
    if !matches!(loc, Loc::Search(..)) && w.edit_visible[E_SEARCH] && unsafe { GetFocus() } != w.edits[E_SEARCH] {
        unsafe {
            let _ = SetWindowTextW(w.edits[E_SEARCH], w!(""));
        }
        hide_edit(w, E_SEARCH);
    }
    rewatch(w);
    update_title(w);
    layout_now(w);
    crate::invalidate(h);
}

fn search_roots(base: &Loc) -> Vec<String> {
    match base {
        Loc::Dir(p) => vec![p.clone()],
        Loc::ThisPc => fsx::list_drives().into_iter().map(|d| d.path).collect(),
        Loc::Home => fsx::known(&windows::Win32::UI::Shell::FOLDERID_Profile).into_iter().collect(),
        Loc::Search(b, _) => search_roots(b),
        Loc::Shell(p) => {
            if std::path::Path::new(p).is_dir() {
                vec![p.clone()]
            } else {
                vec![]
            }
        }
    }
}

fn start_search(w: &mut Win, q: &str) {
    let q = q.trim();
    let base = match &w.tabs[w.cur].loc {
        Loc::Search(b, _) => (**b).clone(),
        l => l.clone(),
    };
    if q.is_empty() {
        if matches!(w.tabs[w.cur].loc, Loc::Search(..)) {
            navigate(w, base, false);
        }
        return;
    }
    let push = !matches!(w.tabs[w.cur].loc, Loc::Search(..));
    navigate(w, Loc::Search(Box::new(base), q.to_string()), push);
}

fn reload(w: &mut Win) {
    let loc = w.tabs[w.cur].loc.clone();
    if let Loc::Search(..) = loc {
        return;
    }
    w.gen += 1;
    let gen = w.gen;
    let t = &mut w.tabs[w.cur];
    t.gen = gen;
    t.keep = true;
    t.loading = true;
    fsx::load(w.hwnd, gen, loc, w.show_hidden);
}

fn rewatch(w: &mut Win) {
    fsx::unwatch(w.watch_id);
    w.watch_id = 0;
    let t = &w.tabs[w.cur];
    if t.loading && fsx::is_remote(&t.loc.parsing()) {
        return; // WM_FS_DONE watches it once the server has answered
    }
    match &t.loc {
        Loc::Dir(p) => w.watch_id = fsx::watch(w.hwnd, p),
        Loc::Shell(p) => w.watch_id = fsx::watch(w.hwnd, p),
        Loc::ThisPc => w.watch_id = fsx::watch(w.hwnd, fsx::THIS_PC),
        _ => {}
    }
}

fn update_title(w: &Win) {
    unsafe {
        let _ = SetWindowTextW(w.hwnd, &HSTRING::from(w.tabs[w.cur].title.as_str()));
    }
}

fn go_back(w: &mut Win) {
    let t = &mut w.tabs[w.cur];
    if let Some(l) = t.back.pop() {
        let cur = t.loc.clone();
        t.fwd.push(cur);
        let prev_child = match (&l, &t.loc) {
            (Loc::Dir(_), Loc::Dir(c)) => Some(c.clone()),
            _ => None,
        };
        navigate(w, l, false);
        w.tabs[w.cur].select_after = prev_child;
    }
}

fn go_fwd(w: &mut Win) {
    let t = &mut w.tabs[w.cur];
    if let Some(l) = t.fwd.pop() {
        let cur = t.loc.clone();
        t.back.push(cur);
        navigate(w, l, false);
    }
}

fn go_up(w: &mut Win) {
    let cur = w.tabs[w.cur].loc.clone();
    if let Some(p) = cur.parent() {
        let child = cur.dir().map(|s| s.to_string());
        navigate(w, p, true);
        w.tabs[w.cur].select_after = child;
    } else if !matches!(cur, Loc::ThisPc | Loc::Home) {
        navigate(w, Loc::ThisPc, true);
    }
}

fn new_tab(w: &mut Win, loc: Loc, activate: bool) {
    w.tabs.push(Tab::new(loc.clone()));
    let prev = w.cur;
    w.cur = w.tabs.len() - 1;
    navigate(w, loc, false);
    if !activate {
        w.cur = prev;
        rewatch(w);
        update_title(w);
    }
    crate::invalidate(w.hwnd);
}

fn close_tab(w: &mut Win, i: usize) {
    if w.tabs.len() <= 1 {
        unsafe {
            let _ = PostMessageW(w.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return;
    }
    if i >= w.tabs.len() {
        return; // the tab went away while its menu was open
    }
    w.tabs.remove(i);
    if w.cur >= w.tabs.len() || w.cur > i {
        w.cur = w.cur.saturating_sub(1).min(w.tabs.len() - 1);
    }
    switch_tab(w, w.cur);
}

fn switch_tab(w: &mut Win, i: usize) {
    if w.edit_visible[E_RENAME] {
        w.rename_target = None;
        hide_edit(w, E_RENAME);
    }
    w.cur = i.min(w.tabs.len() - 1);
    rewatch(w);
    update_title(w);
    layout_now(w);
    let search = match &w.tabs[w.cur].loc {
        Loc::Search(_, q) => Some(q.clone()),
        _ => None,
    };
    unsafe {
        match search {
            Some(q) => {
                let _ = SetWindowTextW(w.edits[E_SEARCH], &HSTRING::from(q));
                w.edit_visible[E_SEARCH] = true;
                place_edits(w);
                let _ = ShowWindow(w.edits[E_SEARCH], SW_SHOW);
            }
            None => {
                let _ = SetWindowTextW(w.edits[E_SEARCH], w!(""));
                hide_edit(w, E_SEARCH);
            }
        }
    }
    crate::invalidate(w.hwnd);
}

// ------------------------------------------------------------------ sorting & layout

fn sort_and_layout(w: &mut Win) {
    let t = &mut w.tabs[w.cur];
    sort_tab(t);
    layout_now(w);
}

fn sort_tab(t: &mut Tab) {
    let n = t.items.len();
    let mut order: Vec<usize> = (0..n).collect();
    match t.loc {
        Loc::Home | Loc::ThisPc => {
            order.sort_by_key(|&i| t.items[i].group);
        }
        _ => {
            let keys: Vec<Vec<u16>> = t.items.iter().map(|e| e.name.encode_utf16().chain(std::iter::once(0)).collect()).collect();
            let types: Vec<String> = if t.sort.0 == Col::Type { t.items.iter().map(fsx::type_name).collect() } else { vec![] };
            let (c, asc) = t.sort;
            let items = &t.items;
            order.sort_by(|&a, &b| {
                let (ea, eb) = (&items[a], &items[b]);
                // folders first (Explorer keeps them first for every column)
                if ea.dir != eb.dir {
                    return if ea.dir { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
                }
                let name = || unsafe { StrCmpLogicalW(PCWSTR(keys[a].as_ptr()), PCWSTR(keys[b].as_ptr())).cmp(&0) };
                let o = match c {
                    Col::Name => name(),
                    Col::Date => ea.mtime.cmp(&eb.mtime).then_with(name),
                    Col::Size => ea.size.cmp(&eb.size).then_with(name),
                    Col::Type => types[a].cmp(&types[b]).then_with(name),
                    Col::Folder => ea.folder.to_lowercase().cmp(&eb.folder.to_lowercase()).then_with(name),
                };
                if asc {
                    o
                } else {
                    o.reverse()
                }
            });
        }
    }
    t.order = order;
    if t.sel.len() != n {
        t.sel.resize(n, false);
    }
}

fn size(w: &Win) -> (f32, f32) {
    w.dims
}

/// The display scale, text size or colours changed.
fn rescale(w: &mut Win) {
    if let Some(c) = w.canvas.as_mut() {
        c.resize();
        c.forget_all();
    }
    update_dims(w);
    apply_edit_font(w);
    layout_now(w);
}

fn update_dims(w: &mut Win) {
    if let Some(c) = w.canvas.as_ref() {
        w.dims = c.size();
    }
}

/// Content area in client DIPs: x, y, w, h.
fn content_rect(w: &Win) -> [f32; 4] {
    let (cw, ch) = size(w);
    let right = cw - if w.details_pane { PANE_W } else { 0.0 };
    [w.nav_w, TOP, (right - w.nav_w).max(10.0), (ch - STATUS_H - TOP).max(10.0)]
}

fn columns(t: &Tab) -> Vec<Col> {
    match &t.loc {
        Loc::Home => vec![Col::Name, Col::Date, Col::Folder],
        Loc::Search(..) => vec![Col::Name, Col::Folder, Col::Date, Col::Type, Col::Size],
        _ => vec![Col::Name, Col::Date, Col::Type, Col::Size],
    }
}

fn plain_details(t: &Tab) -> bool {
    t.view == View::Details && !matches!(t.loc, Loc::Home | Loc::ThisPc)
}

fn layout_now(w: &mut Win) {
    let cr = content_rect(w);
    let cols_w: f32 = {
        let t = &w.tabs[w.cur];
        columns(t).iter().map(|c| w.col_w[c]).sum::<f32>() + 24.0
    };
    let t = &mut w.tabs[w.cur];
    let cw = cr[2];
    t.rects = vec![[0.0; 4]; t.order.len()];
    t.sections.clear();
    // sections: (title, view, start, end)
    let mut secs: Vec<(String, View, usize, usize)> = vec![];
    match t.loc {
        Loc::Home => {
            let qa = t.order.iter().take_while(|&&i| t.items[i].group == 0).count();
            secs.push(("Quick access".into(), View::Tiles, 0, qa));
            if qa < t.order.len() {
                secs.push(("Recent".into(), View::Details, qa, t.order.len()));
            }
        }
        Loc::ThisPc => secs.push(("Devices and drives".into(), View::Drives, 0, t.order.len())),
        _ => secs.push((String::new(), t.view, 0, t.order.len())),
    }
    let mut y = if plain_details(t) { HDR_H + 2.0 } else { 4.0 };
    let mut grid_cols = 1;
    for (title, view, start, end) in secs {
        let collapsed = t.collapsed.contains(&title);
        let mut sec = Section { title: title.clone(), y, view, start, end, collapsed, hdr_y: None };
        if !title.is_empty() {
            y += GROUP_H;
        }
        if collapsed {
            for p in start..end {
                t.rects[p] = [0.0, y, 0.0, 0.0];
            }
            t.sections.push(sec);
            continue;
        }
        match view {
            View::Details => {
                if !title.is_empty() {
                    sec.hdr_y = Some(y);
                    y += HDR_H + 2.0;
                }
                for p in start..end {
                    t.rects[p] = [8.0, y, cols_w.min(cw - 16.0).max(200.0), ROW_H];
                    y += ROW_H;
                }
                grid_cols = 1;
            }
            _ => {
                let (iw, ih, gap) = match view {
                    View::Tiles => (254.0, 64.0, 4.0),
                    View::Drives => (254.0, 72.0, 4.0),
                    View::Large => (120.0, 148.0, 4.0),
                    _ => (96.0, 102.0, 4.0),
                };
                let ncols = (((cw - 24.0 + gap) / (iw + gap)).floor() as usize).max(1);
                if title.is_empty() || view != View::Tiles {
                    grid_cols = ncols;
                }
                for (k, p) in (start..end).enumerate() {
                    let (c, r) = (k % ncols, k / ncols);
                    t.rects[p] = [12.0 + c as f32 * (iw + gap), y + r as f32 * (ih + gap), iw, ih];
                }
                let rows = (end - start).div_ceil(ncols);
                y += rows as f32 * (ih + gap) + 8.0;
            }
        }
        t.sections.push(sec);
    }
    t.grid_cols = grid_cols;
    t.content_h = y + 12.0;
    let max = (t.content_h - cr[3]).max(0.0);
    t.scroll = t.scroll.clamp(0.0, max);
    place_edits(w);
}

fn section_view(t: &Tab, pos: usize) -> View {
    t.sections.iter().find(|s| pos >= s.start && pos < s.end).map(|s| s.view).unwrap_or(t.view)
}

/// Item rect in client DIPs (None when scrolled out of the content area entirely).
fn item_rect_client(w: &Win, pos: usize) -> Option<[f32; 4]> {
    let t = &w.tabs[w.cur];
    let cr = content_rect(w);
    let r = t.rects.get(pos)?;
    Some([cr[0] + r[0], cr[1] + r[1] - t.scroll, r[2], r[3]])
}

fn ensure_visible(w: &mut Win, pos: usize) {
    let cr = content_rect(w);
    let t = &mut w.tabs[w.cur];
    let Some(r) = t.rects.get(pos) else { return };
    let top_pad = if plain_details(t) { HDR_H + 2.0 } else { 0.0 };
    if r[1] - top_pad < t.scroll {
        t.scroll = (r[1] - top_pad - 4.0).max(0.0);
    } else if r[1] + r[3] > t.scroll + cr[3] {
        t.scroll = r[1] + r[3] - cr[3] + 4.0;
    }
    let max = (t.content_h - cr[3]).max(0.0);
    t.scroll = t.scroll.clamp(0.0, max);
    place_edits(w);
}

// ------------------------------------------------------------------ hit testing

fn tab_layout(w: &Win) -> (f32, Vec<f32>) {
    let (cw, _) = size(w);
    let avail = cw - 8.0 - 3.0 * 46.0 - 60.0;
    let n = w.tabs.len().max(1) as f32;
    let tw = (avail / n).clamp(60.0, 240.0);
    (tw, (0..w.tabs.len()).map(|i| 8.0 + i as f32 * tw).collect())
}

/// Command bar layout like Explorer's: buttons left to right with dividers; what does not
/// fit moves into the "..." menu, Sort/View lose their labels first, Details hides when narrow.
struct CmdLayout {
    buttons: Vec<(u8, f32, f32)>,
    dividers: Vec<f32>,
    hidden: Vec<u8>,
    compact: bool,
}

fn cmd_layout(w: &Win) -> CmdLayout {
    let (cw, _) = size(w);
    let details = cw >= 720.0;
    let compact = cw < 760.0;
    let limit = cw - 12.0 - if details { 92.0 } else { 0.0 } - 48.0;
    let (sw, vw) = if compact { (48.0, 48.0) } else { (74.0, 80.0) };
    let mut l = CmdLayout { buttons: vec![], dividers: vec![], hidden: vec![], compact };
    let mut x = 10.0;
    let mut full = false;
    let mut place = |l: &mut CmdLayout, id: u8, bw: f32, x: &mut f32, gap: f32| {
        if full || *x + bw > limit {
            full = true;
            l.hidden.push(id);
        } else {
            l.buttons.push((id, *x, bw));
            *x += bw + gap;
        }
    };
    place(&mut l, C_NEW, 80.0, &mut x, 0.0);
    if l.hidden.is_empty() {
        l.dividers.push(x + 6.0);
        x += 12.0;
    }
    for (k, id) in [C_CUT, C_COPY, C_PASTE, C_RENAME, C_SHARE, C_DELETE].iter().enumerate() {
        place(&mut l, *id, 40.0, &mut x, if k == 5 { 0.0 } else { 8.0 });
    }
    if l.hidden.is_empty() {
        l.dividers.push(x + 7.0);
        x += 16.0;
    }
    place(&mut l, C_SORT, sw, &mut x, 12.0);
    place(&mut l, C_VIEW, vw, &mut x, 0.0);
    if l.hidden.is_empty() {
        l.dividers.push(x + 8.0);
        x += 13.0;
    } else {
        x += 4.0;
    }
    l.buttons.push((C_MORE, x, 40.0));
    if details {
        l.buttons.push((C_DETAILS, cw - 92.0, 82.0));
    } else {
        l.hidden.push(C_DETAILS);
    }
    l
}

fn cmd_buttons(w: &Win) -> Vec<(u8, f32, f32)> {
    cmd_layout(w).buttons
}

fn inside(x: f32, y: f32, r: [f32; 4]) -> bool {
    x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]
}

fn hit(w: &Win, x: f32, y: f32) -> Hit {
    let (cw, ch) = size(w);
    // title / tab strip
    if y < TAB_H {
        let bx = cw - 3.0 * 46.0;
        if x >= bx {
            return match ((x - bx) / 46.0) as i32 {
                0 => Hit::Min,
                1 => Hit::Max,
                _ => Hit::Close,
            };
        }
        let (tw, xs) = tab_layout(w);
        for (i, &tx) in xs.iter().enumerate() {
            if x >= tx && x < tx + tw && y >= 8.0 {
                if (x - (tx + tw - 20.0)).abs() <= 12.0 && tw > 90.0 {
                    return Hit::TabClose(i);
                }
                return Hit::Tab(i);
            }
        }
        let plus = xs.last().map(|l| l + tw).unwrap_or(8.0) + 24.0;
        if (x - plus).abs() <= 16.0 && y >= 8.0 {
            return Hit::NewTab;
        }
        return Hit::Caption;
    }
    if y < ADDR_Y + ADDR_H {
        for (i, hx) in [27.0, 75.0, 123.0, 171.0].iter().enumerate() {
            if (x - hx).abs() <= 20.0 && (y - (ADDR_Y + 24.0)).abs() <= 16.0 {
                return [Hit::Back, Hit::Fwd, Hit::Up, Hit::Refresh][i];
            }
        }
        if inside(x, y, search_rect(w)) {
            return Hit::Search;
        }
        let a = addr_rect(w);
        if inside(x, y, a) {
            for &(hx, hw, h) in &w.crumb_hits {
                if x >= hx && x < hx + hw {
                    return h;
                }
            }
            return Hit::AddrBlank;
        }
        return Hit::None;
    }
    if y < TOP {
        for (id, bx, bw) in cmd_buttons(w) {
            if x >= bx && x < bx + bw && y >= CMD_Y + 7.0 && y < CMD_Y + 39.0 {
                return Hit::Cmd(id);
            }
        }
        return Hit::None;
    }
    if y >= ch - STATUS_H {
        if x >= cw - 64.0 && x < cw - 36.0 {
            return Hit::ViewBtn(0);
        }
        if x >= cw - 36.0 && x < cw - 8.0 {
            return Hit::ViewBtn(1);
        }
        return Hit::None;
    }
    // navigation pane
    if x < w.nav_w {
        if x >= w.nav_w - 4.0 {
            return Hit::NavSplit;
        }
        let i = ((y - TOP - 6.0 + w.nav_scroll) / 32.0).floor();
        if i >= 0.0 && (i as usize) < w.nav.len() {
            let i = i as usize;
            if w.nav[i].loc.is_none() {
                return Hit::None;
            }
            let indent = w.nav[i].depth as f32 * 16.0;
            if w.nav[i].expandable && x < 30.0 + indent {
                return Hit::NavExpand(i);
            }
            return Hit::Nav(i);
        }
        return Hit::None;
    }
    let cr = content_rect(w);
    if x >= cr[0] + cr[2] {
        return Hit::Pane;
    }
    let t = &w.tabs[w.cur];
    // scrollbar
    if t.content_h > cr[3] && x >= cr[0] + cr[2] - 12.0 {
        return Hit::Scroll;
    }
    let lx = x - cr[0];
    let ly = y - cr[1] + t.scroll;
    // sticky column header
    if plain_details(t) && y < cr[1] + HDR_H {
        return header_hit(w, t, lx);
    }
    for (k, s) in t.sections.iter().enumerate() {
        if !s.title.is_empty() && ly >= s.y && ly < s.y + GROUP_H {
            return Hit::Group(k);
        }
        if let Some(hy) = s.hdr_y {
            if ly >= hy && ly < hy + HDR_H {
                return header_hit(w, t, lx);
            }
        }
    }
    if let Some(p) = item_at(t, lx, ly) {
        return Hit::Item(p);
    }
    Hit::Blank
}

fn header_hit(w: &Win, t: &Tab, lx: f32) -> Hit {
    let mut cx = 12.0;
    for c in columns(t) {
        let cwid = w.col_w[&c];
        if (lx - (cx + cwid)).abs() <= 4.0 {
            return Hit::HeaderSplit(c);
        }
        if lx >= cx && lx < cx + cwid {
            return Hit::Header(c);
        }
        cx += cwid;
    }
    Hit::Blank
}

fn item_at(t: &Tab, lx: f32, ly: f32) -> Option<usize> {
    let first = t.rects.partition_point(|r| r[1] + r[3] <= ly);
    for p in first..t.rects.len() {
        let r = t.rects[p];
        if r[1] > ly {
            break;
        }
        if r[2] > 0.0 && lx >= r[0] && lx < r[0] + r[2] && ly >= r[1] && ly < r[1] + r[3] {
            // details rows: only the name column area and the row count, like Explorer
            return Some(p);
        }
    }
    None
}

// ------------------------------------------------------------------ painting

fn paint(w: &mut Win) {
    let Some(mut c) = w.canvas.take() else {
        return;
    };
    w.dims = c.size();
    if c.begin() {
        let p = pal();
        draw_all(w, &mut c, &p);
        c.end();
    }
    w.canvas = Some(c);
}

fn draw_all(w: &mut Win, c: &mut Canvas, p: &Pal) {
    let (cw, ch) = c.size();
    c.clear(p.body);
    draw_tabs(w, c, p, cw);
    draw_address(w, c, p, cw);
    draw_commands(w, c, p, cw);
    draw_nav(w, c, p, ch);
    draw_content(w, c, p);
    if w.details_pane {
        draw_pane(w, c, p, cw, ch);
    }
    draw_status(w, c, p, cw, ch);
}

fn icon_bmp(c: &mut Canvas, list: i32, idx: i32, x: f32, y: f32, size: f32, opacity: f32) {
    if idx < 0 {
        return;
    }
    let key = format!("s{}:{}", list, idx);
    let b = fsx::sys_icon(list, idx);
    c.image(&key, b.as_ref(), x, y, size, size, opacity);
}

fn list_for(px: f32) -> i32 {
    if px <= 20.0 {
        fsx::SIL_SMALL
    } else if px <= 52.0 {
        fsx::SIL_EXTRALARGE
    } else {
        fsx::SIL_JUMBO
    }
}

fn draw_tabs(w: &mut Win, c: &mut Canvas, p: &Pal, cw: f32) {
    c.rect(0.0, 0.0, cw, TAB_H, p.strip);
    let (tw, xs) = tab_layout(w);
    for (i, &tx) in xs.iter().enumerate() {
        let t = &w.tabs[i];
        let active = i == w.cur;
        if active {
            c.rrect(tx, 8.0, tw, 40.0, 8.0, p.row);
            c.rect(tx, 30.0, tw, 10.0, p.row);
        } else {
            if w.hover == Hit::Tab(i) || w.hover == Hit::TabClose(i) {
                c.rrect(tx + 2.0, 10.0, tw - 4.0, 26.0, 6.0, p.btn_hot);
            } else if i + 1 != w.cur && i + 1 < xs.len() {
                c.rect(tx + tw - 0.5, 16.0, 1.0, 16.0, p.line);
            }
        }
        let cy = 8.0 + 16.0;
        if t.icon >= 0 {
            let idx = t.icon;
            icon_bmp(c, fsx::SIL_SMALL, idx, tx + 10.0, cy - 8.0, 16.0, 1.0);
        } else {
            c.glyph(0xE721, tx + 18.0, cy, 14.0, p.text2);
        }
        let title = t.title.clone();
        let close = tw > 90.0;
        c.text(&title, tx + 36.0, 8.0, tw - 36.0 - if close { 36.0 } else { 8.0 }, 32.0, 12.0, 400, p.text, Align::Start);
        if close {
            let hot = w.hover == Hit::TabClose(i);
            if hot {
                c.rrect(tx + tw - 32.0, cy - 12.0, 24.0, 24.0, 4.0, p.btn_hot);
            }
            if active || hot || w.hover == Hit::Tab(i) {
                c.glyph(0xE8BB, tx + tw - 20.0, cy, 10.0, p.text);
            }
        }
    }
    let plus = xs.last().map(|l| l + tw).unwrap_or(8.0) + 24.0;
    if w.hover == Hit::NewTab {
        c.rrect(plus - 16.0, 12.0, 32.0, 24.0, 4.0, p.btn_hot);
    }
    c.glyph(0xE710, plus, 24.0, 12.0, p.text);
    // caption buttons
    let bx = cw - 3.0 * 46.0;
    let zoomed = unsafe { IsZoomed(w.hwnd).as_bool() };
    for (k, (g, hit)) in [(0xE921u32, Hit::Min), (if zoomed { 0xE923 } else { 0xE922 }, Hit::Max), (0xE8BB, Hit::Close)].iter().enumerate() {
        let x = bx + k as f32 * 46.0;
        let hot = w.hover == *hit;
        let mut fg = if w.focused { p.text } else { p.text3 };
        if hot {
            if *hit == Hit::Close {
                c.rect(x, 0.0, 46.0, TAB_H - 8.0, col(0xC42B1C, if w.press == *hit { 0.9 } else { 1.0 }));
                fg = col(0xFFFFFF, 1.0);
            } else {
                c.rect(x, 0.0, 46.0, TAB_H - 8.0, if w.press == *hit { p.btn_down } else { p.btn_hot });
            }
        }
        c.glyph(*g, x + 23.0, 16.0, 10.0, fg);
    }
}

fn draw_address(w: &mut Win, c: &mut Canvas, p: &Pal, cw: f32) {
    c.rect(0.0, ADDR_Y, cw, ADDR_H, p.row);
    c.rect(0.0, ADDR_Y + ADDR_H, cw, 1.0, p.line);
    let t = &w.tabs[w.cur];
    let en = [!t.back.is_empty(), !t.fwd.is_empty(), t.loc.parent().is_some() || !matches!(t.loc, Loc::ThisPc | Loc::Home), true];
    let cy = ADDR_Y + 24.0;
    for (k, (g, hit)) in [(0xE72Bu32, Hit::Back), (0xE72A, Hit::Fwd), (0xE74A, Hit::Up), (0xE72C, Hit::Refresh)].iter().enumerate() {
        let x = 27.0 + k as f32 * 48.0;
        if en[k] && w.hover == *hit {
            c.rrect(x - 18.0, cy - 16.0, 36.0, 32.0, 4.0, if w.press == *hit { p.btn_down } else { p.btn_hot });
        }
        c.glyph(*g, x, cy, 16.0, if en[k] { p.text } else { p.dis });
    }
    // breadcrumb box
    let a = addr_rect(w);
    let editing = w.edit_visible[E_ADDR];
    c.rrect(a[0], a[1], a[2], a[3], 4.0, if editing { p.input } else { p.crumb });
    c.rrect_stroke(a[0] + 0.5, a[1] + 0.5, a[2] - 1.0, a[3] - 1.0, 4.0, field_edge(&p), 1.0);
    w.crumb_hits.clear();
    if editing {
        c.rect(a[0] + 1.0, a[1] + a[3] - 2.0, a[2] - 2.0, 2.0, p.accent);
    } else {
        let t = &w.tabs[w.cur];
        // narrow window: drop the location icon and root chevron so the current folder stays readable
        let compact = a[2] < 170.0;
        let lead = if compact { 10.0 } else { 75.0 };
        if compact {
        } else if t.icon >= 0 {
            icon_bmp(c, fsx::SIL_SMALL, t.icon, a[0] + 14.0, cy - 8.0, 16.0, 1.0);
        } else {
            c.glyph(0xE721, a[0] + 22.0, cy, 14.0, p.text2);
        }
        let crumbs: Vec<(String, f32)> = t.crumbs.iter().map(|(s, _)| (s.clone(), crate::gfx::measure(s, crate::gfx::TEXT_FONT, 14.0, 400).0)).collect();
        // drop leading crumbs that do not fit
        let avail = a[2] - lead - 12.0;
        let mut first = 0;
        let total = |f: usize| crumbs[f..].iter().map(|(_, wd)| wd + 36.0).sum::<f32>() - 36.0;
        while first + 1 < crumbs.len() && total(first) > avail {
            first += 1;
        }
        if !compact {
            if w.hover == Hit::CrumbRoot {
                c.rrect(a[0] + 42.0, a[1] + 4.0, 20.0, a[3] - 8.0, 4.0, p.btn_hot);
            }
            c.glyph(if first > 0 { 0xE76B } else { 0xE76C }, a[0] + 52.0, cy, 8.0, p.text2);
            w.crumb_hits.push((a[0] + 40.0, 24.0, Hit::CrumbRoot));
        }
        let mut x = a[0] + lead;
        for (k, (s, wd)) in crumbs.iter().enumerate().skip(first) {
            let wd = wd.min(a[0] + a[2] - x - 12.0).max(0.0);
            let hot = w.hover == Hit::Crumb(k);
            if hot {
                c.rrect(x - 6.0, a[1] + 4.0, wd + 12.0, a[3] - 8.0, 4.0, p.btn_hot);
            }
            c.text(s, x, a[1], wd + 1.0, a[3], 14.0, 400, p.text, Align::Start);
            w.crumb_hits.push((x - 6.0, wd + 12.0, Hit::Crumb(k)));
            x += wd;
            if k + 1 < crumbs.len() {
                let chx = x + 14.0;
                if w.hover == Hit::CrumbMenu(k) {
                    c.rrect(chx - 10.0, a[1] + 4.0, 20.0, a[3] - 8.0, 4.0, p.btn_hot);
                }
                c.glyph(0xE76C, chx, cy, 8.0, p.text2);
                w.crumb_hits.push((chx - 10.0, 20.0, Hit::CrumbMenu(k)));
                x = chx + 22.0;
            }
            if x > a[0] + a[2] - 12.0 {
                break;
            }
        }
    }
    // search box
    let s = search_rect(w);
    let sfocus = w.edit_visible[E_SEARCH] && unsafe { GetFocus() } == w.edits[E_SEARCH];
    c.rrect(s[0], s[1], s[2], s[3], 4.0, if sfocus || w.edit_visible[E_SEARCH] { p.input } else { p.crumb });
    c.rrect_stroke(s[0] + 0.5, s[1] + 0.5, s[2] - 1.0, s[3] - 1.0, 4.0, field_edge(&p), 1.0);
    if sfocus {
        c.rect(s[0] + 1.0, s[1] + s[3] - 2.0, s[2] - 2.0, 2.0, p.accent);
    }
    if !w.edit_visible[E_SEARCH] {
        let base = match &w.tabs[w.cur].loc {
            Loc::Search(b, _) => b.title(),
            l => l.title(),
        };
        c.text(&format!("Search {}", base), s[0] + 15.0, s[1], s[2] - 50.0, s[3], 14.0, 400, p.text3, Align::Start);
    }
    c.glyph(0xE721, s[0] + s[2] - 20.0, cy, 14.0, p.text2);
}

fn cmd_enabled(w: &Win, id: u8) -> bool {
    let t = &w.tabs[w.cur];
    let n = t.sel_count();
    let fs = matches!(t.loc, Loc::Dir(_) | Loc::Search(..) | Loc::Home);
    match id {
        C_NEW => t.dir().is_some(),
        C_CUT | C_COPY | C_DELETE | C_SHARE => n > 0 && (fs || matches!(t.loc, Loc::Shell(_))),
        C_RENAME => n == 1 && fs,
        C_PASTE => t.dir().is_some() && fsx::can_paste(),
        _ => true,
    }
}

fn draw_commands(w: &mut Win, c: &mut Canvas, p: &Pal, cw: f32) {
    c.rect(0.0, CMD_Y, cw, CMD_H, p.body);
    c.rect(0.0, CMD_Y + CMD_H, cw, 1.0, p.line);
    let cy = CMD_Y + 23.0;
    let view_glyph = match w.tabs[w.cur].view {
        View::Details => 0xE8FD,
        View::Tiles => 0xECA5,
        View::Large => 0xE8A9,
        _ => 0xF0E2,
    };
    let lay = cmd_layout(w);
    for &(id, bx, bw) in &lay.buttons {
        let en = cmd_enabled(w, id);
        let hot = en && w.hover == Hit::Cmd(id);
        if hot {
            c.rrect(bx, CMD_Y + 7.0, bw, 32.0, 4.0, if w.press == Hit::Cmd(id) { p.btn_down } else { p.btn_hot });
        }
        let fg = if en { p.text } else { p.dis };
        match id {
            C_NEW => {
                c.circle(bx + 16.0, cy, 8.0, if en { p.accent } else { p.dis });
                c.glyph(0xE710, bx + 16.0, cy, 9.0, if p.dark { col(0x000000, 1.0) } else { col(0xFFFFFF, 1.0) });
                c.text("New", bx + 33.0, CMD_Y, 40.0, CMD_H, 14.0, 400, fg, Align::Start);
                c.glyph(0xE70D, bx + 66.0, cy + 1.0, 8.0, fg);
            }
            C_SORT | C_VIEW => {
                let (g, label) = if id == C_SORT { (0xE8CB, "Sort") } else { (view_glyph, "View") };
                c.glyph(g, bx + 16.0, cy, 16.0, fg);
                if lay.compact {
                    c.glyph(0xE70D, bx + 36.0, cy + 1.0, 8.0, fg);
                } else {
                    c.text(label, bx + 32.0, CMD_Y, 40.0, CMD_H, 14.0, 400, fg, Align::Start);
                    c.glyph(0xE70D, bx + bw - if id == C_SORT { 11.0 } else { 12.0 }, cy + 1.0, 8.0, fg);
                }
            }
            C_MORE => c.glyph(0xE712, bx + 20.0, cy, 16.0, fg),
            C_DETAILS => {
                if w.details_pane {
                    c.rrect(bx, CMD_Y + 7.0, bw, 32.0, 4.0, p.btn_hot);
                }
                c.glyph(0xE90D, bx + 17.0, cy, 16.0, fg);
                c.text("Details", bx + 33.0, CMD_Y, 60.0, CMD_H, 14.0, 400, fg, Align::Start);
            }
            _ => {
                let g = match id {
                    C_CUT => 0xE8C6,
                    C_COPY => 0xE8C8,
                    C_PASTE => 0xE77F,
                    C_RENAME => 0xE8AC,
                    C_SHARE => 0xE72D,
                    _ => 0xE74D,
                };
                c.glyph(g, bx + bw / 2.0, cy, 16.0, fg);
            }
        }
    }
    for dx in lay.dividers {
        c.rect(dx, cy - 12.0, 1.0, 24.0, p.line);
    }
}

fn draw_nav(w: &mut Win, c: &mut Canvas, p: &Pal, ch: f32) {
    let nw = w.nav_w;
    c.clip(0.0, TOP, nw, ch - TOP - STATUS_H);
    let cur = w.tabs[w.cur].loc.clone();
    let mut y = TOP + 6.0 - w.nav_scroll;
    for i in 0..w.nav.len() {
        let it = &w.nav[i];
        if it.loc.is_none() {
            c.rect(12.0, y + 15.5, nw - 24.0, 1.0, p.line);
            y += 32.0;
            continue;
        }
        let selected = it.loc.as_ref() == Some(&cur);
        let hot = w.hover == Hit::Nav(i) || w.hover == Hit::NavExpand(i);
        if selected {
            c.rrect(4.0, y + 2.0, nw - 8.0, 28.0, 4.0, if w.focused { p.sel_dim } else { p.sel_dim });
        } else if hot {
            c.rrect(4.0, y + 2.0, nw - 8.0, 28.0, 4.0, p.btn_hot);
        }
        let indent = it.depth as f32 * 16.0;
        if it.expandable {
            c.glyph(if w.pc_expanded { 0xE70D } else { 0xE76C }, 17.0 + indent, y + 16.0, 8.0, p.text2);
        }
        let (icon, label, pinned) = (it.icon, it.label.clone(), it.pinned);
        icon_bmp(c, fsx::SIL_SMALL, icon, 34.0 + indent, y + 8.0, 16.0, 1.0);
        c.text(&label, 54.0 + indent, y, nw - 54.0 - indent - if pinned { 30.0 } else { 8.0 }, 32.0, 12.0, 400, p.text, Align::Start);
        if pinned {
            c.glyph(0xE718, nw - 22.0, y + 16.0, 12.0, p.text3);
        }
        y += 32.0;
    }
    c.unclip();
}

fn draw_content(w: &mut Win, c: &mut Canvas, p: &Pal) {
    let cr = content_rect(w);
    c.clip(cr[0], cr[1], cr[2], cr[3]);
    let focused = w.focused;
    let hover = w.hover;
    let cols: Vec<(Col, f32)> = columns(&w.tabs[w.cur]).iter().map(|c| (*c, w.col_w[c])).collect();
    let (show_ext, gen) = (w.show_ext, w.tabs[w.cur].gen);
    let t = &w.tabs[w.cur];
    let scroll = t.scroll;
    let ox = cr[0];
    let oy = cr[1] - scroll;
    let home = matches!(t.loc, Loc::Home);
    // group headers
    let mut header_rows: Vec<f32> = vec![];
    for (k, s) in t.sections.iter().enumerate() {
        if !s.title.is_empty() {
            let y = oy + s.y;
            if y + GROUP_H >= cr[1] && y <= cr[1] + cr[3] {
                let hot = hover == Hit::Group(k);
                if hot {
                    c.rrect(ox + 8.0, y + 6.0, cr[2] - 16.0, GROUP_H - 12.0, 4.0, p.btn_hot);
                }
                c.glyph(if s.collapsed { 0xE76C } else { 0xE70D }, ox + 22.0, y + GROUP_H / 2.0, 8.0, p.group);
                let tw = crate::gfx::measure(&s.title, crate::gfx::TEXT_FONT, 14.0, 400).0;
                c.text(&s.title, ox + 36.0, y, tw + 4.0, GROUP_H, 14.0, 400, p.group, Align::Start);
                c.rect(ox + 36.0 + tw + 12.0, y + GROUP_H / 2.0, (cr[2] - 36.0 - tw - 36.0).max(0.0), 1.0, p.line);
            }
        }
        if let Some(hy) = s.hdr_y {
            header_rows.push(oy + hy);
        }
    }
    // visible items
    let first = t.rects.partition_point(|r| r[1] + r[3] <= scroll);
    let mut requests: Vec<(usize, bool)> = vec![];
    let mut draws: Vec<(usize, usize, [f32; 4], View)> = vec![];
    for pos in first..t.rects.len() {
        let r = t.rects[pos];
        if r[1] > scroll + cr[3] {
            break;
        }
        if r[2] <= 0.0 {
            continue;
        }
        let Some(i) = t.at(pos) else { continue };
        draws.push((pos, i, [ox + r[0], oy + r[1], r[2], r[3]], section_view(t, pos)));
    }
    for (pos, i, r, view) in draws {
        let t = &mut w.tabs[w.cur];
        let sel = t.sel.get(i).copied().unwrap_or(false);
        let hot = hover == Hit::Item(pos);
        let bg = if sel {
            Some(if !focused {
                p.sel_dim
            } else if hot {
                p.sel_hot
            } else {
                p.sel
            })
        } else if hot {
            Some(p.hot)
        } else {
            None
        };
        if let Some(bg) = bg {
            c.rrect(r[0], r[1] + 1.0, r[2], r[3] - 2.0, 4.0, bg);
        }
        if t.focus == Some(pos) && focused && !sel && t.sel_count() == 0 {
            c.rrect_stroke(r[0] + 0.5, r[1] + 1.5, r[2] - 1.0, r[3] - 3.0, 4.0, p.text3, 1.0);
        }
        // icon index: shared per type, or per file when the file carries its own icon
        let e = &mut t.items[i];
        if e.icon == -2 {
            if fsx::needs_own_icon(e) {
                e.icon = -1;
                requests.push((i, false));
            } else {
                e.icon = fsx::generic_icon(e.dir, &e.ext);
            }
        }
        let e = &t.items[i];
        let icon_px = match view {
            View::Details => 16.0,
            View::Tiles | View::Drives | View::Medium => 48.0,
            View::Large => 96.0,
        };
        let want_thumb = icon_px >= 48.0 && fsx::is_image(e) && view != View::Drives;
        if want_thumb && e.thumb == 0 {
            requests.push((i, true));
        }
        let name = if show_ext || e.dir { e.name.clone() } else { strip_ext(&e.name) };
        let fg = if e.attrs & 2 != 0 { p.text3 } else { p.text };
        let (icon, path) = (e.icon, e.path.clone());
        let thumb_ready = e.thumb == 2;
        match view {
            View::Details => {
                let mut cx = r[0] + 4.0;
                for (k, (col_, cw)) in cols.iter().enumerate() {
                    let e = &w.tabs[w.cur].items[i];
                    if k == 0 {
                        let icon_idx = if icon < 0 { fsx::generic_icon(e.dir, &e.ext) } else { icon };
                        icon_bmp(c, fsx::SIL_SMALL, icon_idx, cx + 8.0, r[1] + 8.0, 16.0, if e.attrs & 2 != 0 { 0.5 } else { 1.0 });
                        c.text(&name, cx + 34.0, r[1], cw - 40.0, r[3], 12.0, 400, fg, Align::Start);
                    } else {
                        let (s, al) = match col_ {
                            Col::Date => (fsx::fmt_date(e.mtime), Align::Start),
                            Col::Type => (fsx::type_name(e), Align::Start),
                            Col::Size => (if e.dir { String::new() } else { fsx::fmt_kb(e.size) }, Align::End),
                            Col::Folder => (e.folder.clone(), Align::Start),
                            Col::Name => (String::new(), Align::Start),
                        };
                        c.text(&s, cx + 10.0, r[1], cw - 22.0, r[3], 12.0, 400, p.text2, al);
                    }
                    cx += cw;
                }
            }
            View::Tiles | View::Drives => {
                let e = &w.tabs[w.cur].items[i];
                let icon_idx = if icon < 0 { fsx::generic_icon(e.dir, &e.ext) } else { icon };
                let (sub, bar) = (e.sub.clone(), e.bar);
                if thumb_ready {
                    draw_thumb(c, &w.thumbs, &path, r[0] + 8.0, r[1] + (r[3] - 48.0) / 2.0, 48.0);
                } else {
                    icon_bmp(c, list_for(48.0), icon_idx, r[0] + 8.0, r[1] + (r[3] - 48.0) / 2.0, 48.0, 1.0);
                }
                if view == View::Drives {
                    c.text(&name, r[0] + 64.0, r[1] + 8.0, r[2] - 70.0, 20.0, 12.0, 400, fg, Align::Start);
                    if let Some(b) = bar {
                        let (bx, by, bw) = (r[0] + 64.0, r[1] + 31.0, 189.0f32.min(r[2] - 70.0));
                        c.rect(bx, by, bw, 12.0, if p.dark { col(0x3A3A3A, 1.0) } else { col(0xE6E6E6, 1.0) });
                        let full = b > 0.9;
                        c.rect(bx, by, bw * b.clamp(0.0, 1.0), 12.0, if full { col(0xDA2626, 1.0) } else { col(0x0070CB, 1.0) });
                        c.rrect_stroke(bx + 0.5, by + 0.5, bw - 1.0, 11.0, 0.0, if p.dark { col(0x5A5A5A, 1.0) } else { col(0xBCBCBC, 1.0) }, 1.0);
                    }
                    c.text(&sub, r[0] + 64.0, r[1] + 46.0, r[2] - 70.0, 18.0, 12.0, 400, p.text3, Align::Start);
                } else {
                    c.text(&name, r[0] + 64.0, r[1] + 12.0, r[2] - 92.0, 20.0, 12.0, 400, fg, Align::Start);
                    let s2 = if home { sub } else if e.dir { "File folder".into() } else { format!("{}\n{}", fsx::type_name(e), fsx::fmt_kb(e.size)) };
                    c.text(&s2, r[0] + 64.0, r[1] + 32.0, r[2] - 92.0, 18.0, 12.0, 400, p.text3, Align::Start);
                    if home && fsx::is_quick_pinned_cached(&path) {
                        c.glyph(0xE718, r[0] + r[2] - 16.0, r[1] + r[3] - 16.0, 12.0, p.text3);
                    }
                }
            }
            _ => {
                let e = &w.tabs[w.cur].items[i];
                let icon_idx = if icon < 0 { fsx::generic_icon(e.dir, &e.ext) } else { icon };
                let ix = r[0] + (r[2] - icon_px) / 2.0;
                if thumb_ready {
                    draw_thumb(c, &w.thumbs, &path, ix, r[1] + 6.0, icon_px);
                } else {
                    icon_bmp(c, list_for(icon_px), icon_idx, ix, r[1] + 6.0, icon_px, 1.0);
                }
                c.text_ex(&name, r[0] + 4.0, r[1] + 10.0 + icon_px, r[2] - 8.0, r[3] - 14.0 - icon_px, crate::gfx::TEXT_FONT, 12.0, 400, fg, Align::Center, Align::Start, true);
            }
        }
    }
    // icon / thumbnail requests for what is on screen
    let hwnd = w.hwnd.0 as isize;
    for (i, thumb) in requests {
        let t = &mut w.tabs[w.cur];
        let e = &mut t.items[i];
        if thumb {
            e.thumb = 1;
            let px = (96.0 * crate::dpi_scale(w.hwnd)) as i32;
            fsx::request(fsx::Req::Thumb { hwnd, gen, idx: i, path: e.path.clone(), px });
        } else {
            fsx::request(fsx::Req::Icon { hwnd, gen, idx: i, path: e.path.clone(), attrs: e.attrs });
        }
    }
    let t = &w.tabs[w.cur];
    // column headers (sticky for plain folders)
    if plain_details(t) {
        c.rect(cr[0], cr[1], cr[2], HDR_H + 2.0, p.body);
        header_rows.push(cr[1]);
    }
    for hy in header_rows {
        let mut cx = ox + 12.0;
        for (col_, cw) in &cols {
            let hot = hover == Hit::Header(*col_);
            if hot {
                c.rect(cx, hy, *cw, HDR_H, p.btn_hot);
            }
            let al = if *col_ == Col::Size { Align::End } else { Align::Start };
            c.text(col_.label(home), cx + 10.0, hy, cw - 22.0, HDR_H, 12.0, 400, p.text2, al);
            if t.sort.0 == *col_ && !matches!(t.loc, Loc::Home | Loc::ThisPc) {
                c.glyph(if t.sort.1 { 0xE70E } else { 0xE70D }, cx + cw / 2.0, hy + 5.0, 8.0, p.text3);
            }
            c.rect(cx + cw - 1.0, hy + 8.0, 1.0, HDR_H - 16.0, p.line);
            cx += cw;
        }
    }
    // empty / loading
    if t.order.is_empty() {
        let msg = if t.loading || t.search.as_ref().map(|s| !s.done.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(false) {
            if matches!(t.loc, Loc::Search(..)) {
                "Searching..."
            } else {
                "Working on it..."
            }
        } else if matches!(t.loc, Loc::Search(..)) {
            "No items match your search."
        } else if let Some(e) = &t.error {
            e.as_str()
        } else {
            "This folder is empty."
        };
        let y = cr[1] + if plain_details(t) { HDR_H + 24.0 } else { 24.0 };
        c.text(msg, cr[0], y, cr[2], 24.0, 12.0, 400, p.text3, Align::Center);
    }
    // rubber band
    if let Some(b) = w.band {
        let (x0, x1) = (b[0].min(b[2]), b[0].max(b[2]));
        let (y0, y1) = (b[1].min(b[3]), b[1].max(b[3]));
        let (x0, y0, x1, y1) = (ox + x0, oy + y0, ox + x1, oy + y1);
        let mut fill = p.accent;
        fill.a = 0.25;
        c.rect(x0, y0, x1 - x0, y1 - y0, fill);
        c.rrect_stroke(x0 + 0.5, y0 + 0.5, x1 - x0 - 1.0, y1 - y0 - 1.0, 0.0, p.accent, 1.0);
    }
    // scrollbar
    if t.content_h > cr[3] {
        let track = cr[3] - 8.0;
        let th = (track * cr[3] / t.content_h).max(28.0);
        let ty = cr[1] + 4.0 + (t.scroll / (t.content_h - cr[3])) * (track - th);
        let wide = hover == Hit::Scroll || w.scroll_drag.is_some();
        let bw = if wide { 6.0 } else { 3.0 };
        c.rrect(cr[0] + cr[2] - 4.0 - bw, ty, bw, th, bw / 2.0, if p.dark { col(0xFFFFFF, 0.45) } else { col(0x000000, 0.45) });
    }
    c.unclip();
}

fn strip_ext(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => name[..i].to_string(),
        _ => name.to_string(),
    }
}

fn draw_thumb(c: &mut Canvas, thumbs: &HashMap<String, Option<IWICBitmap>>, path: &str, x: f32, y: f32, box_: f32) {
    let Some(Some(b)) = thumbs.get(path) else { return };
    let (mut iw, mut ih) = (0u32, 0u32);
    unsafe {
        let _ = b.GetSize(&mut iw, &mut ih);
    }
    if iw == 0 || ih == 0 {
        return;
    }
    let k = (box_ / iw as f32).min(box_ / ih as f32);
    let (dw, dh) = (iw as f32 * k, ih as f32 * k);
    c.image(&format!("t:{}", path), Some(b), x + (box_ - dw) / 2.0, y + (box_ - dh) / 2.0, dw, dh, 1.0);
}

fn draw_pane(w: &mut Win, c: &mut Canvas, p: &Pal, cw: f32, ch: f32) {
    let x = cw - PANE_W;
    c.rect(x, TOP, 1.0, ch - TOP - STATUS_H, p.line);
    let t = &w.tabs[w.cur];
    let sel: Vec<usize> = t.order.iter().copied().filter(|&i| t.is_sel(i)).collect();
    let y = TOP + 24.0;
    if sel.len() == 1 {
        let e = t.items[sel[0]].clone();
        let idx = if e.icon >= 0 { e.icon } else { fsx::generic_icon(e.dir, &e.ext) };
        if e.thumb == 2 {
            draw_thumb(c, &w.thumbs, &e.path, x + (PANE_W - 96.0) / 2.0, y, 96.0);
        } else {
            icon_bmp(c, fsx::SIL_JUMBO, idx, x + (PANE_W - 96.0) / 2.0, y, 96.0, 1.0);
        }
        c.text(&e.name, x + 20.0, y + 110.0, PANE_W - 40.0, 24.0, 14.0, 600, p.text, Align::Start);
        c.text(&fsx::type_name(&e), x + 20.0, y + 134.0, PANE_W - 40.0, 20.0, 12.0, 400, p.text2, Align::Start);
        let mut yy = y + 172.0;
        c.text("Properties", x + 20.0, yy, PANE_W - 40.0, 20.0, 12.0, 600, p.text, Align::Start);
        yy += 26.0;
        let mut rows = vec![];
        if !e.dir {
            rows.push(("Size", fsx::fmt_bytes(e.size)));
        }
        rows.push(("Date modified", fsx::fmt_date(e.mtime)));
        rows.push(("Path", e.path.clone()));
        for (k, v) in rows {
            c.text(k, x + 20.0, yy, 110.0, 20.0, 12.0, 400, p.text3, Align::Start);
            c.text_ex(&v, x + 130.0, yy + 2.0, PANE_W - 150.0, 40.0, crate::gfx::TEXT_FONT, 12.0, 400, p.text2, Align::Start, Align::Start, true);
            yy += if k == "Path" { 40.0 } else { 24.0 };
        }
    } else {
        let msg = if sel.is_empty() { "Select a single file to get more information and share your content.".to_string() } else { format!("{} items selected", sel.len()) };
        c.glyph(0xE946, x + PANE_W / 2.0, y + 60.0, 40.0, p.text3);
        c.text_ex(&msg, x + 30.0, y + 100.0, PANE_W - 60.0, 60.0, crate::gfx::TEXT_FONT, 12.0, 400, p.text2, Align::Center, Align::Start, true);
    }
}

fn draw_status(w: &mut Win, c: &mut Canvas, p: &Pal, cw: f32, ch: f32) {
    let y = ch - STATUS_H;
    c.rect(0.0, y, cw, STATUS_H, p.body);
    let t = &w.tabs[w.cur];
    let n = t.order.len();
    let mut s = format!("{} item{}", n, if n == 1 { "" } else { "s" });
    let k = t.sel_count();
    if k > 0 {
        let bytes: u64 = t.order.iter().filter(|&&i| t.is_sel(i) && !t.items[i].dir).map(|&i| t.items[i].size).sum();
        s.push_str(&format!("     {} item{} selected", k, if k == 1 { "" } else { "s" }));
        if bytes > 0 {
            s.push_str(&format!("  {}", fsx::fmt_bytes(bytes)));
        }
    }
    if let Some(sr) = &t.search {
        if !sr.done.load(std::sync::atomic::Ordering::Relaxed) {
            s.push_str("     Searching...");
        }
    }
    c.text(&s, 14.0, y, cw - 100.0, STATUS_H, 12.0, 400, p.text, Align::Start);
    let views = [(0xE8FDu32, View::Details), (0xF0E2, View::Large)];
    for (k, (g, v)) in views.iter().enumerate() {
        let bx = cw - 64.0 + k as f32 * 28.0;
        let active = w.tabs[w.cur].view == *v;
        if active || w.hover == Hit::ViewBtn(k as u8) {
            c.rrect(bx, y + 2.0, 26.0, STATUS_H - 4.0, 4.0, if active { p.sel_dim } else { p.btn_hot });
        }
        c.glyph(*g, bx + 13.0, y + STATUS_H / 2.0, 12.0, p.text);
    }
}

// ------------------------------------------------------------------ actions

fn set_view(w: &mut Win, v: View) {
    let t = &mut w.tabs[w.cur];
    if matches!(t.loc, Loc::Home | Loc::ThisPc) {
        return;
    }
    t.view = v;
    layout_now(w);
    crate::invalidate(w.hwnd);
}

fn open_pos(w: &mut Win, pos: usize, new_tab_: bool) {
    let t = &w.tabs[w.cur];
    let Some(i) = t.at(pos) else { return };
    let e = t.items[i].clone();
    open_entry(w, &e, new_tab_);
}

fn open_entry(w: &mut Win, e: &Entry, new_tab_: bool) {
    let mut target = if e.dir { Some(Loc::from_arg(&e.path)) } else { None };
    if !e.dir && e.ext == ".lnk" {
        if let Some(t) = fsx::resolve_link(&e.path) {
            if std::path::Path::new(&t).is_dir() {
                target = Some(Loc::Dir(t));
            }
        }
    }
    if !e.dir && e.ext == ".zip" {
        target = Some(Loc::Shell(e.path.clone()));
    }
    if e.dir && !std::path::Path::new(&e.path).exists() {
        target = Some(Loc::Shell(e.path.clone()));
    }
    match target {
        Some(l) if new_tab_ => new_tab(w, l, false),
        Some(l) => navigate(w, l, true),
        None => fsx::open_item(w.hwnd, &e.path, None),
    }
}

fn open_selection(w: &mut Win) {
    let t = &w.tabs[w.cur];
    let items: Vec<Entry> = t.order.iter().filter(|&&i| t.is_sel(i)).map(|&i| t.items[i].clone()).collect();
    if items.len() == 1 {
        open_entry(w, &items[0], false);
    } else {
        for e in items {
            if e.dir {
                new_tab(w, Loc::from_arg(&e.path), false);
            } else {
                fsx::open_item(w.hwnd, &e.path, None);
            }
        }
    }
}

fn begin_rename(w: &mut Win) {
    let t = &w.tabs[w.cur];
    let Some(pos) = t.focus_sel().or_else(|| t.order.iter().position(|&i| t.is_sel(i))) else { return };
    let Some(i) = t.at(pos) else { return };
    let e = t.items[i].clone();
    if matches!(t.loc, Loc::ThisPc) {
        return;
    }
    ensure_visible(w, pos);
    w.rename_target = Some(e.path.clone());
    let shown = if w.show_ext || e.dir { e.name.clone() } else { e.name.clone() };
    let stem = if e.dir { shown.chars().count() } else { shown.rfind('.').filter(|&i| i > 0).map(|i| shown[..i].chars().count()).unwrap_or(shown.chars().count()) };
    // UTF-16 offsets for EM_SETSEL
    let stem16 = shown.chars().take(stem).map(|c| c.len_utf16()).sum();
    show_edit(w, E_RENAME, &shown, Some((0, stem16)));
}

fn new_folder(w: &mut Win) {
    let Some(d) = w.tabs[w.cur].dir() else { return };
    let base = format!("{}\\New folder", d.trim_end_matches('\\'));
    let mut path = base.clone();
    let mut n = 2;
    while std::path::Path::new(&path).exists() {
        path = format!("{} ({})", base, n);
        n += 1;
    }
    if std::fs::create_dir(&path).is_ok() {
        unsafe {
            SHChangeNotify(SHCNE_MKDIR, SHCNF_PATHW, Some(HSTRING::from(path.as_str()).as_ptr() as *const _), None);
        }
        let t = &mut w.tabs[w.cur];
        t.select_after = Some(path.clone());
        t.rename_after = Some(path);
        reload(w);
    }
}

fn new_text_file(w: &mut Win) {
    let Some(d) = w.tabs[w.cur].dir() else { return };
    let base = format!("{}\\New Text Document", d.trim_end_matches('\\'));
    let mut path = format!("{}.txt", base);
    let mut n = 2;
    while std::path::Path::new(&path).exists() {
        path = format!("{} ({}).txt", base, n);
        n += 1;
    }
    if std::fs::write(&path, b"").is_ok() {
        let t = &mut w.tabs[w.cur];
        t.select_after = Some(path.clone());
        t.rename_after = Some(path);
        reload(w);
    }
}

fn cmd(w: &mut Win, id: u8) {
    if !cmd_enabled(w, id) {
        return;
    }
    let sel = w.tabs[w.cur].selected();
    let h = w.hwnd;
    let (bx, bw) = cmd_buttons(w).iter().find(|b| b.0 == id).map(|b| (b.1, b.2)).unwrap_or((0.0, 0.0));
    let below = client_to_screen(w, bx, CMD_Y + 41.0);
    match id {
        C_NEW => {
            let items = vec![Item::new(1, "Folder").glyph(0xE8B7), Item::sep(), Item::new(2, "Text Document").glyph(0xE8A5), Item::new(3, "Shortcut").glyph(0xE71B)];
            match menu::show(h, items, Place::Point(below.x, below.y)) {
                1 => new_folder(w),
                2 => new_text_file(w),
                3 => {
                    if let Some(d) = w.tabs[w.cur].dir() {
                        crate::shell_exec("rundll32.exe", &format!("appwiz.cpl,NewLinkHere {}\\", d.trim_end_matches('\\')));
                    }
                }
                _ => {}
            }
        }
        C_CUT => {
            fsx::invoke_verb(h, &sel, "cut");
        }
        C_COPY => {
            fsx::invoke_verb(h, &sel, "copy");
        }
        C_PASTE => {
            if let Some(d) = w.tabs[w.cur].dir() {
                fsx::paste(h, &d);
            }
        }
        C_RENAME => begin_rename(w),
        C_SHARE => {
            if !fsx::invoke_verb(h, &sel, "Windows.ModernShare") {
                fsx::invoke_verb(h, &sel, "sendto");
            }
        }
        C_DELETE => {
            let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
            fsx::delete(h, &sel, shift);
        }
        C_SORT => sort_menu(w, Place::Point(below.x, below.y)),
        C_VIEW => view_menu(w, Place::Point(below.x, below.y)),
        C_MORE => more_menu(w, Place::Point(below.x, below.y)),
        C_DETAILS => {
            w.details_pane = !w.details_pane;
            layout_now(w);
        }
        _ => {}
    }
    let _ = bw;
    crate::invalidate(h);
}

fn client_to_screen(w: &Win, x: f32, y: f32) -> POINT {
    let s = crate::dpi_scale(w.hwnd);
    let mut p = POINT { x: (x * s) as i32, y: (y * s) as i32 };
    unsafe {
        let _ = ClientToScreen(w.hwnd, &mut p);
    }
    p
}

fn sort_menu(w: &mut Win, place: Place) {
    let t = &w.tabs[w.cur];
    if matches!(t.loc, Loc::Home | Loc::ThisPc) {
        return;
    }
    let (c, asc) = t.sort;
    let mut items: Vec<Item> = columns(t).iter().enumerate().map(|(k, col_)| Item::new(10 + k as u32, col_.label(false)).checked(*col_ == c)).collect();
    items.push(Item::sep());
    items.push(Item::new(1, "Ascending").checked(asc));
    items.push(Item::new(2, "Descending").checked(!asc));
    let cols = columns(t);
    let r = menu::show(w.hwnd, items, place);
    let t = &mut w.tabs[w.cur];
    match r {
        1 => t.sort.1 = true,
        2 => t.sort.1 = false,
        n if n >= 10 => {
            if let Some(cc) = cols.get((n - 10) as usize) {
                t.sort = (*cc, if *cc == Col::Date || *cc == Col::Size { false } else { true });
            }
        }
        _ => return,
    }
    sort_and_layout(w);
}

fn view_menu(w: &mut Win, place: Place) {
    let v = w.tabs[w.cur].view;
    let items = vec![
        Item::new(1, "Large icons").glyph(0xE8A9).checked(v == View::Large).accel("Ctrl+Shift+2"),
        Item::new(2, "Medium icons").glyph(0xF0E2).checked(v == View::Medium).accel("Ctrl+Shift+3"),
        Item::new(3, "Details").glyph(0xE8FD).checked(v == View::Details).accel("Ctrl+Shift+6"),
        Item::new(4, "Tiles").glyph(0xECA5).checked(v == View::Tiles).accel("Ctrl+Shift+7"),
        Item::sep(),
        Item::new(5, "Details pane").checked(w.details_pane).accel("Alt+Shift+P"),
        Item::sep(),
        Item::new(6, "File name extensions").checked(w.show_ext),
        Item::new(7, "Hidden items").checked(w.show_hidden),
    ];
    match menu::show(w.hwnd, items, place) {
        1 => set_view(w, View::Large),
        2 => set_view(w, View::Medium),
        3 => set_view(w, View::Details),
        4 => set_view(w, View::Tiles),
        5 => {
            w.details_pane = !w.details_pane;
            layout_now(w);
        }
        6 => {
            w.show_ext = !w.show_ext;
            set_explorer_pref("HideFileExt", if w.show_ext { 0 } else { 1 });
        }
        7 => {
            w.show_hidden = !w.show_hidden;
            set_explorer_pref("Hidden", if w.show_hidden { 1 } else { 2 });
            w.cache.clear();
            reload(w);
        }
        _ => {}
    }
    crate::invalidate(w.hwnd);
}

fn set_explorer_pref(name: &str, v: u32) {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), 0, KEY_SET_VALUE, &mut k).is_ok() {
            let _ = RegSetValueExW(k, &HSTRING::from(name), 0, REG_DWORD, Some(&v.to_le_bytes()));
            let _ = RegCloseKey(k);
        }
    }
}

fn more_menu(w: &mut Win, place: Place) {
    let is_dir = w.tabs[w.cur].dir();
    let hidden = cmd_layout(w).hidden;
    let mut items: Vec<Item> = vec![];
    for id in &hidden {
        let (label, g) = match *id {
            C_NEW => ("New folder", 0xE8F4),
            C_CUT => ("Cut", 0xE8C6),
            C_COPY => ("Copy", 0xE8C8),
            C_PASTE => ("Paste", 0xE77F),
            C_RENAME => ("Rename", 0xE8AC),
            C_SHARE => ("Share", 0xE72D),
            C_DELETE => ("Delete", 0xE74D),
            C_SORT => ("Sort", 0xE8CB),
            C_VIEW => ("View", 0xE8FD),
            _ => ("Details pane", 0xE90D),
        };
        let checked = *id == C_DETAILS && w.details_pane;
        items.push(Item::new(200 + *id as u32, label).glyph(g).disabled(!cmd_enabled(w, *id)).checked(checked));
    }
    if !items.is_empty() {
        items.push(Item::sep());
    }
    items.extend(vec![
        Item::new(1, "Select all").glyph(0xE8B3).accel("Ctrl+A"),
        Item::new(2, "Select none").glyph(0xE8E6),
        Item::new(3, "Invert selection").glyph(0xE746),
        Item::sep(),
        Item::new(4, "Open in Terminal").glyph(0xE756).disabled(is_dir.is_none()),
        Item::new(5, "Properties").glyph(0xE946).accel("Alt+Enter"),
        Item::new(6, "Options").glyph(0xE713),
    ]);
    let r = menu::show(w.hwnd, items, place);
    if r >= 200 {
        let id = (r - 200) as u8;
        match id {
            C_NEW => new_folder(w),
            C_SORT => sort_menu(w, place),
            C_VIEW => view_menu(w, place),
            _ => cmd(w, id),
        }
        return;
    }
    let t = &mut w.tabs[w.cur];
    match r {
        1 => t.sel.iter_mut().for_each(|s| *s = true),
        2 => t.clear_sel(),
        3 => t.sel.iter_mut().for_each(|s| *s = !*s),
        4 => {
            if let Some(d) = is_dir {
                crate::shell_exec("wt.exe", &format!("-d \"{}\"", d));
            }
        }
        5 => properties(w),
        6 => crate::shell_exec("rundll32.exe", "shell32.dll,Options_RunDLL 0"),
        _ => {}
    }
    crate::invalidate(w.hwnd);
}

fn properties(w: &mut Win) {
    let sel = w.tabs[w.cur].selected();
    if !sel.is_empty() {
        fsx::invoke_verb(w.hwnd, &sel, "properties");
    } else {
        let p = w.tabs[w.cur].loc.parsing();
        fsx::invoke_verb(w.hwnd, &[p], "properties");
    }
}

fn item_menu(w: &mut Win, pt: POINT) {
    let t = &w.tabs[w.cur];
    let paths = t.selected();
    if paths.is_empty() {
        return;
    }
    let entries: Vec<Entry> = t.order.iter().filter(|&&i| t.is_sel(i)).map(|&i| t.items[i].clone()).collect();
    let single = entries.len() == 1;
    let all_dirs = entries.iter().all(|e| e.dir);
    let fs = std::path::Path::new(&paths[0]).exists();
    let pinned = single && all_dirs && fsx::is_quick_pinned(&paths[0]);
    let mut items = vec![
        Item::new(101, "Cut").glyph(0xE8C6).tool(),
        Item::new(102, "Copy").glyph(0xE8C8).tool(),
    ];
    if single && fs {
        items.push(Item::new(103, "Rename").glyph(0xE8AC).tool());
    }
    items.push(Item::new(104, "Share").glyph(0xE72D).tool());
    items.push(Item::new(105, "Delete").glyph(0xE74D).tool());
    items.push(Item::new(1, "Open").glyph(0xE8E5).accel("Enter"));
    if all_dirs {
        items.push(Item::new(2, "Open in new tab").glyph(0xEC6C));
        items.push(Item::new(3, "Open in new window").glyph(0xE8A7));
        items.push(Item::new(4, if pinned { "Unpin from Quick access" } else { "Pin to Quick access" }).glyph(if pinned { 0xE77A } else { 0xE718 }));
    } else if single {
        items.push(Item::new(5, "Open with").glyph(0xE7AC));
    }
    if fs {
        items.push(Item::new(6, "Compress to ZIP file").glyph(0xF012));
        items.push(Item::new(7, "Copy as path").glyph(0xE62F).accel("Ctrl+Shift+C"));
    }
    items.push(Item::new(8, "Properties").glyph(0xE946).accel("Alt+Enter"));
    if all_dirs && single && fs {
        items.push(Item::sep());
        items.push(Item::new(9, "Open in Terminal").glyph(0xE756));
    }
    items.push(Item::sep());
    items.push(Item::new(10, "Show more options").glyph(0xE8A7).accel("Shift+F10"));
    let h = w.hwnd;
    match menu::show(h, items, Place::Point(pt.x, pt.y)) {
        101 => {
            fsx::invoke_verb(h, &paths, "cut");
        }
        102 => {
            fsx::invoke_verb(h, &paths, "copy");
        }
        103 => begin_rename(w),
        104 => {
            fsx::invoke_verb(h, &paths, "Windows.ModernShare");
        }
        105 => fsx::delete(h, &paths, false),
        1 => open_selection(w),
        2 => entries.iter().for_each(|e| new_tab(w, Loc::from_arg(&e.path), false)),
        3 => entries.iter().for_each(|e| open(Loc::from_arg(&e.path), None)),
        4 => {
            fsx::toggle_quick_pin(&paths[0]);
            fsx::invalidate_pins();
            for x in all_wins() {
                build_nav(x);
                crate::invalidate(x.hwnd);
            }
        }
        5 => {
            fsx::invoke_verb(h, &paths, "openas");
        }
        6 => compress(w, &paths),
        7 => fsx::copy_paths_text(h, &paths),
        8 => {
            fsx::invoke_verb(h, &paths, "properties");
        }
        9 => crate::shell_exec("wt.exe", &format!("-d \"{}\"", paths[0])),
        10 => {
            let r = fsx::classic_menu(h, &paths, pt, &mut w.cm2);
            if r.as_deref() == Some("rename") {
                begin_rename(w);
            }
        }
        _ => {}
    }
    crate::invalidate(h);
}

fn compress(w: &mut Win, paths: &[String]) {
    // the shell's own "Compressed (zipped) folder" Send To target
    let first = std::path::Path::new(&paths[0]);
    let parent = first.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let stem = first.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or("Archive".into());
    let mut zip = format!("{}\\{}.zip", parent, stem);
    let mut n = 2;
    while std::path::Path::new(&zip).exists() {
        zip = format!("{}\\{} ({}).zip", parent, stem, n);
        n += 1;
    }
    let list = paths.iter().map(|p| format!("'{}'", p.replace('\'', "''"))).collect::<Vec<_>>().join(",");
    let cmd = format!("-NoProfile -WindowStyle Hidden -Command Compress-Archive -LiteralPath {} -DestinationPath '{}'", list, zip.replace('\'', "''"));
    crate::shell_exec("powershell.exe", &cmd);
    w.tabs[w.cur].select_after = Some(zip);
}

fn background_menu(w: &mut Win, pt: POINT) {
    let dir = w.tabs[w.cur].dir();
    let mut items = vec![
        Item::new(1, "View").glyph(0xE8FD),
        Item::new(2, "Sort by").glyph(0xE8CB),
        Item::sep(),
        Item::new(3, "Refresh").glyph(0xE72C).accel("F5"),
    ];
    if dir.is_some() {
        items.push(Item::sep());
        items.push(Item::new(4, "Paste").glyph(0xE77F).disabled(!fsx::can_paste()).accel("Ctrl+V"));
        items.push(Item::new(5, "New folder").glyph(0xE8F4).accel("Ctrl+Shift+N"));
        items.push(Item::new(6, "New text document").glyph(0xE8A5));
        items.push(Item::sep());
        items.push(Item::new(7, "Open in Terminal").glyph(0xE756));
    }
    items.push(Item::new(8, "Properties").glyph(0xE946));
    if dir.is_some() {
        items.push(Item::sep());
        items.push(Item::new(9, "Show more options").glyph(0xE8A7).accel("Shift+F10"));
    }
    let h = w.hwnd;
    match menu::show(h, items, Place::Point(pt.x, pt.y)) {
        1 => view_menu(w, Place::Point(pt.x, pt.y)),
        2 => sort_menu(w, Place::Point(pt.x, pt.y)),
        3 => {
            w.cache.clear();
            reload(w);
        }
        4 => {
            if let Some(d) = &dir {
                fsx::paste(h, d);
            }
        }
        5 => new_folder(w),
        6 => new_text_file(w),
        7 => {
            if let Some(d) = &dir {
                crate::shell_exec("wt.exe", &format!("-d \"{}\"", d));
            }
        }
        8 => properties(w),
        9 => {
            if let Some(d) = &dir {
                fsx::classic_background_menu(h, d, pt, &mut w.cm2);
            }
        }
        _ => {}
    }
    crate::invalidate(h);
}

fn crumb_menu(w: &mut Win, k: usize) {
    let Some((_, loc)) = w.tabs[w.cur].crumbs.get(k).cloned() else { return };
    let subs: Vec<(String, Loc)> = match &loc {
        Loc::ThisPc => fsx::list_drives().into_iter().map(|d| (d.name, Loc::Dir(d.path))).collect(),
        Loc::Dir(p) => {
            let mut v: Vec<(String, Loc)> = fsx::list_dir(p, w.show_hidden).into_iter().filter(|e| e.dir).map(|e| (e.name, Loc::Dir(e.path))).collect();
            v.sort_by(|a, b| fsx::logical_cmp(&a.0, &b.0));
            v.truncate(60);
            v
        }
        _ => vec![],
    };
    if subs.is_empty() {
        return;
    }
    let next = w.tabs[w.cur].crumbs.get(k + 1).map(|c| c.1.clone());
    let items: Vec<Item> = subs.iter().enumerate().map(|(i, (n, l))| Item::new(i as u32 + 1, n).checked(Some(l) == next.as_ref())).collect();
    let hx = w.crumb_hits.iter().find(|c| c.2 == Hit::CrumbMenu(k)).map(|c| c.0).unwrap_or(201.0);
    let pt = client_to_screen(w, hx, ADDR_Y + 42.0);
    let r = menu::show(w.hwnd, items, Place::Point(pt.x, pt.y));
    if r > 0 {
        let l = subs[(r - 1) as usize].1.clone();
        navigate(w, l, true);
    }
}

fn root_menu(w: &mut Win) {
    let pt = client_to_screen(w, 230.0, ADDR_Y + 42.0);
    let mut locs: Vec<(String, Loc)> = vec![("Home".into(), Loc::Home), ("This PC".into(), Loc::ThisPc)];
    for p in fsx::quick_access() {
        let n = std::path::Path::new(&p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or(p.clone());
        locs.push((n, Loc::Dir(p)));
    }
    let items: Vec<Item> = locs.iter().enumerate().map(|(i, (n, _))| Item::new(i as u32 + 1, n)).collect();
    let r = menu::show(w.hwnd, items, Place::Point(pt.x, pt.y));
    if r > 0 {
        let l = locs[(r - 1) as usize].1.clone();
        navigate(w, l, true);
    }
}

fn nav_menu(w: &mut Win, i: usize, pt: POINT) {
    let Some(loc) = w.nav.get(i).and_then(|n| n.loc.clone()) else { return };
    let pinned = w.nav[i].pinned;
    let mut items = vec![Item::new(1, "Open in new tab").glyph(0xEC6C), Item::new(2, "Open in new window").glyph(0xE8A7)];
    if let Loc::Dir(p) = &loc {
        items.push(Item::new(3, if pinned { "Unpin from Quick access" } else { "Pin to Quick access" }).glyph(if pinned { 0xE77A } else { 0xE718 }));
        items.push(Item::new(4, "Open in Terminal").glyph(0xE756));
        let _ = p;
    }
    items.push(Item::new(5, "Properties").glyph(0xE946));
    match menu::show(w.hwnd, items, Place::Point(pt.x, pt.y)) {
        1 => new_tab(w, loc, false),
        2 => open(loc, None),
        3 => {
            if let Loc::Dir(p) = &loc {
                fsx::toggle_quick_pin(p);
                fsx::invalidate_pins();
                for x in all_wins() {
                    build_nav(x);
                    crate::invalidate(x.hwnd);
                }
            }
        }
        4 => {
            if let Loc::Dir(p) = &loc {
                crate::shell_exec("wt.exe", &format!("-d \"{}\"", p));
            }
        }
        5 => {
            fsx::invoke_verb(w.hwnd, &[loc.parsing()], "properties");
        }
        _ => {}
    }
}

fn all_wins() -> Vec<&'static mut Win> {
    unsafe { WINS.iter_mut().map(|b| &mut **(b as *mut Box<Win>)).collect() }
}

// ------------------------------------------------------------------ selection

fn select_only(t: &mut Tab, pos: usize) {
    t.clear_sel();
    let Some(i) = t.at(pos) else { return };
    t.sel[i] = true;
    t.focus = Some(pos);
    t.anchor = Some(pos);
}

fn move_focus(w: &mut Win, delta: i64, extend: bool) {
    let t = &mut w.tabs[w.cur];
    let n = t.order.len();
    if n == 0 {
        return;
    }
    let cur = t.focus.map(|f| f as i64).unwrap_or(-1);
    let next = if cur < 0 { 0 } else { (cur + delta).clamp(0, n as i64 - 1) } as usize;
    if extend {
        let a = t.anchor.unwrap_or(next);
        t.clear_sel();
        for p in a.min(next)..=a.max(next) {
            if let Some(i) = t.at(p) {
                t.sel[i] = true;
            }
        }
        t.focus = Some(next);
    } else {
        select_only(t, next);
    }
    ensure_visible(w, next);
    crate::invalidate(w.hwnd);
}

fn band_select(w: &mut Win) {
    let Some(b) = w.band else { return };
    let (x0, x1) = (b[0].min(b[2]), b[0].max(b[2]));
    let (y0, y1) = (b[1].min(b[3]), b[1].max(b[3]));
    let t = &mut w.tabs[w.cur];
    let base = &w.band_base;
    for (pos, r) in t.rects.iter().enumerate() {
        let Some(i) = t.at(pos) else { continue };
        let hitr = r[2] > 0.0 && r[0] < x1 && r[0] + r[2] > x0 && r[1] < y1 && r[1] + r[3] > y0;
        t.sel[i] = base.get(i).copied().unwrap_or(false) ^ hitr;
    }
}

fn typeahead(w: &mut Win, ch: char) {
    let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
    if now.wrapping_sub(w.typeahead.1) > 1000 {
        w.typeahead.0.clear();
    }
    w.typeahead.1 = now;
    w.typeahead.0.extend(ch.to_lowercase());
    let q = w.typeahead.0.clone();
    let t = &w.tabs[w.cur];
    let n = t.order.len();
    if n == 0 {
        return;
    }
    let start = if q.chars().count() == 1 { t.focus.map(|f| f + 1).unwrap_or(0) } else { t.focus.unwrap_or(0) };
    for k in 0..n {
        let pos = (start + k) % n;
        if t.at(pos).map_or(false, |i| t.items[i].name.to_lowercase().starts_with(&q)) {
            let t = &mut w.tabs[w.cur];
            select_only(t, pos);
            ensure_visible(w, pos);
            crate::invalidate(w.hwnd);
            return;
        }
    }
}

// ------------------------------------------------------------------ drag and drop target

fn drop_resolve(h: HWND, pt: POINT) -> Option<String> {
    let w = win(h)?;
    let mut p = pt;
    unsafe {
        let _ = ScreenToClient(h, &mut p);
    }
    let s = crate::dpi_scale(h);
    let (x, y) = (p.x as f32 / s, p.y as f32 / s);
    match hit(w, x, y) {
        Hit::Item(pos) => {
            let t = &w.tabs[w.cur];
            let e = &t.items[t.at(pos)?];
            if e.dir || matches!(e.ext.as_str(), ".zip" | ".exe" | ".lnk" | ".bat" | ".cmd") {
                Some(e.path.clone())
            } else {
                t.dir()
            }
        }
        Hit::Nav(i) => match &w.nav.get(i)?.loc {
            Some(Loc::Dir(p)) => Some(p.clone()),
            Some(Loc::Shell(p)) => Some(p.clone()),
            _ => None,
        },
        Hit::Crumb(k) => match &w.tabs[w.cur].crumbs.get(k)?.1 {
            Loc::Dir(p) => Some(p.clone()),
            _ => None,
        },
        Hit::Blank | Hit::Header(_) | Hit::Group(_) => w.tabs[w.cur].dir(),
        _ => None,
    }
}

// ------------------------------------------------------------------ messages

fn on_loaded(w: &mut Win, gen: u64, items: Vec<Entry>) {
    let Some(ti) = w.tabs.iter().position(|t| t.gen == gen) else { return };
    let prev_cur = w.cur;
    w.cur = ti;
    {
        let t = &mut w.tabs[ti];
        let keep_sel: std::collections::HashSet<String> = if t.keep { t.selected().into_iter().collect() } else { Default::default() };
        let focus_path = if t.keep { t.focus.and_then(|f| t.order.get(f)).map(|&i| t.items[i].path.clone()) } else { None };
        // keep icons we already resolved
        let mut old_icons: HashMap<String, (i32, u8)> = HashMap::new();
        if t.keep || !t.items.is_empty() {
            for e in &t.items {
                if e.icon >= 0 || e.thumb == 2 {
                    old_icons.insert(e.path.clone(), (e.icon, if e.thumb == 2 { 2 } else { 0 }));
                }
            }
        }
        t.items = items;
        for e in t.items.iter_mut() {
            if let Some(&(ic, th)) = old_icons.get(&e.path) {
                e.icon = ic;
                e.thumb = th;
            }
        }
        t.sel = vec![false; t.items.len()];
        t.loading = false;
        sort_tab(t);
        let n = t.order.len();
        t.focus = t.focus.filter(|&f| f < n);
        t.anchor = t.anchor.filter(|&a| a < n);
        for (pos, &i) in t.order.iter().enumerate() {
            if keep_sel.contains(&t.items[i].path) {
                t.sel[i] = true;
            }
            if focus_path.as_deref() == Some(t.items[i].path.as_str()) {
                t.focus = Some(pos);
            }
        }
        if let Loc::Dir(p) = &t.loc {
            let p = p.clone();
            w.cache.retain(|(k, _)| !k.eq_ignore_ascii_case(&p));
            w.cache.insert(0, (p, w.tabs[ti].items.clone()));
            w.cache.truncate(6);
        }
    }
    layout_now(w);
    let t = &mut w.tabs[ti];
    if let Some(sel) = t.select_after.take() {
        if let Some(pos) = t.order.iter().position(|&i| t.items[i].path.eq_ignore_ascii_case(&sel)) {
            select_only(t, pos);
            ensure_visible(w, pos);
        }
    }
    let t = &mut w.tabs[ti];
    if let Some(rn) = t.rename_after.take() {
        if t.order.iter().any(|&i| t.items[i].path.eq_ignore_ascii_case(&rn)) && ti == prev_cur {
            begin_rename(w);
        }
    }
    w.cur = prev_cur;
    layout_now(w);
    crate::invalidate(w.hwnd);
}

fn on_search_tick(w: &mut Win) {
    let mut any = false;
    for ti in 0..w.tabs.len() {
        let t = &mut w.tabs[ti];
        let Some(s) = &mut t.search else { continue };
        let done = s.done.load(std::sync::atomic::Ordering::SeqCst);
        let new: Vec<Entry> = {
            let r = s.results.lock().unwrap();
            r[s.taken..].to_vec()
        };
        s.taken += new.len();
        if !new.is_empty() {
            let base = t.items.len();
            t.items.extend(new);
            t.sel.resize(t.items.len(), false);
            t.order.extend(base..t.items.len());
        }
        if done {
            t.loading = false;
            if t.sort != (Col::Name, true) {
                sort_tab(t);
            }
        } else {
            any = true;
        }
    }
    if !any {
        unsafe {
            let _ = KillTimer(w.hwnd, TIMER_SEARCH);
        }
    }
    layout_now(w);
    crate::invalidate(w.hwnd);
}

fn on_icon(w: &mut Win, r: fsx::IconRes) {
    let Some(t) = w.tabs.iter_mut().find(|t| t.gen == r.gen) else {
        if r.thumb != 0 {
            unsafe {
                let _ = DeleteObject(HBITMAP(r.thumb as _));
            }
        }
        return;
    };
    let Some(e) = t.items.get_mut(r.idx) else { return };
    if r.is_thumb {
        if r.thumb != 0 {
            let b = crate::gfx::from_hbitmap(HBITMAP(r.thumb as _));
            unsafe {
                let _ = DeleteObject(HBITMAP(r.thumb as _));
            }
            e.thumb = if b.is_some() { 2 } else { 3 };
            if w.thumbs.len() > 600 {
                w.thumbs.clear();
                if let Some(c) = w.canvas.as_mut() {
                    c.forget_all();
                }
            }
            w.thumbs.insert(e.path.clone(), b);
        } else {
            e.thumb = 3;
        }
    } else {
        e.icon = r.icon;
    }
    crate::invalidate(w.hwnd);
}

fn key_down(w: &mut Win, vk: VIRTUAL_KEY) -> bool {
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
    let alt = unsafe { GetKeyState(VK_MENU.0 as i32) < 0 };
    let cols = w.tabs[w.cur].grid_cols.max(1) as i64;
    let grid = !matches!(section_view(&w.tabs[w.cur], w.tabs[w.cur].focus.unwrap_or(0)), View::Details);
    match vk {
        VK_LEFT if alt => go_back(w),
        VK_RIGHT if alt => go_fwd(w),
        VK_UP if alt => go_up(w),
        VK_BACK => go_back(w),
        VK_UP => move_focus(w, if grid { -cols } else { -1 }, shift),
        VK_DOWN => move_focus(w, if grid { cols } else { 1 }, shift),
        VK_LEFT if grid => move_focus(w, -1, shift),
        VK_RIGHT if grid => move_focus(w, 1, shift),
        VK_HOME => move_focus(w, -1_000_000, shift),
        VK_END => move_focus(w, 1_000_000, shift),
        VK_PRIOR | VK_NEXT => {
            let rows = (content_rect(w)[3] / ROW_H) as i64;
            let d = if grid { rows / 3 * cols } else { rows.max(1) };
            move_focus(w, if vk == VK_PRIOR { -d } else { d }, shift);
        }
        VK_RETURN if alt => properties(w),
        VK_RETURN => open_selection(w),
        VK_F2 => begin_rename(w),
        VK_F5 => {
            w.cache.clear();
            reload(w);
        }
        VK_DELETE => {
            let sel = w.tabs[w.cur].selected();
            if !sel.is_empty() {
                fsx::delete(w.hwnd, &sel, shift);
            }
        }
        VK_F3 => focus_search(w),
        VK_F4 if alt => return false, // Alt+F4 closes the window
        VK_F4 | VK_L if vk == VK_F4 || ctrl => show_address(w),
        VK_D if alt => show_address(w),
        VK_E | VK_F if ctrl => focus_search(w),
        VK_A if ctrl => {
            w.tabs[w.cur].sel.iter_mut().for_each(|s| *s = true);
        }
        VK_C if ctrl && shift => fsx::copy_paths_text(w.hwnd, &w.tabs[w.cur].selected()),
        VK_C if ctrl => cmd(w, C_COPY),
        VK_X if ctrl => cmd(w, C_CUT),
        VK_V if ctrl => cmd(w, C_PASTE),
        VK_N if ctrl && shift => new_folder(w),
        VK_N if ctrl => {
            let l = w.tabs[w.cur].loc.clone();
            open(l, None);
        }
        VK_T if ctrl => new_tab(w, Loc::Home, true),
        VK_W if ctrl => close_tab(w, w.cur),
        VK_TAB if ctrl => {
            let n = w.tabs.len();
            let i = if shift { (w.cur + n - 1) % n } else { (w.cur + 1) % n };
            switch_tab(w, i);
        }
        VK_P if alt && shift => {
            w.details_pane = !w.details_pane;
            layout_now(w);
        }
        VK_2 | VK_3 | VK_6 | VK_7 if ctrl && shift => set_view(
            w,
            match vk {
                VK_2 => View::Large,
                VK_3 => View::Medium,
                VK_6 => View::Details,
                _ => View::Tiles,
            },
        ),
        VK_F10 if shift => context_key(w),
        VK_APPS => context_key(w),
        VK_ESCAPE => {
            w.tabs[w.cur].clear_sel();
        }
        _ => return false,
    }
    crate::invalidate(w.hwnd);
    true
}

fn context_key(w: &mut Win) {
    let t = &w.tabs[w.cur];
    let pos = t.focus_sel();
    let pt = match pos.and_then(|p| item_rect_client(w, p)) {
        Some(r) => client_to_screen(w, r[0] + 40.0, r[1] + r[3]),
        None => {
            let cr = content_rect(w);
            client_to_screen(w, cr[0] + 40.0, cr[1] + 40.0)
        }
    };
    if pos.is_some() {
        item_menu(w, pt);
    } else {
        background_menu(w, pt);
    }
}

fn focus_search(w: &mut Win) {
    let q = match &w.tabs[w.cur].loc {
        Loc::Search(_, q) => q.clone(),
        _ => String::new(),
    };
    show_edit(w, E_SEARCH, &q, None);
}

fn show_address(w: &mut Win) {
    let t = &w.tabs[w.cur];
    let text = match &t.loc {
        Loc::Dir(p) => p.clone(),
        Loc::Home => "Home".into(),
        Loc::ThisPc => "This PC".into(),
        Loc::Shell(p) if fsx::is_remote(p) => p.clone(),
        Loc::Shell(p) => fsx::display_name(p),
        Loc::Search(b, _) => b.parsing(),
    };
    show_edit(w, E_ADDR, &text, None);
}

fn click(w: &mut Win, hit_: Hit, x: f32, y: f32, ctrl: bool, shift: bool) {
    let h = w.hwnd;
    match hit_ {
        Hit::Tab(i) => switch_tab(w, i),
        Hit::TabClose(i) => close_tab(w, i),
        Hit::NewTab => new_tab(w, Loc::Home, true),
        Hit::Back => go_back(w),
        Hit::Fwd => go_fwd(w),
        Hit::Up => go_up(w),
        Hit::Refresh => {
            w.cache.clear();
            reload(w);
        }
        Hit::Crumb(k) => {
            if let Some((_, l)) = w.tabs[w.cur].crumbs.get(k).cloned() {
                if l != w.tabs[w.cur].loc {
                    navigate(w, l, true);
                } else {
                    show_address(w);
                }
            }
        }
        Hit::CrumbMenu(k) => crumb_menu(w, k),
        Hit::CrumbRoot => root_menu(w),
        Hit::AddrBlank => show_address(w),
        Hit::Search => focus_search(w),
        Hit::Cmd(id) => cmd(w, id),
        Hit::Nav(i) => {
            if let Some(l) = w.nav.get(i).and_then(|n| n.loc.clone()) {
                if ctrl {
                    new_tab(w, l, false);
                } else {
                    navigate(w, l, true);
                }
            }
        }
        Hit::NavExpand(_) => {
            w.pc_expanded = !w.pc_expanded;
            build_nav(w);
        }
        Hit::Header(c) => {
            let t = &mut w.tabs[w.cur];
            if matches!(t.loc, Loc::Home | Loc::ThisPc) {
                return;
            }
            t.sort = if t.sort.0 == c { (c, !t.sort.1) } else { (c, !(c == Col::Date || c == Col::Size)) };
            sort_and_layout(w);
        }
        Hit::Group(k) => {
            let t = &mut w.tabs[w.cur];
            if let Some(s) = t.sections.get(k) {
                let title = s.title.clone();
                if let Some(i) = t.collapsed.iter().position(|c| c == &title) {
                    t.collapsed.remove(i);
                } else {
                    t.collapsed.push(title);
                }
                layout_now(w);
            }
        }
        Hit::ViewBtn(k) => set_view(w, if k == 0 { View::Details } else { View::Large }),
        Hit::Item(pos) => {
            let t = &mut w.tabs[w.cur];
            let Some(i) = t.at(pos) else { return };
            let was_sel = t.sel[i];
            if shift {
                let a = t.anchor.unwrap_or(pos);
                if !ctrl {
                    t.clear_sel();
                }
                for p in a.min(pos)..=a.max(pos) {
                    if let Some(ii) = t.at(p) {
                        t.sel[ii] = true;
                    }
                }
                t.focus = Some(pos);
            } else if ctrl {
                t.sel[i] = !t.sel[i];
                t.focus = Some(pos);
                t.anchor = Some(pos);
            } else if !was_sel {
                select_only(t, pos);
            }
            crate::invalidate(h);
            paint(w);
            // drag out, or (on a plain click of a selected item) narrow the selection
            let s = crate::dpi_scale(h);
            let mut sp = POINT { x: (x * s) as i32, y: (y * s) as i32 };
            unsafe {
                let _ = ClientToScreen(h, &mut sp);
                if waiting("dragdetect", || DragDetect(h, sp)).as_bool() {
                    let paths = w.tabs[w.cur].selected();
                    if !paths.is_empty() {
                        fsx::drag_out(h, &paths);
                    }
                } else if !shift && !ctrl && was_sel {
                    select_only(&mut w.tabs[w.cur], pos);
                }
            }
        }
        Hit::Blank => {
            let cr = content_rect(w);
            let t = &mut w.tabs[w.cur];
            if !ctrl {
                t.clear_sel();
            }
            let (lx, ly) = (x - cr[0], y - cr[1] + t.scroll);
            w.band_base = t.sel.clone();
            w.band = Some([lx, ly, lx, ly]);
            unsafe {
                SetCapture(h);
            }
        }
        Hit::Scroll => {
            let cr = content_rect(w);
            let t = &mut w.tabs[w.cur];
            let track = cr[3] - 8.0;
            let th = (track * cr[3] / t.content_h).max(28.0);
            let ty = cr[1] + 4.0 + (t.scroll / (t.content_h - cr[3])) * (track - th);
            if y < ty || y > ty + th {
                // jump so the thumb centres on the click
                let f = ((y - cr[1] - 4.0 - th / 2.0) / (track - th)).clamp(0.0, 1.0);
                t.scroll = f * (t.content_h - cr[3]);
            }
            w.scroll_drag = Some((y, w.tabs[w.cur].scroll));
            unsafe {
                SetCapture(h);
            }
        }
        Hit::HeaderSplit(c) => {
            w.col_drag = Some((c, x, w.col_w[&c]));
            unsafe {
                SetCapture(h);
            }
        }
        Hit::NavSplit => {
            w.nav_drag = Some((x, w.nav_w));
            unsafe {
                SetCapture(h);
            }
        }
        _ => {}
    }
    crate::invalidate(h);
}

fn drag_move(w: &mut Win, x: f32, y: f32) -> bool {
    if let Some((c, x0, w0)) = w.col_drag {
        w.col_w.insert(c, (w0 + x - x0).max(50.0));
        layout_now(w);
        crate::invalidate(w.hwnd);
        return true;
    }
    if let Some((x0, w0)) = w.nav_drag {
        w.nav_w = (w0 + x - x0).clamp(120.0, 480.0);
        layout_now(w);
        crate::invalidate(w.hwnd);
        return true;
    }
    if let Some((y0, s0)) = w.scroll_drag {
        let cr = content_rect(w);
        let t = &mut w.tabs[w.cur];
        let track = cr[3] - 8.0;
        let th = (track * cr[3] / t.content_h).max(28.0);
        let max = (t.content_h - cr[3]).max(0.0);
        t.scroll = (s0 + (y - y0) / (track - th).max(1.0) * max).clamp(0.0, max);
        place_edits(w);
        crate::invalidate(w.hwnd);
        return true;
    }
    if let Some(b) = w.band {
        let cr = content_rect(w);
        let t = &mut w.tabs[w.cur];
        // auto-scroll at the edges
        let max = (t.content_h - cr[3]).max(0.0);
        if y > cr[1] + cr[3] {
            t.scroll = (t.scroll + 20.0).min(max);
        } else if y < cr[1] + if plain_details(t) { HDR_H } else { 0.0 } {
            t.scroll = (t.scroll - 20.0).max(0.0);
        }
        let (lx, ly) = ((x - cr[0]).clamp(0.0, cr[2]), (y - cr[1] + t.scroll).clamp(0.0, t.content_h));
        w.band = Some([b[0], b[1], lx, ly]);
        band_select(w);
        crate::invalidate(w.hwnd);
        return true;
    }
    false
}

fn end_drag(w: &mut Win) {
    let had = w.band.is_some() || w.col_drag.is_some() || w.scroll_drag.is_some() || w.nav_drag.is_some();
    w.band = None;
    w.col_drag = None;
    w.scroll_drag = None;
    w.nav_drag = None;
    if had {
        unsafe {
            let _ = ReleaseCapture();
        }
        crate::invalidate(w.hwnd);
    }
}

/// Windows throws away messages still queued for a window that is going: free what they carry.
fn drain(h: HWND) {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, h, fsx::WM_FS_DONE, fsx::WM_FS_DONE, PM_REMOVE).as_bool() {
            drop(Box::from_raw(m.lParam.0 as *mut (Vec<Entry>, Option<String>)));
        }
        while PeekMessageW(&mut m, h, fsx::WM_FS_ICON, fsx::WM_FS_ICON, PM_REMOVE).as_bool() {
            let r = Box::from_raw(m.lParam.0 as *mut fsx::IconRes);
            if r.thumb != 0 {
                let _ = DeleteObject(HBITMAP(r.thumb as _));
            }
        }
        while PeekMessageW(&mut m, h, crate::copy::WM_COPY_FALLBACK, crate::copy::WM_COPY_FALLBACK, PM_REMOVE).as_bool() {
            // the copy must still happen, just without this window as its owner
            let b = Box::from_raw(m.lParam.0 as *mut crate::copy::Request);
            fsx::shell_copy_move(HWND::default(), &b.0, &b.1, false);
        }
    }
}

fn destroy(h: HWND) {
    unsafe {
        let _ = RevokeDragDrop(h);
        drain(h);
        if let Some(pos) = WINS.iter().position(|w| w.hwnd == h) {
            let w = WINS.remove(pos);
            fsx::unwatch(w.watch_id);
            if !w.edit_font.is_invalid() {
                let _ = DeleteObject(w.edit_font);
            }
            if !w.edit_brush.is_invalid() {
                let _ = DeleteObject(w.edit_brush);
            }
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            CLOSED.push(w);
            crate::log(&format!("files: closed; open {} kept {} waits {:?}", WINS.len(), CLOSED.len(), WAITS));
        }
        if WINS.is_empty() {
            fsx::release_caches();
            if STANDALONE && !RESIDENT {
                PostQuitMessage(0);
            } else {
                crate::trim_memory();
            }
        }
    }
}

/// A bug in the file manager must never take the taskbar down with it: a panic closes
/// just this window.
unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    RUNNING.push(h.0 as isize);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| proc_inner(h, msg, wp, lp)));
    RUNNING.pop();
    if !CLOSED.is_empty() {
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut CLOSED).into_iter().partition(|w| RUNNING.contains(&(w.hwnd.0 as isize)));
        CLOSED = keep;
        let any = !gone.is_empty();
        drop(gone);
        if any && WINS.is_empty() {
            crate::trim_memory();
        }
    }
    match r {
        Ok(r) => r,
        Err(_) => {
            crate::log(&format!("files: panic in message {:#x}; closing window", msg));
            if msg != WM_DESTROY && msg != WM_NCDESTROY {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            DefWindowProcW(h, msg, wp, lp)
        }
    }
}

unsafe fn proc_inner(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(w) = win(h) else { return DefWindowProcW(h, msg, wp, lp) };
    if let Some(cm) = w.cm2.clone() {
        if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
            if cm.HandleMenuMsg(msg, wp, lp).is_ok() {
                return LRESULT(0);
            }
        }
    }
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => {
            let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
            let top = p.rgrc[0].top;
            let r = DefWindowProcW(h, msg, wp, lp);
            p.rgrc[0].top = top;
            if IsZoomed(h).as_bool() {
                let dpi = GetDpiForWindow(h);
                p.rgrc[0].top += GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
            }
            r
        }
        WM_NCHITTEST => {
            let r = DefWindowProcW(h, msg, wp, lp);
            if r.0 as u32 != HTCLIENT {
                return r;
            }
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(h, &mut pt);
            let s = crate::dpi_scale(h);
            let (x, y) = (pt.x as f32 / s, pt.y as f32 / s);
            if !IsZoomed(h).as_bool() && pt.y < (5.0 * s) as i32 {
                let (cw, _) = size(w);
                return LRESULT(if x < 12.0 { HTTOPLEFT } else if x > cw - 12.0 { HTTOPRIGHT } else { HTTOP } as isize);
            }
            match hit(w, x, y) {
                Hit::Caption => LRESULT(HTCAPTION as isize),
                Hit::Min => LRESULT(HTMINBUTTON as isize),
                Hit::Max => LRESULT(HTMAXBUTTON as isize),
                Hit::Close => LRESULT(HTCLOSE as isize),
                _ => LRESULT(HTCLIENT as isize),
            }
        }
        WM_NCMOUSEMOVE => {
            let hv = match wp.0 as u32 {
                HTMINBUTTON => Hit::Min,
                HTMAXBUTTON => Hit::Max,
                HTCLOSE => Hit::Close,
                _ => Hit::None,
            };
            if hv != w.hover {
                w.hover = hv;
                crate::invalidate(h);
            }
            if !w.nc_track {
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                w.nc_track = true;
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_NCMOUSELEAVE => {
            w.nc_track = false;
            if matches!(w.hover, Hit::Min | Hit::Max | Hit::Close) {
                w.hover = Hit::None;
                w.press = Hit::None;
                crate::invalidate(h);
            }
            LRESULT(0)
        }
        WM_NCLBUTTONDOWN if matches!(wp.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) => {
            w.press = w.hover;
            crate::invalidate(h);
            LRESULT(0)
        }
        WM_NCLBUTTONUP if matches!(wp.0 as u32, HTMINBUTTON | HTMAXBUTTON | HTCLOSE) => {
            let pressed = w.press;
            w.press = Hit::None;
            match (wp.0 as u32, pressed) {
                (HTMINBUTTON, Hit::Min) => crate::wm::minimize_and_activate_next(h),
                (HTMAXBUTTON, Hit::Max) => {
                    let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                }
                (HTCLOSE, Hit::Close) => {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
            crate::invalidate(h);
            LRESULT(0)
        }
        WM_NCRBUTTONUP if wp.0 as u32 == HTCAPTION => DefWindowProcW(h, msg, wp, lp),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            paint(w);
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            if let Some(c) = w.canvas.as_mut() {
                c.resize();
            }
            update_dims(w);
            layout_now(w);
            let _ = InvalidateRect(h, None, false);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            rescale(w);
            LRESULT(0)
        }
        WM_LOOK => {
            rescale(w);
            crate::invalidate(h);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp.0 as *mut MINMAXINFO);
            let s = crate::dpi_scale(h);
            // with large text the smallest size could outgrow a small screen
            let (sw, sh) = (GetSystemMetrics(SM_CXMAXIMIZED), GetSystemMetrics(SM_CYMAXIMIZED));
            mm.ptMinTrackSize = POINT { x: ((340.0 * s) as i32).min(sw), y: ((260.0 * s) as i32).min(sh) };
            LRESULT(0)
        }
        WM_ACTIVATE => {
            w.focused = (wp.0 & 0xFFFF) as u32 != WA_INACTIVE;
            if w.focused && !w.edit_visible.iter().any(|&v| v) {
                let _ = SetFocus(h);
            }
            crate::invalidate(h);
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_MOUSEMOVE => {
            let (x, y) = crate::mouse_dip(h, lp);
            if drag_move(w, x, y) {
                return LRESULT(0);
            }
            let hv = hit(w, x, y);
            if hv != w.hover {
                w.hover = hv;
                crate::track_leave(h);
                crate::invalidate(h);
            }
            let cur = match hv {
                Hit::HeaderSplit(_) | Hit::NavSplit => IDC_SIZEWE,
                _ => IDC_ARROW,
            };
            if let Ok(c) = LoadCursorW(None, cur) {
                SetCursor(c);
            }
            LRESULT(0)
        }
        WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 == HTCLIENT => LRESULT(1),
        WM_MOUSELEAVE => {
            if !matches!(w.hover, Hit::Min | Hit::Max | Hit::Close) {
                w.hover = Hit::None;
                crate::invalidate(h);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if GetFocus() != h {
                let _ = SetFocus(h);
            }
            let (x, y) = crate::mouse_dip(h, lp);
            let ctrl = wp.0 & 0x8 != 0;
            let shift = wp.0 & 0x4 != 0;
            let ht = hit(w, x, y);
            w.press = ht;
            click(w, ht, x, y, ctrl, shift);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            w.press = Hit::None;
            end_drag(w);
            crate::invalidate(h);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = crate::mouse_dip(h, lp);
            match hit(w, x, y) {
                Hit::Item(pos) => open_pos(w, pos, false),
                Hit::Caption => {
                    let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                }
                Hit::Blank if false => {}
                Hit::HeaderSplit(c) => {
                    // auto-size the column to its longest text
                    let t = &w.tabs[w.cur];
                    let mut m: f32 = 60.0;
                    for &i in t.order.iter().take(2000) {
                        let e = &t.items[i];
                        let s = match c {
                            Col::Name => e.name.clone(),
                            Col::Date => fsx::fmt_date(e.mtime),
                            Col::Type => fsx::type_name(e),
                            Col::Size => fsx::fmt_kb(e.size),
                            Col::Folder => e.folder.clone(),
                        };
                        m = m.max(crate::gfx::measure(&s, crate::gfx::TEXT_FONT, 12.0, 400).0);
                    }
                    w.col_w.insert(c, m + if c == Col::Name { 52.0 } else { 26.0 });
                    layout_now(w);
                }
                Hit::Tab(_) | Hit::NewTab => {}
                _ => {}
            }
            crate::invalidate(h);
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let (x, y) = crate::mouse_dip(h, lp);
            match hit(w, x, y) {
                Hit::Tab(i) | Hit::TabClose(i) => close_tab(w, i),
                Hit::Item(pos) => open_pos(w, pos, true),
                Hit::Nav(i) => {
                    if let Some(l) = w.nav.get(i).and_then(|n| n.loc.clone()) {
                        new_tab(w, l, false);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_XBUTTONUP => {
            if (wp.0 >> 16) & 0xFFFF == 1 {
                go_back(w);
            } else {
                go_fwd(w);
            }
            LRESULT(1)
        }
        WM_RBUTTONUP => {
            let (x, y) = crate::mouse_dip(h, lp);
            let mut sp = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ClientToScreen(h, &mut sp);
            match hit(w, x, y) {
                Hit::Item(pos) => {
                    let t = &mut w.tabs[w.cur];
                    let Some(i) = t.at(pos) else { return LRESULT(0) };
                    if !t.sel[i] {
                        select_only(t, pos);
                    }
                    t.focus = Some(pos);
                    paint(w);
                    item_menu(w, sp);
                }
                Hit::Blank | Hit::Header(_) | Hit::Group(_) => {
                    if wp.0 & 0x8 == 0 {
                        w.tabs[w.cur].clear_sel();
                    }
                    paint(w);
                    background_menu(w, sp);
                }
                Hit::Nav(i) => nav_menu(w, i, sp),
                Hit::Tab(i) | Hit::TabClose(i) => {
                    let items = vec![Item::new(1, "New tab").glyph(0xE710).accel("Ctrl+T"), Item::new(2, "Close tab").glyph(0xE8BB).accel("Ctrl+W"), Item::new(3, "Close other tabs").disabled(w.tabs.len() < 2), Item::new(4, "Open in new window").glyph(0xE8A7)];
                    match menu::show(h, items, Place::Point(sp.x, sp.y)) {
                        1 => new_tab(w, Loc::Home, true),
                        2 => close_tab(w, i),
                        3 if i < w.tabs.len() => {
                            let keep = w.tabs.remove(i);
                            w.tabs.clear();
                            w.tabs.push(keep);
                            switch_tab(w, 0);
                        }
                        4 if i < w.tabs.len() => {
                            let l = w.tabs[i].loc.clone();
                            open(l, None);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            crate::invalidate(h);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            let ctrl = wp.0 & 0x8 != 0;
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(h, &mut pt);
            let s = crate::dpi_scale(h);
            let (x, _y) = (pt.x as f32 / s, pt.y as f32 / s);
            if ctrl {
                let order = [View::Details, View::Tiles, View::Medium, View::Large];
                let cur = order.iter().position(|v| *v == w.tabs[w.cur].view).unwrap_or(0);
                let next = if delta > 0.0 { (cur + 1).min(3) } else { cur.saturating_sub(1) };
                set_view(w, order[next]);
                return LRESULT(0);
            }
            let step = -delta / 120.0 * 3.0 * ROW_H;
            if x < w.nav_w {
                let (_, ch) = size(w);
                let max = (w.nav.len() as f32 * 32.0 + 12.0 - (ch - TOP - STATUS_H)).max(0.0);
                w.nav_scroll = (w.nav_scroll + step).clamp(0.0, max);
            } else {
                let cr = content_rect(w);
                let t = &mut w.tabs[w.cur];
                let max = (t.content_h - cr[3]).max(0.0);
                t.scroll = (t.scroll + step).clamp(0.0, max);
                place_edits(w);
            }
            let hv = hit(w, x, _y);
            w.hover = hv;
            crate::invalidate(h);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if key_down(w, VIRTUAL_KEY(wp.0 as u16)) {
                return LRESULT(0);
            }
            DefWindowProcW(h, msg, wp, lp)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wp.0 as u32) {
                if !ch.is_control() && GetKeyState(VK_CONTROL.0 as i32) >= 0 {
                    typeahead(w, ch);
                }
            }
            LRESULT(0)
        }
        WM_SYSCHAR => {
            // swallow Alt+letter beeps
            LRESULT(0)
        }
        WM_COMMAND => {
            let code = ((wp.0 >> 16) & 0xFFFF) as u32;
            let id = (wp.0 & 0xFFFF) as usize;
            if code == 0x0300 /* EN_CHANGE */ && id == 100 + E_SEARCH {
                SetTimer(h, TIMER_SEARCH_DEBOUNCE, 350, None);
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let p = pal();
            let dc = HDC(wp.0 as _);
            SetTextColor(dc, colorref(p.text));
            SetBkColor(dc, colorref(p.input));
            LRESULT(w.edit_brush.0 as isize)
        }
        WM_TIMER => {
            match wp.0 {
                TIMER_RELOAD => {
                    let _ = KillTimer(h, TIMER_RELOAD);
                    w.changed = None;
                    reload(w);
                }
                TIMER_SEARCH => on_search_tick(w),
                TIMER_SEARCH_DEBOUNCE => {
                    let _ = KillTimer(h, TIMER_SEARCH_DEBOUNCE);
                    let q = edit_text(w.edits[E_SEARCH]);
                    start_search(w, &q);
                    let _ = SetFocus(w.edits[E_SEARCH]);
                }
                crate::TIMER_REPAINT => {
                    let _ = KillTimer(h, crate::TIMER_REPAINT);
                    let _ = InvalidateRect(h, None, false);
                }
                _ => {}
            }
            LRESULT(0)
        }
        fsx::WM_FS_DONE => {
            let (items, err) = *Box::from_raw(lp.0 as *mut (Vec<Entry>, Option<String>));
            let gen = wp.0 as u64;
            let remote_ok = err.is_none();
            if let Some(t) = w.tabs.iter_mut().find(|t| t.gen == gen) {
                t.error = err;
            }
            on_loaded(w, gen, items);
            // network folders are watched only once they answered
            if remote_ok && w.watch_id == 0 && w.tabs[w.cur].gen == gen && fsx::is_remote(&w.tabs[w.cur].loc.parsing()) {
                rewatch(w);
            }
            LRESULT(0)
        }
        fsx::WM_FS_ICON => {
            let r = *Box::from_raw(lp.0 as *mut fsx::IconRes);
            on_icon(w, r);
            LRESULT(0)
        }
        crate::copy::WM_COPY_FALLBACK => {
            let (paths, dest, why) = *Box::from_raw(lp.0 as *mut crate::copy::Request);
            crate::log(&format!("files: copy goes to the Windows engine: {}", why));
            fsx::shell_copy_move(h, &paths, &dest, false);
            LRESULT(0)
        }
        fsx::WM_FS_CHANGED => {
            let mut pidls: *mut *mut windows::Win32::UI::Shell::Common::ITEMIDLIST = std::ptr::null_mut();
            let mut ev = 0i32;
            let lock = SHChangeNotification_Lock(HANDLE(wp.0 as _), lp.0 as u32, Some(&mut pidls), Some(&mut ev));
            if !lock.is_invalid() {
                let _ = SHChangeNotification_Unlock(lock);
            }
            // thousands of these can be queued at once: take them all, then refresh one time
            let mut m = MSG::default();
            while PeekMessageW(&mut m, h, fsx::WM_FS_CHANGED, fsx::WM_FS_CHANGED, PM_REMOVE).as_bool() {
                let lock = SHChangeNotification_Lock(HANDLE(m.wParam.0 as _), m.lParam.0 as u32, None, None);
                if !lock.is_invalid() {
                    let _ = SHChangeNotification_Unlock(lock);
                }
            }
            let Some(w) = win(h) else { return LRESULT(0) };
            // wait for a quiet moment, but not forever: a long copy still shows its files as they arrive
            let since = *w.changed.get_or_insert_with(std::time::Instant::now);
            if since.elapsed().as_millis() > 1000 && !w.tabs[w.cur].loading {
                let _ = KillTimer(h, TIMER_RELOAD);
                w.changed = None;
                reload(w);
            } else {
                SetTimer(h, TIMER_RELOAD, 150, None);
            }
            LRESULT(0)
        }
        crate::copy::WM_COPY_DONE => {
            let _ = KillTimer(h, TIMER_RELOAD);
            w.changed = None;
            reload(w);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            check_look();
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(h);
            LRESULT(0)
        }
        WM_DESTROY => {
            destroy(h);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}
