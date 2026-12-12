//! memstat - where does "In use" memory go? Kernel pools by tag, drivers, per-process private
//! working sets, services per host. Waits first (default 30 s) so launching it doesn't skew the
//! numbers, then shows the report full screen and saves it to C:\Users\Public\memstat.txt.
#![windows_subsystem = "windows"]

use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Services::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, buf: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

#[repr(C)]
#[derive(Default)]
struct PerfInfo {
    cb: u32,
    commit_total: usize,
    commit_limit: usize,
    commit_peak: usize,
    physical_total: usize,
    physical_available: usize,
    system_cache: usize,
    kernel_total: usize,
    kernel_paged: usize,
    kernel_nonpaged: usize,
    page_size: usize,
    handles: u32,
    processes: u32,
    threads: u32,
}
#[link(name = "kernel32")]
extern "system" {
    fn K32GetPerformanceInfo(p: *mut PerfInfo, cb: u32) -> i32;
}

fn query(class: u32) -> Option<Vec<u8>> {
    let mut size = 1u32 << 16;
    for _ in 0..8 {
        let mut buf = vec![0u8; size as usize];
        let mut ret = 0u32;
        let st = unsafe { NtQuerySystemInformation(class, buf.as_mut_ptr() as _, size, &mut ret) };
        if st >= 0 {
            buf.truncate(ret.max(1) as usize);
            return Some(buf);
        }
        if st as u32 == 0xC0000004 || st as u32 == 0x80000005 || st as u32 == 0xC0000023 {
            size = (ret.max(size) * 2).max(size * 2);
            continue;
        }
        return None;
    }
    None
}

fn rd<T: Copy>(b: &[u8], off: usize) -> T {
    unsafe { std::ptr::read_unaligned(b.as_ptr().add(off) as *const T) }
}

struct Proc {
    pid: usize,
    name: String,
    priv_ws: u64,
    ws: u64,
    commit: u64,
    threads: u32,
}

fn processes() -> Vec<Proc> {
    let mut out = vec![];
    let Some(b) = query(5) else { return out };
    let mut off = 0usize;
    loop {
        let next: u32 = rd(&b, off);
        let threads: u32 = rd(&b, off + 4);
        let priv_ws: i64 = rd(&b, off + 8);
        let nlen: u16 = rd(&b, off + 56);
        let nptr: usize = rd(&b, off + 64);
        let pid: usize = rd(&b, off + 80);
        let ws: usize = rd(&b, off + 144);
        let commit: usize = rd(&b, off + 184);
        let name = if nptr == 0 {
            if pid == 0 { "Idle".into() } else { "?".into() }
        } else {
            let s = unsafe { std::slice::from_raw_parts(nptr as *const u16, nlen as usize / 2) };
            String::from_utf16_lossy(s)
        };
        out.push(Proc { pid, name, priv_ws: priv_ws as u64, ws: ws as u64, commit: commit as u64, threads });
        if next == 0 {
            break;
        }
        off += next as usize;
    }
    out
}

fn services_by_pid() -> std::collections::HashMap<usize, Vec<String>> {
    let mut map: std::collections::HashMap<usize, Vec<String>> = Default::default();
    unsafe {
        let Ok(scm) = OpenSCManagerW(None, None, SC_MANAGER_ENUMERATE_SERVICE) else { return map };
        let mut need = 0u32;
        let mut count = 0u32;
        let mut resume = 0u32;
        let _ = EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, None, &mut need, &mut count, Some(&mut resume), None);
        let mut buf = vec![0u8; need as usize + 4096];
        resume = 0;
        if EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_ACTIVE, Some(&mut buf), &mut need, &mut count, Some(&mut resume), None).is_ok() {
            let arr = std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
            for s in arr {
                let pid = s.ServiceStatusProcess.dwProcessId as usize;
                if pid != 0 {
                    map.entry(pid).or_default().push(s.lpServiceName.to_string().unwrap_or_default());
                }
            }
        }
        let _ = CloseServiceHandle(scm);
    }
    map
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / 1048576.0
}

