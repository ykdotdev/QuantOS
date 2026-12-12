//! Installed apps (the same "AppsFolder" list Start uses), pins, window identity and icons.
#![allow(static_mut_refs)]

use crate::gfx;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Graphics::Imaging::IWICBitmap;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub struct App {
    pub id: String,   // AppsFolder parsing name (AUMID or known-folder path)
    pub name: String, // display name
    pub target: Option<String>, // lower-case exe path, when known
}

impl App {
    pub fn parsing(&self) -> String {
        format!("shell:AppsFolder\\{}", self.id)
    }
}

pub struct Apps {
    pub list: Vec<App>,
    by_id: HashMap<String, usize>,
    by_target: HashMap<String, usize>,
    icons: HashMap<(String, u32), Option<IWICBitmap>>,
    pub taskbar_pins: Vec<String>,
    pub start_pins: Vec<String>,
    loaded_at: u64,
}

static mut APPS: Option<Apps> = None;

pub fn a() -> &'static mut Apps {
    unsafe {
        if APPS.is_none() {
            APPS = Some(Apps {
                list: vec![],
                by_id: HashMap::new(),
                by_target: HashMap::new(),
                icons: HashMap::new(),
                taskbar_pins: vec![],
                start_pins: vec![],
                loaded_at: 0,
            });
            let s = APPS.as_mut().unwrap();
            s.reload();
            s.taskbar_pins = read_pins("taskbar.txt", &[
                "Microsoft.Windows.Explorer",
                "MSEdge",
                "Microsoft.WindowsStore_8wekyb3d8bbwe!App",
            ]);
            s.start_pins = read_pins("start.txt", &[
                "MSEdge",
                "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
                "Microsoft.Windows.Explorer",
                "Microsoft.WindowsStore_8wekyb3d8bbwe!App",
                "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
                "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
                "Microsoft.Windows.Photos_8wekyb3d8bbwe!App",
                "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
                "Microsoft.Paint_8wekyb3d8bbwe!App",
            ]);
        }
        APPS.as_mut().unwrap()
    }
}

pub fn pwstr_take(p: PWSTR) -> String {
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn config_dir() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\".into());
    let p = std::path::Path::new(&base).join("QuantOS");
    let _ = std::fs::create_dir_all(&p);
    p
}

fn read_pins(file: &str, defaults: &[&str]) -> Vec<String> {
    match std::fs::read_to_string(config_dir().join(file)) {
        Ok(s) => s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect(),
        Err(_) => defaults.iter().map(|s| s.to_string()).collect(),
    }
}

fn write_pins(file: &str, pins: &[String]) {
    let _ = std::fs::write(config_dir().join(file), pins.join("\r\n"));
}

/// "{GUID}\rest" → known folder path + rest
fn expand_known_folder(p: &str) -> String {
    if p.starts_with('{') {
        if let Some(end) = p.find('}') {
            let g = &p[1..end];
            let valid = g.len() == 36 && g.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() });
            if valid {
                let guid = GUID::from(g);
                unsafe {
                    if let Ok(base) = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None) {
                        let base = pwstr_take(base);
                        return format!("{}{}", base, &p[end + 1..]);
                    }
                }
            }
        }
    }
    p.to_string()
}

impl Apps {
    /// Re-read the app list at most every 30 s (cheap enough to do when Start opens).
    pub fn reload_if_stale(&mut self) {
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        if self.list.is_empty() || now.saturating_sub(self.loaded_at) > 30_000 {
            self.reload();
        }
    }

