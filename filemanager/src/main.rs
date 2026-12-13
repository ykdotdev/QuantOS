//! QuantOS 2: a Rust shell that replaces explorer.exe's taskbar, Start menu, desktop and
//! File Explorer windows, drawn like Windows 11.
#![windows_subsystem = "windows"]
#![allow(static_mut_refs)]

mod apps;
mod copy;
mod desktop;
mod files;
mod flyout;
mod fsx;
mod gfx;
mod menu;
mod start;
mod sys;
mod taskbar;
mod theme;
mod tray;
mod wm;

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_TOGGLE_START: u32 = WM_APP + 1;
pub const WM_TRAY_CHANGED: u32 = WM_APP + 2;
pub const WM_OPEN_FILES: u32 = WM_APP + 3;
pub const TIMER_TRIM: usize = 4;
pub const TIMER_CLOCK: usize = 1;
pub const TIMER_HOVER: usize = 2;
pub const TIMER_REFRESH: usize = 3;

pub const HK_EXPLORER: i32 = 1;
pub const HK_DESKTOP: i32 = 2;
pub const HK_RUN: i32 = 3;
pub const HK_SETTINGS: i32 = 4;
pub const HK_SEARCH: i32 = 5;
pub const HK_CTRL_ESC: i32 = 6;
pub const HK_MINIMIZE: i32 = 7;
pub const HK_LOCK_FALLBACK: i32 = 8;
pub const HK_TASKMGR: i32 = 9;
pub const HK_LEFT: i32 = 20; // ..23: left, right, up, down
pub const HK_WIN_X: i32 = 24;
pub const HK_WIN_A: i32 = 25;
pub const HK_WIN_N: i32 = 26;
pub const HK_SNIP: i32 = 27;
pub const HK_WIN_TAB: i32 = 28;
pub const HK_WIN_P: i32 = 29;
pub const HK_PRTSC: i32 = 30;
pub const HK_NUM: i32 = 31; // ..39: Win+1..9
pub const HK_WIN_B: i32 = 40;

static mut THEME: Option<theme::Theme> = None;
static mut WIN_DOWN: bool = false;
static mut WIN_COMBO: bool = false;

pub fn theme() -> theme::Theme {
    unsafe {
        if THEME.is_none() {
            THEME = Some(theme::Theme::load());
        }
        THEME.unwrap()
    }
}

pub fn reload_theme() {
    unsafe {
        THEME = Some(theme::Theme::load());
    }
}

pub fn dpi_scale(hwnd: HWND) -> f32 {
    unsafe {
        let d = if hwnd.0.is_null() { 0 } else { GetDpiForWindow(hwnd) };
        let d = if d == 0 { GetDpiForSystem() } else { d };
        d as f32 / 96.0 * theme::text_scale()
    }
}

pub fn system_scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

pub fn hinstance() -> HINSTANCE {
    unsafe { GetModuleHandleW(None).map(|h| HINSTANCE(h.0)).unwrap_or_default() }
}

pub fn register_class(name: PCWSTR, proc: WNDPROC, shadow: bool) {
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS | if shadow { CS_DROPSHADOW } else { WNDCLASS_STYLES(0) },
            lpfnWndProc: proc,
            hInstance: hinstance(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
}

pub fn create_popup(class: PCWSTR, ex: WINDOW_EX_STYLE) -> HWND {
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | ex,
            class,
            w!(""),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            None,
            None,
            hinstance(),
            None,
        )
        .unwrap_or_default()
    }
}

/// Windows 11 rounded corners + border colour for popups (Start, flyouts).
pub fn round_corners(hwnd: HWND, small: bool) {
    unsafe {
        let pref: i32 = if small { 3 } else { 2 }; // DWMWCP_ROUNDSMALL / DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(33), &pref as *const i32 as *const _, 4);
        let t = theme();
        let border: u32 = if t.dark { 0x00303030 } else { 0x00D5D5D5 }; // COLORREF 0x00BBGGRR
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(34), &border as *const u32 as *const _, 4);
        let dark: i32 = t.dark as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWINDOWATTRIBUTE(20), &dark as *const i32 as *const _, 4);
    }
}

