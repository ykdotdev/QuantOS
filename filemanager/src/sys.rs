//! System state: windows on the taskbar, clock, volume, battery, network, input language, power.
#![allow(static_mut_refs)]

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Shutdown::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- windows

/// Same rules Explorer uses for "does this window get a taskbar button".
pub fn is_taskbar_window(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
            return false;
        }
        if ex & WS_EX_NOACTIVATE.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
            return false;
        }
        let owner = GetWindow(h, GW_OWNER).unwrap_or_default();
        if !owner.0.is_null() && ex & WS_EX_APPWINDOW.0 == 0 {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
        if cloaked != 0 {
            return false;
        }
        if GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid != std::process::id() || crate::files::is_files_window(h)
    }
}

unsafe extern "system" fn enum_top(h: HWND, lp: LPARAM) -> BOOL {
    let v = &mut *(lp.0 as *mut Vec<HWND>);
    if is_taskbar_window(h) {
        v.push(h);
    }
    TRUE
}

/// Taskbar windows, in z-order (topmost first).
pub fn taskbar_windows() -> Vec<HWND> {
    let mut v: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(enum_top), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

pub fn window_title(h: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

pub fn activate(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        // the shell is allowed to take/give foreground; make sure Windows agrees
        let fg = GetForegroundWindow();
        let me = windows::Win32::System::Threading::GetCurrentThreadId();
        let other = GetWindowThreadProcessId(fg, None);
        if other != 0 && other != me {
            let _ = windows::Win32::System::Threading::AttachThreadInput(me, other, true);
            let _ = SetForegroundWindow(h);
            let _ = windows::Win32::System::Threading::AttachThreadInput(me, other, false);
        } else {
            let _ = SetForegroundWindow(h);
        }
        let _ = BringWindowToTop(h);
    }
}

pub fn minimize(h: HWND) {
    unsafe {
        let _ = ShowWindowAsync(h, SW_MINIMIZE);
    }
}

pub fn close(h: HWND) {
    unsafe {
        let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

pub fn window_icon(h: HWND) -> Option<HICON> {
    unsafe {
        let mut r = 0usize;
        for kind in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
            let _ = SendMessageTimeoutW(h, WM_GETICON, WPARAM(kind as usize), LPARAM(0), SMTO_ABORTIFHUNG, 50, Some(&mut r));
            if r != 0 {
                return Some(HICON(r as *mut _));
            }
        }
        let c = GetClassLongPtrW(h, GCLP_HICON);
        if c != 0 {
            return Some(HICON(c as *mut _));
        }
        None
    }
}

// ---------------------------------------------------------------- clock

pub fn clock() -> (String, String) {
    unsafe {
        let mut t = [0u16; 64];
        let mut d = [0u16; 64];
        let nt = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, None, PCWSTR::null(), Some(&mut t));
        let nd = GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, None, PCWSTR::null(), Some(&mut d), PCWSTR::null());
        (
            String::from_utf16_lossy(&t[..(nt.max(1) - 1) as usize]),
            String::from_utf16_lossy(&d[..(nd.max(1) - 1) as usize]),
        )
    }
}

pub fn long_date() -> String {
    unsafe {
        let mut d = [0u16; 128];
        let n = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), None, w!("dddd d MMMM"), Some(&mut d), PCWSTR::null());
        String::from_utf16_lossy(&d[..(n.max(1) - 1) as usize])
    }
}

pub fn now() -> SYSTEMTIME {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

// ---------------------------------------------------------------- volume

static mut VOL: Option<IAudioEndpointVolume> = None;

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        if VOL.is_none() {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            VOL = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
        }
        VOL.clone()
    }
}

/// (level 0..1, muted); None = no output device
pub fn volume() -> Option<(f32, bool)> {
    unsafe {
        let v = endpoint()?;
        match (v.GetMasterVolumeLevelScalar(), v.GetMute()) {
            (Ok(l), Ok(m)) => Some((l, m.as_bool())),
            _ => {
                VOL = None;
                None
            }
        }
    }
}

pub fn set_volume(l: f32) {
    if let Some(v) = endpoint() {
        unsafe {
            let _ = v.SetMasterVolumeLevelScalar(l.clamp(0.0, 1.0), std::ptr::null());
            if l > 0.0 {
                let _ = v.SetMute(false, std::ptr::null());
            }
        }
    }
}

pub fn toggle_mute() {
    if let (Some(v), Some((_, m))) = (endpoint(), volume()) {
        unsafe {
            let _ = v.SetMute(!m, std::ptr::null());
        }
    }
}

pub fn volume_glyph() -> u32 {
    match volume() {
        None => 0xEA85,
        Some((_, true)) => 0xE74F,
        Some((l, _)) if l <= 0.001 => 0xE992,
        Some((l, _)) if l < 0.34 => 0xE993,
        Some((l, _)) if l < 0.67 => 0xE994,
        _ => 0xE995,
    }
}