fn report() -> String {
    let page = 4096u64;
    let mut pi = PerfInfo { cb: std::mem::size_of::<PerfInfo>() as u32, ..Default::default() };
    unsafe { K32GetPerformanceInfo(&mut pi, pi.cb) };
    let ps = pi.page_size as u64;
    let total = pi.physical_total as u64 * ps;
    let avail = pi.physical_available as u64 * ps;
    let in_use = total - avail;
    let mut left: Vec<String> = vec![];
    let mut right: Vec<String> = vec![];
    let admin = unsafe { IsUserAnAdmin().as_bool() };
    left.push(format!("IN USE {:>7.0} MB   of {:.0} MB  (admin: {})", mb(in_use), mb(total), admin));
    left.push(format!("commit {:>7.0} MB   cache {:.0} MB   threads {}", mb(pi.commit_total as u64 * ps), mb(pi.system_cache as u64 * ps), pi.threads));

    // Kernel side (SystemPerformanceInformation)
    let mut kernel_resident = 0u64;
    if let Some(b) = query(2) {
        let u = |off: usize| rd::<u32>(&b, off) as u64 * page;
        let (ppool, nppool) = (u(112), u(116));
        let (code, drv, cache, rpp) = (u(140), u(172), u(164), u(168));
        kernel_resident = nppool + rpp + code + drv + cache;
        left.push(format!("paged pool {:.0} (resident {:.0})  nonpaged {:.0}", mb(ppool), mb(rpp), mb(nppool)));
        left.push(format!("sys code {:.0}  drivers {:.0}  sys cache WS {:.0}", mb(code), mb(drv), mb(cache)));
    }
    // memory lists (admin)
    let mut modified = 0u64;
    if let Some(b) = query(80) {
        let p = |i: usize| rd::<usize>(&b, i * 8) as u64 * page;
        modified = p(2) + p(3);
        let standby: u64 = (0..8).map(|i| p(5 + i)).sum();
        left.push(format!("free+zero {:.0}  standby {:.0}  modified {:.0}", mb(p(0) + p(1)), mb(standby), mb(modified)));
    }
    let mut procs = processes();
    let priv_sum: u64 = procs.iter().map(|p| p.priv_ws).sum();
    left.push(format!("process private WS {:.0}  kernel resident {:.0}", mb(priv_sum), mb(kernel_resident)));
    left.push(format!("=> shared/image/other {:.0}", mb(in_use.saturating_sub(priv_sum + kernel_resident + modified))));
    left.push(String::new());
    let svcs = services_by_pid();
    procs.sort_by(|a, b| b.priv_ws.cmp(&a.priv_ws));
    left.push(format!("{:<20}{:>6}{:>6}{:>6}{:>4} services", "process", "pWS", "WS", "commit", "thr"));
    for p in procs.iter().take(46) {
        let s = svcs.get(&p.pid).map(|v| v.join(",")).unwrap_or_default();
        let mut line = format!("{:<20.20}{:>6.1}{:>6.0}{:>6.0}{:>4} {}", p.name, mb(p.priv_ws), mb(p.ws), mb(p.commit), p.threads, s);
        line.truncate(78);
        left.push(line);
    }

    // Pool tags (admin)
    if let Some(b) = query(22) {
        let n: u32 = rd(&b, 0);
        let mut tags: Vec<(String, u64, u64)> = (0..n as usize)
            .map(|i| {
                let o = 8 + i * 40;
                let t: [u8; 4] = rd(&b, o);
                let tag: String = t.iter().map(|&c| if c.is_ascii_graphic() || c == b' ' { c as char } else { '.' }).collect();
                (tag, rd::<usize>(&b, o + 16) as u64, rd::<usize>(&b, o + 32) as u64)
            })
            .collect();
        tags.sort_by(|a, b| (b.1 + b.2).cmp(&(a.1 + a.2)));
        let tp: u64 = tags.iter().map(|t| t.1).sum();
        let tn: u64 = tags.iter().map(|t| t.2).sum();
        right.push(format!("POOL TAGS  paged {:.0} MB  nonpaged {:.0} MB", mb(tp), mb(tn)));
        right.push(format!("{:<6}{:>9}{:>9}", "tag", "paged", "nonpg"));
        for t in tags.iter().take(34) {
            right.push(format!("{:<6}{:>9.1}{:>9.1}", t.0, mb(t.1), mb(t.2)));
        }
    } else {
        right.push("pool tags: not available (needs admin)".into());
    }
    right.push(String::new());
    // Drivers by image size
    if let Some(b) = query(11) {
        let n: u32 = rd(&b, 0);
        let mut drv: Vec<(String, u64)> = (0..n as usize)
            .map(|i| {
                let o = 8 + i * 296;
                let size: u32 = rd(&b, o + 24);
                let fo: u16 = rd(&b, o + 38);
                let path = &b[o + 40..o + 40 + 256];
                let end = path.iter().position(|&c| c == 0).unwrap_or(256);
                let name = String::from_utf8_lossy(&path[(fo as usize).min(end)..end]).to_string();
                (name, size as u64)
            })
            .collect();
        let sum: u64 = drv.iter().map(|d| d.1).sum();
        drv.sort_by(|a, b| b.1.cmp(&a.1));
        right.push(format!("DRIVERS {}  images {:.0} MB", n, mb(sum)));
        for d in drv.iter().take(16) {
            right.push(format!("{:<26.26}{:>7.1}", d.0, mb(d.1)));
        }
    }
    let rows = left.len().max(right.len());
    let mut s = String::new();
    for i in 0..rows {
        let l = left.get(i).map(|s| s.as_str()).unwrap_or("");
        let r = right.get(i).map(|s| s.as_str()).unwrap_or("");
        s += &format!("{:<80}{}\r\n", l, r);
    }
    s
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let args: Vec<String> = std::env::args().collect();
        let wait: u64 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(30);
        if !IsUserAnAdmin().as_bool() && !args.iter().any(|a| a == "--noelevate") {
            let exe = HSTRING::from(std::env::current_exe().unwrap().as_os_str());
            let a = HSTRING::from(format!("{wait} --noelevate"));
            let r = ShellExecuteW(None, w!("runas"), &exe, &a, None, SW_SHOWNORMAL);
            if r.0 as isize > 32 {
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(wait));
        let text = report();
        let _ = std::fs::write(r"C:\Users\Public\memstat.txt", text.replace("\r\n", "\n"));

        let hi = GetModuleHandleW(None).unwrap();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hi.into(), lpszClassName: w!("MemStat"), hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as isize as _), ..Default::default() };
        RegisterClassW(&wc);
        let mut wa = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as _), Default::default());
        let h = CreateWindowExW(Default::default(), w!("MemStat"), w!("memstat"), WS_POPUP | WS_VISIBLE, wa.left, wa.top, wa.right - wa.left, wa.bottom - wa.top, None, None, hi, None).unwrap();
        let ed = CreateWindowExW(Default::default(), w!("EDIT"), &HSTRING::from(text), WS_CHILD | WS_VISIBLE | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32), 0, 0, wa.right - wa.left, wa.bottom - wa.top, h, None, hi, None).unwrap();
        let dpi = GetDpiForWindow(h) as i32;
        let font = CreateFontW(-(11 * dpi / 96), 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 5, 0, w!("Consolas"));
        SendMessageW(ed, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        let _ = SetForegroundWindow(h);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_KEYDOWN && msg.wParam.0 == 0x1B {
                let _ = DestroyWindow(h);
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