pub fn mouse_dip(hwnd: HWND, lp: LPARAM) -> (f32, f32) {
    let x = (lp.0 & 0xFFFF) as i16 as f32;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
    let s = dpi_scale(hwnd);
    (x / s, y / s)
}

pub fn track_leave(hwnd: HWND) {
    unsafe {
        let mut t = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        let _ = TrackMouseEvent(&mut t);
    }
}

/// Windows 11 context menu (our Fluent one). `bottom_aligned` = open above the taskbar.
pub fn popup_menu(owner: HWND, items: &[(u32, &str)], x: i32, y: i32, bottom_aligned: bool) -> u32 {
    let place = if bottom_aligned { menu::Place::Above { x, centered: false } } else { menu::Place::Point(x, y) };
    menu::show(owner, menu::simple(items, true), place)
}

pub fn screen_rect() -> RECT {
    unsafe {
        let pt = POINT { x: 0, y: 0 };
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        mi.rcMonitor
    }
}

pub fn shell_exec(file: &str, args: &str) {
    unsafe {
        let a = HSTRING::from(args);
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(file),
            if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) },
            None,
            SW_SHOWNORMAL,
        );
    }
}

pub fn run_dialog() {
    unsafe {
        // shell32 ordinal 61: RunFileDlg(hwnd, icon, dir, title, prompt, flags)
        if let Ok(m) = LoadLibraryW(w!("shell32.dll")) {
            if let Some(f) = GetProcAddress(m, PCSTR(61 as *const u8)) {
                let f: extern "system" fn(HWND, HICON, PCWSTR, PCWSTR, PCWSTR, u32) =
                    std::mem::transmute(f);
                f(taskbar::hwnd(), HICON::default(), PCWSTR::null(), PCWSTR::null(), PCWSTR::null(), 0);
            }
        }
    }
}