// ---------------------------------------------------------------- battery

/// (percent, charging/plugged); None = no battery
pub fn battery() -> Option<(u8, bool)> {
    unsafe {
        let mut s = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut s).ok()?;
        if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent == 255 {
            return None;
        }
        Some((s.BatteryLifePercent.min(100), s.ACLineStatus == 1))
    }
}

pub fn battery_glyph(pct: u8, charging: bool) -> u32 {
    let lvl = ((pct as u32) + 5) / 10; // 0..10
    if charging {
        0xEBAB + lvl
    } else {
        0xEBA0 + lvl
    }
}

// ---------------------------------------------------------------- network

static mut NLM: Option<INetworkListManager> = None;

/// (connected to internet, any connection, is wifi)
pub fn network() -> (bool, bool, bool) {
    unsafe {
        if NLM.is_none() {
            NLM = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok();
        }
        let mut internet = false;
        let mut any = false;
        if let Some(n) = &NLM {
            if let Ok(c) = n.GetConnectivity() {
                internet = c.0 & (NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0) != 0;
                any = c.0 != NLM_CONNECTIVITY_DISCONNECTED.0;
            }
        }
        (internet, any, is_wifi())
    }
}

fn is_wifi() -> bool {
    use windows::Win32::NetworkManagement::IpHelper::*;
    unsafe {
        let mut size = 16 * 1024u32;
        let mut buf = vec![0u8; size as usize];
        let r = GetAdaptersAddresses(
            0,
            GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut size,
        );
        if r != 0 {
            return false;
        }
        let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !p.is_null() {
            let a = &*p;
            if a.IfType == 71 && a.OperStatus.0 == 1 {
                return true;
            }
            p = a.Next;
        }
        false
    }
}

pub fn network_glyph() -> (u32, bool) {
    let (internet, any, wifi) = network();
    if wifi {
        (0xE701, internet)
    } else if any {
        (if internet { 0xE839 } else { 0xEB56 }, internet)
    } else {
        (0xF384, false)
    }
}

// ---------------------------------------------------------------- input language

/// ("ENG", "US") for the foreground window's keyboard layout; None when only one layout.
pub fn input_language() -> Option<(String, String)> {
    unsafe {
        let n = GetKeyboardLayoutList(None);
        if n <= 1 {
            return None;
        }
        let fg = GetForegroundWindow();
        let tid = GetWindowThreadProcessId(fg, None);
        let hkl = GetKeyboardLayout(tid).0 as usize;
        let lang = (hkl & 0xFFFF) as u32;
        let layout = ((hkl >> 16) & 0xFFFF) as u32;
        let layout = if layout & 0xF000 == 0xF000 { lang } else { layout };
        Some((locale_info(lang, LOCALE_SISO639LANGNAME2).to_uppercase(), locale_info(layout, LOCALE_SISO3166CTRYNAME)))
    }
}

fn locale_info(lcid: u32, what: u32) -> String {
    unsafe {
        let mut name = [0u16; 85];
        let n = LCIDToLocaleName(lcid, Some(&mut name), 0);
        if n == 0 {
            return String::new();
        }
        let mut out = [0u16; 32];
        let m = GetLocaleInfoEx(PCWSTR(name.as_ptr()), what, Some(&mut out));
        String::from_utf16_lossy(&out[..(m.max(1) - 1) as usize])
    }
}

pub fn next_input_language() {
    unsafe {
        let fg = GetForegroundWindow();
        let _ = PostMessageW(fg, WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(1)); // HKL_NEXT
    }
}

// ---------------------------------------------------------------- power

fn enable_shutdown_privilege() {
    use windows::Win32::Security::*;
    use windows::Win32::System::Threading::*;
    unsafe {
        let mut tok = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok).is_err() {
            return;
        }
        let mut tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
        if LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut tp.Privileges[0].Luid).is_ok() {
            tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let _ = AdjustTokenPrivileges(tok, false, Some(&tp), 0, None, None);
        }
        let _ = CloseHandle(tok);
    }
}

pub fn shutdown(restart: bool) {
    enable_shutdown_privilege();
    unsafe {
        let how = if restart { EWX_REBOOT } else { EWX_POWEROFF };
        let _ = ExitWindowsEx(how, SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED);
    }
}

pub fn sign_out() {
    unsafe {
        let _ = ExitWindowsEx(EWX_LOGOFF, SHUTDOWN_REASON(0));
    }
}

pub fn sleep() {
    unsafe {
        let _ = SetSuspendState(false, false, false);
    }
}

pub fn lock() {
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}
