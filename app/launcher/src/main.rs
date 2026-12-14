//! QuantOS-Beta.exe: one file that carries the QuantOS window, its engine and the file manager.
//!
//!   (nothing)          the start screen; no administrator rights, changes nothing
//!   --slim --panel --undo   ask Windows for administrator rights, then open that page
//!   --builder          the same, for the window that makes a slim ISO
//!   --files on|off     switch the file manager for whoever runs this (the engine uses it)
//!
//! The administrator pages are always unpacked to Program Files, where only administrators can write,
//! and never to a folder another program could change before they run.
#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, HANDLE, HLOCAL, HWND};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TokenUser, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_ProgramFiles, SHGetKnownFolderPath, ShellExecuteExW, KF_FLAG_DEFAULT, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, MessageBoxW, SetForegroundWindow, ShowWindow, MB_ICONERROR, MB_OK, SW_RESTORE, SW_SHOWNORMAL};

/// Every file, written by build-app.ps1: name length, name, data length, data (little-endian u32).
static PAYLOAD: &[u8] = include_bytes!(env!("QUANTOS_PAYLOAD"));
const NO_WINDOW: u32 = 0x0800_0000;
const UNDONE: i32 = 77;

fn fail(text: &str) -> ! {
    unsafe { MessageBoxW(HWND::default(), &HSTRING::from(text), w!("QuantOS (beta)"), MB_OK | MB_ICONERROR) };
    std::process::exit(1)
}

fn folder(id: &windows::core::GUID) -> PathBuf {
    unsafe {
        match SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, HANDLE::default()) {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as *const _));
                PathBuf::from(s)
            }
            Err(e) => fail(&format!("Windows folder not found: {e}")),
        }
    }
}

fn system_dir() -> PathBuf {
    let mut b = [0u16; 260];
    let n = unsafe { GetSystemDirectoryW(Some(&mut b)) } as usize;
    PathBuf::from(String::from_utf16_lossy(&b[..n]))
}

/// Who is running this, and whether with administrator rights.
fn whoami() -> windows::core::Result<(String, bool)> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut up = TOKEN_ELEVATION::default();
        let mut n = 0u32;
        GetTokenInformation(token, TokenElevation, Some(&mut up as *mut _ as *mut _), 4, &mut n)?;
        let mut buf = [0u64; 32];
        GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr() as *mut _), 256, &mut n)?;
        let _ = CloseHandle(token);
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut s)?;
        let sid = s.to_string().unwrap_or_default();
        let _ = LocalFree(HLOCAL(s.0 as *mut _));
        Ok((sid, up.TokenIsElevated != 0))
    }
}

/// Start this exe again behind the Windows administrator prompt, remembering whose settings to change.
fn elevate(mode: &str, sid: &str) {
    let Ok(exe) = std::env::current_exe() else { fail("QuantOS can't find its own file.") };
    let (file, args) = (HSTRING::from(exe.as_os_str()), HSTRING::from(format!("{mode} --user {sid}")));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    if let Err(e) = unsafe { ShellExecuteExW(&mut i) } {
        if e.code() != ERROR_CANCELLED.to_hresult() {
            fail(&format!("Windows could not start QuantOS as administrator: {e}"));
        }
    }
}

fn unpack(to: &Path, builder: bool) -> std::io::Result<()> {
    let mut p = PAYLOAD;
    let mut take = || {
        let n = u32::from_le_bytes(p[..4].try_into().unwrap()) as usize;
        let part = &p[4..4 + n];
        p = &p[4 + n..];
        (part, p.is_empty())
    };
    loop {
        let (name, _) = take();
        let (data, last) = take();
        let name = String::from_utf8_lossy(name);
        let name = match (name.strip_prefix("builder\\"), builder) {
            (Some(own), true) => Some(own),
            (None, true) if name.as_ref() == "tools\\quantos.exe" => Some("quantos.exe"),
            (None, true) if name.starts_with("tools\\") || name.as_ref() == "LICENSE" => Some(name.as_ref()),
            (None, false) => Some(name.as_ref()),
            _ => None,
        };
        if let Some(n) = name {
            put(&to.join(n), data)?;
        }
        if last {
            break;
        }
    }
    if builder {
        return Ok(());
    }
    // the engine runs this copy for "--files" and installs it as the Panel
    put(&to.join("QuantOSPanel.exe"), &std::fs::read(std::env::current_exe()?)?)
}

fn put(file: &Path, data: &[u8]) -> std::io::Result<()> {
    if std::fs::read(file).map(|old| old == data).unwrap_or(false) {
        return Ok(()); // the same already, and perhaps in use
    }
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d)?;
    }
    if std::fs::write(file, data).is_err() {
        // an older copy is running: move it aside (it goes at the next start)
        let aside = file.with_extension(format!("old{}", std::process::id()));
        std::fs::rename(file, aside)?;
        std::fs::write(file, data)?;
    }
    Ok(())
}