unsafe extern "system" fn kb_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let vk = k.vkCode;
        let down = wp.0 as u32 == WM_KEYDOWN || wp.0 as u32 == WM_SYSKEYDOWN;
        if vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32 {
            if down {
                if !WIN_DOWN {
                    WIN_DOWN = true;
                    WIN_COMBO = false;
                }
            } else {
                if WIN_DOWN && !WIN_COMBO {
                    let _ = PostMessageW(taskbar::hwnd(), WM_TOGGLE_START, WPARAM(0), LPARAM(0));
                }
                WIN_DOWN = false;
            }
        } else if down && WIN_DOWN {
            WIN_COMBO = true;
            // Windows reserves these for the shell, so RegisterHotKey cannot have them
            let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
            if !held(VK_SHIFT) && !held(VK_CONTROL) && !held(VK_MENU) {
                let id = match VIRTUAL_KEY(vk as u16) {
                    VK_LEFT => Some(HK_LEFT),
                    VK_RIGHT => Some(HK_LEFT + 1),
                    VK_UP => Some(HK_LEFT + 2),
                    VK_DOWN => Some(HK_LEFT + 3),
                    VK_A => Some(HK_WIN_A),
                    VK_P => Some(HK_WIN_P),
                    _ => None,
                };
                if let Some(id) = id {
                    let _ = PostMessageW(taskbar::hwnd(), WM_HOTKEY, WPARAM(id as usize), LPARAM(0));
                    return LRESULT(1);
                }
            }
        } else if down && vk == VK_ESCAPE.0 as u32 {
            let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
            if held(VK_CONTROL) && !held(VK_SHIFT) && !held(VK_MENU) {
                let _ = PostMessageW(taskbar::hwnd(), WM_HOTKEY, WPARAM(HK_CTRL_ESC as usize), LPARAM(0));
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

fn set_shell_window(h: HWND) {
    unsafe {
        if let Ok(m) = GetModuleHandleW(w!("user32.dll")) {
            if let Some(f) = GetProcAddress(m, s!("SetShellWindow")) {
                let f: extern "system" fn(HWND) -> BOOL = std::mem::transmute(f);
                let _ = f(h);
            }
            if let Some(f) = GetProcAddress(m, s!("SetTaskmanWindow")) {
                let f: extern "system" fn(HWND) -> BOOL = std::mem::transmute(f);
                let _ = f(taskbar::hwnd());
            }
        }
    }
}

/// The running shell's taskbar window, if QuantOS (not Explorer) owns Shell_TrayWnd.
fn running_shell() -> Option<HWND> {
    unsafe {
        let h = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let exe = apps::process_exe(pid)?;
        exe.to_lowercase().ends_with("quantos.exe").then_some(h)
    }
}

/// Debug log (%TEMP%\quantos.log) when QUANTOS_LOG is set or the log file already exists.
pub fn log(s: &str) {
    use std::io::Write;
    static mut ON: Option<bool> = None;
    unsafe {
        let p = std::env::temp_dir().join("quantos.log");
        if ON.is_none() {
            ON = Some(std::env::var_os("QUANTOS_LOG").is_some() || p.exists());
        }
        if ON != Some(true) {
            return;
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let t = windows::Win32::System::SystemInformation::GetTickCount();
            let _ = writeln!(f, "{} {}", t, s);
        }
    }
}

fn reg_hotkey(hk: HWND, id: i32, m: HOT_KEY_MODIFIERS, vk: u32) {
    unsafe {
        if RegisterHotKey(hk, id, m, vk).is_err() {
            log(&format!("hotkey {} (mods {:#x} vk {:#x}) not registered: {:?}", id, m.0, vk, GetLastError()));
        }
    }
}

/// Give the working set back to Windows when idle (pages come back from the standby list).
pub fn trim_memory() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| log(&format!("panic: {}", info))));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().map(|a| a == "--open").unwrap_or(false) {
            let rest: Vec<String> = args[1..].to_vec();
            let forward = |to: HWND| {
                let payload: Vec<u16> = rest.join("\u{1}").encode_utf16().collect();
                let cds = windows::Win32::System::DataExchange::COPYDATASTRUCT {
                    dwData: files::COPYDATA_OPEN,
                    cbData: (payload.len() * 2) as u32,
                    lpData: payload.as_ptr() as *mut _,
                };
                let mut pid = 0u32;
                GetWindowThreadProcessId(to, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                SendMessageW(to, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize));
            };
            if let Some(to) = running_shell().or_else(files::running_host) {
                forward(to);
                return;
            }
            // another "--open" may be starting the file manager this very moment: wait for its window
            let _host_lock = CreateMutexW(None, true, w!("Local\\QuantOSFiles.Host"));
            if GetLastError() == ERROR_ALREADY_EXISTS {
                for _ in 0..60 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    if let Some(to) = files::running_host() {
                        forward(to);
                        return;
                    }
                }
            }
            if gfx::init().is_err() {
                return;
            }
            if let Some((loc, sel)) = files::parse_args(&rest) {
                files::run_standalone(Some(loc), sel);
            }
            return;
        }
        if args.first().map(|a| a == "--files-resident").unwrap_or(false) {
            // started at sign-in when Explorer is the shell: a tiny supervisor that keeps the file
            // manager host running, so a crashing shell extension doesn't take Win+E away until sign-out
            let _one = CreateMutexW(None, true, w!("Local\\QuantOSFiles.Supervisor"));
            if GetLastError() == ERROR_ALREADY_EXISTS {
                return;
            }
            let Ok(exe) = std::env::current_exe() else { return };
            let mut crashes: Vec<std::time::Instant> = vec![];
            loop {
                let Ok(mut child) = std::process::Command::new(&exe).arg("--files-host").spawn() else { return };
                trim_memory();
                let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
                if code == 3 {
                    // a host is already running (a standalone one opened meanwhile): check again later
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    continue;
                }
                log(&format!("files: host exited with {:#x}, restarting", code));
                crashes.retain(|t| t.elapsed().as_secs() < 120);
                crashes.push(std::time::Instant::now());
                if crashes.len() > 5 {
                    log("files: host keeps crashing, giving up");
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        }
        if args.first().map(|a| a == "--files-host").unwrap_or(false) {
            let _lock = CreateMutexW(None, true, w!("Local\\QuantOSFiles.Host"));
            if GetLastError() == ERROR_ALREADY_EXISTS || files::running_host().is_some() {
                std::process::exit(3);
            }
            if gfx::init().is_err() {
                return;
            }
            files::run_standalone(None, None);
            return;
        }
        if args.first().map(|a| a == "--tune-cache").unwrap_or(false) {
            tune_cache(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(64));
            return;
        }
        let _mutex = CreateMutexW(None, true, w!("Local\\QuantOS2.Instance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        if gfx::init().is_err() {
            MessageBoxW(None, w!("Direct2D is not available."), w!("QuantOS"), MB_ICONERROR);
            return;
        }
        let _ = theme();
        let _ = apps::a();

        desktop::create();
        taskbar::create();
        start::create();
        flyout::create();
        set_shell_window(desktop::hwnd());
        taskbar::reserve_work_area();

        let hk = taskbar::hwnd();
        let win = MOD_WIN | MOD_NOREPEAT;
        reg_hotkey(hk, HK_EXPLORER, win, 'E' as u32);
        reg_hotkey(hk, HK_DESKTOP, win, 'D' as u32);
        reg_hotkey(hk, HK_RUN, win, 'R' as u32);
        reg_hotkey(hk, HK_SETTINGS, win, 'I' as u32);
        reg_hotkey(hk, HK_SEARCH, win, 'S' as u32);
        reg_hotkey(hk, HK_MINIMIZE, win, 'M' as u32);
        let _ = HK_LOCK_FALLBACK;
        reg_hotkey(hk, HK_WIN_X, win, 'X' as u32);
        reg_hotkey(hk, HK_WIN_N, win, 'N' as u32);
        reg_hotkey(hk, HK_WIN_B, win, 'B' as u32);
        reg_hotkey(hk, HK_SNIP, win | MOD_SHIFT, 'S' as u32);
        reg_hotkey(hk, HK_WIN_TAB, win, VK_TAB.0 as u32);
        reg_hotkey(hk, HK_PRTSC, win, VK_SNAPSHOT.0 as u32);
        for n in 0..9 {
            reg_hotkey(hk, HK_NUM + n, win, '1' as u32 + n as u32);
        }
        let _hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook), hinstance(), 0);

        // ask running apps to (re)add their notification-area icons
        let msg = RegisterWindowMessageW(w!("TaskbarCreated"));
        let _ = PostMessageW(HWND_BROADCAST, msg, WPARAM(0), LPARAM(0));

        run_startup_apps();
        let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
        // start-up work is done: hand the pages we no longer need back
        SetTimer(taskbar::hwnd(), TIMER_TRIM, 20_000, None);
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

pub const TIMER_REPAINT: usize = 99;

/// Request a repaint. Layered windows get no WM_PAINT, so they repaint on a coalescing timer.
pub fn invalidate(h: HWND) {
    unsafe {
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_LAYERED.0 != 0 {
            SetTimer(h, TIMER_REPAINT, 1, None);
        } else {
            let _ = InvalidateRect(h, None, false);
        }
    }
}

/// Explorer normally launches startup apps; as the shell we must do it, once per logon.
fn run_startup_apps() {
    use windows::Win32::System::Registry::*;
    unsafe {
        // "Volatile Environment" is wiped at sign-out, so this marker means "already done this session"
        let vol = w!("Volatile Environment");
        let mut hk = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, vol, 0, KEY_READ | KEY_WRITE, &mut hk).is_err() {
            return;
        }
        let name = w!("QuantOSStartupDone");
        let done = RegQueryValueExW(hk, name, None, None, None, None).is_ok();
        if !done {
            let one = 1u32.to_le_bytes();
            let _ = RegSetValueExW(hk, name, 0, REG_DWORD, Some(&one));
        }
        let _ = RegCloseKey(hk);
        if done {
            return;
        }
        let run = r"Software\Microsoft\Windows\CurrentVersion\Run";
        let approved = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            for (cmd, vname) in reg_values(root, run) {
                if is_disabled(root, approved, &vname) {
                    continue;
                }
                launch_command_line(&cmd);
            }
        }
        // Startup folders
        let approved_f = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
        for id in [FOLDERID_Startup, FOLDERID_CommonStartup] {
            if let Ok(p) = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) {
                let dir = apps::pwstr_take(p);
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    for e in rd.flatten() {
                        let f = e.file_name().to_string_lossy().to_string();
                        if f.eq_ignore_ascii_case("desktop.ini")
                            || is_disabled(HKEY_CURRENT_USER, approved_f, &f)
                            || is_disabled(HKEY_LOCAL_MACHINE, approved_f, &f)
                        {
                            continue;
                        }
                        shell_exec(&e.path().to_string_lossy(), "");
                    }
                }
            }
        }
    }
}