    pub fn reload(&mut self) {
        self.loaded_at = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        self.list.clear();
        unsafe {
            let Ok(folder) = SHGetKnownFolderItem::<_, IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return };
            let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return };
            loop {
                let mut items = [None];
                let mut n = 0u32;
                if en.Next(&mut items, Some(&mut n)).is_err() || n == 0 {
                    break;
                }
                let Some(it) = items[0].take() else { break };
                let name = it.GetDisplayName(SIGDN_NORMALDISPLAY).map(pwstr_take).unwrap_or_default();
                let id = it.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(pwstr_take).unwrap_or_default();
                if name.is_empty() || id.is_empty() {
                    continue;
                }
                let mut target = None;
                if let Ok(i2) = it.cast::<IShellItem2>() {
                    if let Ok(t) = i2.GetString(&PKEY_Link_TargetParsingPath) {
                        let t = pwstr_take(t);
                        if !t.is_empty() {
                            target = Some(t.to_lowercase());
                        }
                    }
                }
                if target.is_none() && id.to_lowercase().ends_with(".exe") {
                    target = Some(expand_known_folder(&id).to_lowercase());
                }
                self.list.push(App { id, name, target });
            }
        }
        self.list.sort_by_key(|a| a.name.to_lowercase());
        self.by_id.clear();
        self.by_target.clear();
        for (i, ap) in self.list.iter().enumerate() {
            self.by_id.insert(ap.id.to_lowercase(), i);
            if let Some(t) = &ap.target {
                self.by_target.entry(t.clone()).or_insert(i);
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&App> {
        self.by_id.get(&id.to_lowercase()).map(|&i| &self.list[i])
    }

    /// App matching a running window, if it is a known app.
    pub fn for_identity(&self, ident: &Identity) -> Option<&App> {
        if let Some(id) = &ident.aumid {
            if let Some(&i) = self.by_id.get(&id.to_lowercase()) {
                return Some(&self.list[i]);
            }
        }
        if let Some(exe) = &ident.exe {
            if let Some(&i) = self.by_target.get(exe) {
                return Some(&self.list[i]);
            }
            // explorer.exe windows belong to File Explorer
            if exe.ends_with("\\explorer.exe") {
                return self.get("Microsoft.Windows.Explorer");
            }
        }
        None
    }

    pub fn icon(&mut self, parsing: &str, px: u32) -> Option<IWICBitmap> {
        let key = (parsing.to_string(), px);
        if let Some(v) = self.icons.get(&key) {
            return v.clone();
        }
        let bmp = shell_icon(parsing, px);
        self.icons.insert(key, bmp.clone());
        bmp
    }

    pub fn is_taskbar_pinned(&self, id: &str) -> bool {
        self.taskbar_pins.iter().any(|p| p.eq_ignore_ascii_case(id))
    }
    pub fn is_start_pinned(&self, id: &str) -> bool {
        self.start_pins.iter().any(|p| p.eq_ignore_ascii_case(id))
    }
    pub fn toggle_taskbar_pin(&mut self, id: &str) {
        if self.is_taskbar_pinned(id) {
            self.taskbar_pins.retain(|p| !p.eq_ignore_ascii_case(id));
        } else {
            self.taskbar_pins.push(id.to_string());
        }
        write_pins("taskbar.txt", &self.taskbar_pins);
    }
    pub fn toggle_start_pin(&mut self, id: &str) {
        if self.is_start_pinned(id) {
            self.start_pins.retain(|p| !p.eq_ignore_ascii_case(id));
        } else {
            self.start_pins.push(id.to_string());
        }
        write_pins("start.txt", &self.start_pins);
    }
}

pub fn shell_icon(parsing: &str, px: u32) -> Option<IWICBitmap> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok()?;
        let f: IShellItemImageFactory = item.cast().ok()?;
        let hb = f.GetImage(SIZE { cx: px as i32, cy: px as i32 }, SIIGBF_ICONONLY).ok()?;
        let r = gfx::from_hbitmap(hb);
        let _ = DeleteObject(hb);
        r
    }
}

#[derive(Default, Clone)]
pub struct Identity {
    pub aumid: Option<String>,
    pub exe: Option<String>, // lower-case full path
}

pub fn process_exe(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let mut aumid_buf = [0u16; 512];
        let _ = CloseHandle(h);
        let _ = &mut aumid_buf;
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]).to_lowercase())
    }
}

fn process_aumid(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let r = GetApplicationUserModelId(h, &mut len, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(h);
        if r != ERROR_SUCCESS || len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]))
    }
}

pub fn window_identity(hwnd: HWND) -> Identity {
    let mut id = Identity::default();
    unsafe {
        if let Ok(store) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(hwnd) {
            if let Ok(v) = store.GetValue(&PKEY_AppUserModel_ID) {
                let s = v.to_string();
                if !s.is_empty() {
                    id.aumid = Some(s);
                }
            }
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        id.exe = process_exe(pid);
        if id.aumid.is_none() {
            id.aumid = process_aumid(pid);
        }
        // UWP frame windows: the app lives in a child CoreWindow of another process
        if id.aumid.is_none() && id.exe.as_deref().map(|e| e.ends_with("applicationframehost.exe")).unwrap_or(false) {
            let mut child = HWND::default();
            let _ = EnumChildWindows(hwnd, Some(find_core), LPARAM(&mut child as *mut HWND as isize));
            if !child.0.is_null() {
                let mut cpid = 0u32;
                GetWindowThreadProcessId(child, Some(&mut cpid));
                id.aumid = process_aumid(cpid);
                id.exe = process_exe(cpid);
            }
        }
    }
    id
}

unsafe extern "system" fn find_core(h: HWND, lp: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(h, &mut buf);
    if String::from_utf16_lossy(&buf[..n as usize]) == "Windows.UI.Core.CoreWindow" {
        *(lp.0 as *mut HWND) = h;
        return FALSE;
    }
    TRUE
}

pub fn launch(parsing: &str, verb: &str) {
    if verb == "open" && crate::files::try_open(parsing) {
        return;
    }
    unsafe {
        let v = HSTRING::from(verb);
        ShellExecuteW(None, &v, &HSTRING::from(parsing), None, None, SW_SHOWNORMAL);
    }
}

pub fn launch_app(id: &str) {
    launch(&format!("shell:AppsFolder\\{}", id), "open");
}