fn tidy(dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()).map(|x| x.starts_with("old")).unwrap_or(false) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// QuantOS was undone: its files go a moment after this exe has closed. Anything an ISO install put
/// next to them (the Tools folder) stays.
fn remove_files(root: &Path) {
    let d = root.display();
    let script = format!(
        "ping -n 4 127.0.0.1 >nul & rmdir /s /q \"{d}\\App\" & del /q \"{d}\\QuantOSPanel.exe\" \"{d}\\QuantOSPanel.old*\" \"{d}\\quantos.exe\" \"{d}\\backup-undone.xml\" \"{d}\\quantos.log\" & rmdir \"{d}\""
    );
    let sys = system_dir();
    let _ = Command::new(sys.join("cmd.exe")).raw_arg(format!("/d /s /c \"{script}\"")).current_dir(&sys).creation_flags(NO_WINDOW).spawn();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args.first().map(String::as_str).unwrap_or("");
    let sys = system_dir();

    if mode == "--files" {
        let on = args.get(1).map(String::as_str) == Some("on");
        let Some(here) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else { std::process::exit(1) };
        let cmd = here.join("tools").join(if on { "files-on.cmd" } else { "files-off.cmd" });
        let done = Command::new(sys.join("cmd.exe")).raw_arg(format!("/d /s /c \"\"{}\"\"", cmd.display())).creation_flags(NO_WINDOW).status();
        std::process::exit(done.ok().and_then(|s| s.code()).unwrap_or(1));
    }

    let page = match mode {
        "" => "start",
        "--slim" => "slim",
        "--panel" => "panel",
        "--undo" => "undo",
        "--builder" => "builder",
        _ => fail("Unknown option. Open QuantOS without options to start."),
    };
    let (me, admin) = match whoami() {
        Ok(x) => x,
        Err(e) => fail(&format!("Windows would not say who is signed in: {e}")),
    };
    if page != "start" && !admin {
        return elevate(mode, &me);
    }
    let user = match args.iter().position(|a| a == "--user").and_then(|i| args.get(i + 1)) {
        Some(s) if s.starts_with("S-1-") && s[4..].bytes().all(|b| b.is_ascii_digit() || b == b'-') => s.clone(),
        Some(_) => fail("That isn't a user id."),
        None => me,
    };

    // one window of each kind at a time
    let builder = page == "builder";
    let lock = match page {
        "start" => w!("Local\\QuantOSApp.Start"),
        "builder" => w!("Local\\QuantOSApp.Builder"),
        _ => w!("Local\\QuantOSApp.Admin"),
    };
    let _one = unsafe { CreateMutexW(None, true, lock) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let titles = if builder { [w!("QuantOS Builder (beta)"); 2] } else { [w!("QuantOS Panel (beta)"), w!("QuantOS (beta)")] };
        for title in titles {
            if let Ok(h) = unsafe { FindWindowW(None, title) } {
                unsafe {
                    let _ = ShowWindow(h, SW_RESTORE);
                    let _ = SetForegroundWindow(h);
                }
                break;
            }
        }
        return;
    }

    let programs = folder(&FOLDERID_ProgramFiles);
    // the builder changes nothing on this PC, so it gets a folder of its own that goes when it closes
    let root = if builder { programs.join("QuantOS Builder") } else if admin { programs.join("QuantOS") } else { folder(&FOLDERID_LocalAppData).join("QuantOS") };
    let app = root.join("App");
    if builder {
        let _ = std::fs::remove_dir_all(&app); // left over from a build that a power cut ended
    }
    tidy(&app);
    if let Err(e) = unpack(&app, builder) {
        fail(&format!("QuantOS could not unpack its files to {}:\n\n{e}", app.display()));
    }

    // a newer download also replaces the Panel installed earlier, or Start would keep opening the old one
    let installed = root.join("QuantOSPanel.exe");
    if admin && !builder && installed.exists() {
        if let Ok(me) = std::env::current_exe().and_then(std::fs::read) {
            let _ = put(&installed, &me);
        }
    }

    let mut ps = Command::new(sys.join("WindowsPowerShell\\v1.0\\powershell.exe"));
    ps.args(["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-STA", "-File"]);
    if builder {
        ps.arg(app.join("QuantOS-Builder.ps1"));
    } else {
        ps.arg(app.join("quantos-app.ps1")).args(["-Page", page, "-UserSid", &user]);
    }
    let status = ps
        // only Windows' own modules, whatever this was started from
        .env("PSModulePath", format!("{}\\WindowsPowerShell\\Modules;{}\\WindowsPowerShell\\v1.0\\Modules", programs.display(), sys.display()))
        .env("QUANTOS_EXE", std::env::current_exe().unwrap_or_default())
        .current_dir(&sys)
        .creation_flags(NO_WINDOW)
        .status();
    match status {
        Err(e) => fail(&format!("Windows PowerShell did not start: {e}")),
        Ok(_) if builder => {
            let _ = std::fs::remove_dir_all(&app);
            let _ = std::fs::remove_dir(&root);
        }
        Ok(s) if admin && s.code() == Some(UNDONE) => remove_files(&root),
        // looked, but changed nothing: leave nothing behind
        Ok(_) if admin && !root.join("backup.xml").exists() && !root.join("Tools").exists() => remove_files(&root),
        Ok(_) if admin => {}
        // the start screen leaves nothing either, except the file manager if that is still open
        Ok(_) => {
            for part in ["engine.ps1", "tweaks.ps1", "quantos-app.ps1", "QuantOSPanel.exe", "LICENSE"] {
                let _ = std::fs::remove_file(app.join(part));
            }
            let _ = std::fs::remove_dir_all(app.join("tools"));
            let _ = std::fs::remove_dir(&app);
            let _ = std::fs::remove_dir(&root);
        }
    }
}