fn reg_values(root: windows::Win32::System::Registry::HKEY, path: &str) -> Vec<(String, String)> {
    use windows::Win32::System::Registry::*;
    let mut out = Vec::new();
    unsafe {
        let mut hk = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), 0, KEY_READ, &mut hk).is_err() {
            return out;
        }
        let mut i = 0;
        loop {
            let mut name = [0u16; 512];
            let mut nlen = name.len() as u32;
            let mut data = [0u8; 4096];
            let mut dlen = data.len() as u32;
            let mut ty = 0u32;
            let r = RegEnumValueW(hk, i, PWSTR(name.as_mut_ptr()), &mut nlen, None, Some(&mut ty), Some(data.as_mut_ptr()), Some(&mut dlen));
            if r.is_err() {
                break;
            }
            i += 1;
            if ty != REG_SZ.0 && ty != REG_EXPAND_SZ.0 {
                continue;
            }
            let wide: Vec<u16> = data[..dlen as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            let mut cmd = String::from_utf16_lossy(&wide);
            if ty == REG_EXPAND_SZ.0 {
                cmd = expand_env(&cmd);
            }
            out.push((cmd, String::from_utf16_lossy(&name[..nlen as usize])));
        }
        let _ = RegCloseKey(hk);
    }
    out
}

fn is_disabled(root: windows::Win32::System::Registry::HKEY, path: &str, value: &str) -> bool {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut buf = [0u8; 16];
        let mut sz = buf.len() as u32;
        let r = RegGetValueW(root, &HSTRING::from(path), &HSTRING::from(value), RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut sz));
        r.is_ok() && sz > 0 && buf[0] & 1 == 1 && buf[0] != 2 && buf[0] != 6
    }
}

fn expand_env(s: &str) -> String {
    unsafe {
        let mut buf = [0u16; 2048];
        let n = windows::Win32::System::Environment::ExpandEnvironmentStringsW(&HSTRING::from(s), Some(&mut buf));
        if n == 0 {
            return s.to_string();
        }
        String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)])
    }
}

/// Run a registry command line ("C:\path\app.exe" -args).
fn launch_command_line(cmd: &str) {
    let cmd = cmd.trim();
    let (exe, args) = if let Some(rest) = cmd.strip_prefix('"') {
        match rest.find('"') {
            Some(e) => (rest[..e].to_string(), rest[e + 1..].trim().to_string()),
            None => (rest.to_string(), String::new()),
        }
    } else {
        // unquoted: take the longest prefix that exists as a file
        let parts: Vec<&str> = cmd.split(' ').collect();
        let mut found = (cmd.to_string(), String::new());
        for i in (1..=parts.len()).rev() {
            let cand = parts[..i].join(" ");
            if std::path::Path::new(&cand).exists() || std::path::Path::new(&(cand.clone() + ".exe")).exists() {
                found = (cand, parts[i..].join(" "));
                break;
            }
        }
        found
    };
    shell_exec(&exe, &args);
}

/// `--tune-cache MB` (run as SYSTEM at boot): cap the system file cache's working set so
/// kernel memory stays small on a low-RAM machine. Pages beyond the cap move to the standby
/// list (still cached, but no longer counted as "in use").
fn tune_cache(max_mb: usize) {
    use windows::Win32::Security::*;
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok).is_ok() {
            let mut luid = LUID::default();
            if LookupPrivilegeValueW(None, w!("SeIncreaseQuotaPrivilege"), &mut luid).is_ok() {
                let tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
                let _ = AdjustTokenPrivileges(tok, false, Some(&tp), 0, None, None);
            }
            let _ = CloseHandle(tok);
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn SetSystemFileCacheSize(min: usize, max: usize, flags: u32) -> i32;
        }
        const FILE_CACHE_MAX_HARD_ENABLE: u32 = 0x1;
        const FILE_CACHE_MIN_HARD_DISABLE: u32 = 0x8;
        let r = SetSystemFileCacheSize(1024 * 1024, max_mb * 1024 * 1024, FILE_CACHE_MAX_HARD_ENABLE | FILE_CACHE_MIN_HARD_DISABLE);
        std::process::exit(if r != 0 { 0 } else { GetLastError().0 as i32 });
    }
}
