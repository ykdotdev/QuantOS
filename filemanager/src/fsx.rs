//! File manager model: locations, entries, fast enumeration (FindFirstFileEx with large fetch,
//! on worker threads), parallel recursive search, an icon/thumbnail worker, formatting helpers
//! and the shell operations (verbs, delete, rename, paste, drag and drop) done the native way.
#![allow(static_mut_refs)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::IWICBitmap;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::UI::Controls::IImageList;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_FS_DONE: u32 = WM_APP + 40;
pub const WM_FS_ICON: u32 = WM_APP + 41;
pub const WM_FS_CHANGED: u32 = WM_APP + 42;

pub const THIS_PC: &str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
pub const HOME: &str = "::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}";
pub const RECYCLE: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
pub const NETWORK: &str = "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";
pub const GALLERY: &str = "::{E88865EA-0E1C-4E20-9AA6-EDCD0212C87C}";

#[derive(Clone, PartialEq, Debug)]
pub enum Loc {
    Home,
    ThisPc,
    Dir(String),
    Shell(String),
    Search(Box<Loc>, String),
}

/// Network location (UNC or mapped drive): probing it can block for seconds, so the UI thread never does.
pub fn is_remote(p: &str) -> bool {
    if p.starts_with("\\\\?\\") {
        return false;
    }
    if p.starts_with("\\\\") || p.starts_with("//") {
        return true;
    }
    let b = p.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        let root = HSTRING::from(format!("{}:\\", b[0] as char));
        return unsafe { GetDriveTypeW(&root) } == 4; // DRIVE_REMOTE
    }
    false
}

/// What went wrong opening a location (shown in the window instead of "This folder is empty").
pub fn load_error(loc: &Loc) -> Option<String> {
    let p = match loc {
        Loc::Dir(p) => p.as_str(),
        Loc::Shell(p) if !p.starts_with("::") && !p.to_lowercase().starts_with("shell:") => p.as_str(),
        _ => return None,
    };
    if p.starts_with("\\\\") && p.trim_start_matches('\\').split('\\').filter(|s| !s.is_empty()).count() < 2 {
        return None; // \\server: a share list, not a folder
    }
    match std::fs::read_dir(p) {
        Ok(_) => None,
        Err(e) => Some(match (e.kind(), e.raw_os_error().unwrap_or(0)) {
            (_, 53 | 64 | 67 | 1203 | 1222 | 1231 | 1232) => "This network location can't be reached.".to_string(),
            (_, 21) => "The drive isn't ready.".to_string(),
            (std::io::ErrorKind::NotFound, _) => "This location doesn't exist.".to_string(),
            (std::io::ErrorKind::PermissionDenied, _) => "You don't have permission to open this folder.".to_string(),
            (_, 267) => "This isn't a folder.".to_string(),
            _ => format!("This location can't be opened ({}).", e),
        }),
    }
}

impl Loc {
    pub fn from_arg(s: &str) -> Loc {
        let t = s.trim().trim_matches('"');
        let up = t.to_uppercase();
        let clsid = up.trim_start_matches("SHELL:").trim_start_matches(':').trim_start_matches(':').to_string();
        if t.is_empty() || up == HOME || clsid == HOME.trim_start_matches("::") {
            return Loc::Home;
        }
        if up == THIS_PC || clsid == THIS_PC.trim_start_matches("::") || up == "SHELL:MYCOMPUTERFOLDER" {
            return Loc::ThisPc;
        }
        let p = std::path::Path::new(t);
        let remote_folder = is_remote(t) && (!t.starts_with("\\\\") || t.trim_start_matches('\\').split('\\').filter(|s| !s.is_empty()).count() >= 2);
        if remote_folder || p.is_dir() {
            let mut s = t.replace('/', "\\");
            if s.len() == 2 && s.ends_with(':') {
                s.push('\\');
            }
            if s.len() > 3 && s.ends_with('\\') {
                s.pop();
            }
            return Loc::Dir(s);
        }
        Loc::Shell(t.to_string())
    }

    pub fn dir(&self) -> Option<&str> {
        match self {
            Loc::Dir(p) => Some(p),
            _ => None,
        }
    }

    pub fn parsing(&self) -> String {
        match self {
            Loc::Home => HOME.into(),
            Loc::ThisPc => THIS_PC.into(),
            Loc::Dir(p) | Loc::Shell(p) => p.clone(),
            Loc::Search(l, _) => l.parsing(),
        }
    }

    pub fn title(&self) -> String {
        match self {
            Loc::Home => "Home".into(),
            Loc::ThisPc => "This PC".into(),
            Loc::Dir(p) if is_remote(p) => p.trim_end_matches('\\').rsplit('\\').next().filter(|s| !s.is_empty()).unwrap_or(p).to_string(),
            Loc::Shell(p) if is_remote(p) => p.clone(),
            Loc::Dir(p) => {
                if p.len() <= 3 {
                    display_name(p)
                } else {
                    std::path::Path::new(p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| p.clone())
                }
            }
            Loc::Shell(p) => display_name(p),
            Loc::Search(l, q) => format!("{} - Search Results in {}", q, l.title()),
        }
    }

    pub fn parent(&self) -> Option<Loc> {
        match self {
            Loc::Dir(p) => match std::path::Path::new(p).parent() {
                Some(pp) if !pp.as_os_str().is_empty() => Some(Loc::Dir(pp.to_string_lossy().to_string())),
                _ => Some(Loc::ThisPc),
            },
            Loc::Search(l, _) => Some((**l).clone()),
            Loc::Shell(p) => {
                let pb = std::path::Path::new(p);
                if pb.exists() {
                    pb.parent().map(|pp| Loc::Dir(pp.to_string_lossy().to_string()))
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

#[derive(Clone, Default)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub dir: bool,
    pub size: u64,
    pub mtime: u64,
    pub attrs: u32,
    pub ext: String,
    /// system image list index: -2 unknown, -1 requested
    pub icon: i32,
    /// 0 not asked, 1 requested, 2 ready (in THUMBS), 3 none
    pub thumb: u8,
    pub sub: String,
    pub bar: Option<f32>,
    pub date: Option<String>,
    pub group: u8,
    pub folder: String,
}

fn wstr(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

fn ext_of(name: &str, dir: bool) -> String {
    if dir {
        return String::new();
    }
    match name.rfind('.') {
        Some(i) if i > 0 => name[i..].to_lowercase(),
        _ => String::new(),
    }
}

/// Walk one directory with the fastest Win32 call (no short names, large buffer).
pub fn find(dir: &str, mut f: impl FnMut(&WIN32_FIND_DATAW)) {
    unsafe {
        let pat = if dir.ends_with('\\') { format!("{}*", dir) } else { format!("{}\\*", dir) };
        let mut fd = WIN32_FIND_DATAW::default();
        let Ok(h) = FindFirstFileExW(&HSTRING::from(pat), FindExInfoBasic, &mut fd as *mut _ as *mut _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH) else { return };
        loop {
            let n = &fd.cFileName;
            let dot = n[0] == b'.' as u16 && (n[1] == 0 || (n[1] == b'.' as u16 && n[2] == 0));
            if !dot {
                f(&fd);
            }
            if FindNextFileW(h, &mut fd).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
}

fn entry_from(dir: &str, fd: &WIN32_FIND_DATAW) -> Entry {
    let name = wstr(&fd.cFileName);
    let isdir = fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    let path = if dir.ends_with('\\') { format!("{}{}", dir, name) } else { format!("{}\\{}", dir, name) };
    Entry {
        ext: ext_of(&name, isdir),
        name,
        path,
        dir: isdir,
        size: ((fd.nFileSizeHigh as u64) << 32) | fd.nFileSizeLow as u64,
        mtime: ((fd.ftLastWriteTime.dwHighDateTime as u64) << 32) | fd.ftLastWriteTime.dwLowDateTime as u64,
        attrs: fd.dwFileAttributes,
        icon: -2,
        ..Default::default()
    }
}

pub fn list_dir(path: &str, hidden: bool) -> Vec<Entry> {
    let mut v = Vec::with_capacity(256);
    find(path, |fd| {
        if !hidden && fd.dwFileAttributes & FILE_ATTRIBUTE_HIDDEN.0 != 0 {
            return;
        }
        v.push(entry_from(path, fd));
    });
    v
}

pub fn display_name(parsing: &str) -> String {
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(&HSTRING::from(parsing), None, &mut pidl, 0, None).is_ok() && !pidl.is_null() {
            let mut fi = SHFILEINFOW::default();
            let r = SHGetFileInfoW(PCWSTR(pidl as *const u16), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut fi), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_DISPLAYNAME);
            ILFree(Some(pidl));
            if r != 0 {
                return wstr(&fi.szDisplayName);
            }
        }
        parsing.to_string()
    }
}

pub fn list_drives() -> Vec<Entry> {
    let mut v = vec![];
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let root = format!("{}:\\", (b'A' + i as u8) as char);
            let mut e = Entry { name: display_name(&root), path: root.clone(), dir: true, icon: -2, group: 0, ..Default::default() };
            let (mut free, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(&HSTRING::from(root.as_str()), Some(&mut free), Some(&mut total), None).is_ok() && total > 0 {
                e.sub = format!("{} free of {}", fmt_bytes(free), fmt_bytes(total));
                e.bar = Some(1.0 - free as f32 / total as f32);
                e.size = total;
            }
            v.push(e);
        }
    }
    v
}

pub fn known(id: &GUID) -> Option<String> {
    unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(crate::apps::pwstr_take) }
}

static mut PINS: Option<Vec<String>> = None;

pub fn invalidate_pins() {
    unsafe { PINS = None };
}

pub fn is_quick_pinned_cached(path: &str) -> bool {
    unsafe {
        if PINS.is_none() {
            PINS = Some(quick_access());
        }
        PINS.as_ref().unwrap().iter().any(|p| p.eq_ignore_ascii_case(path))
    }
}

/// Drop decoded icons and image lists once no file window is open.
pub fn release_caches() {
    let cc = c();
    cc.bitmaps.clear();
    cc.lists.clear();
    unsafe { PINS = None };
}

pub fn quick_access() -> Vec<String> {
    let mut v: Vec<String> = [FOLDERID_Desktop, FOLDERID_Downloads, FOLDERID_Documents, FOLDERID_Pictures, FOLDERID_Music, FOLDERID_Videos]
        .iter()
        .filter_map(known)
        .collect();
    if let Some(extra) = pins_file().and_then(|p| std::fs::read_to_string(p).ok()) {
        for l in extra.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            if !v.iter().any(|x| x.eq_ignore_ascii_case(l)) {
                v.push(l.to_string());
            }
        }
    }
    v
}

fn pins_file() -> Option<String> {
    known(&FOLDERID_LocalAppData).map(|p| format!("{}\\QuantOS\\quickaccess.txt", p))
}

pub fn is_quick_pinned(path: &str) -> bool {
    quick_access().iter().any(|p| p.eq_ignore_ascii_case(path))
}

pub fn toggle_quick_pin(path: &str) {
    let Some(f) = pins_file() else { return };
    let mut lines: Vec<String> = std::fs::read_to_string(&f).unwrap_or_default().lines().map(|s| s.to_string()).collect();
    if let Some(i) = lines.iter().position(|l| l.eq_ignore_ascii_case(path)) {
        lines.remove(i);
    } else {
        lines.push(path.to_string());
    }
    let _ = std::fs::create_dir_all(std::path::Path::new(&f).parent().unwrap());
    let _ = std::fs::write(&f, lines.join("\n"));
}

/// Home: Quick access folders, then recent files (from the Recent folder's shortcuts).
pub fn list_home() -> Vec<Entry> {
    let mut v = vec![];
    for p in quick_access() {
        let name = std::path::Path::new(&p).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or(p.clone());
        v.push(Entry { name, path: p, dir: true, icon: -2, group: 0, sub: "Stored locally".into(), ..Default::default() });
    }
    if let Some(recent) = known(&FOLDERID_Recent) {
        let mut links: Vec<(u64, String)> = vec![];
        find(&recent, |fd| {
            let n = wstr(&fd.cFileName);
            if n.to_lowercase().ends_with(".lnk") {
                let t = ((fd.ftLastWriteTime.dwHighDateTime as u64) << 32) | fd.ftLastWriteTime.dwLowDateTime as u64;
                links.push((t, format!("{}\\{}", recent, n)));
            }
        });
        links.sort_by(|a, b| b.0.cmp(&a.0));
        for (t, lnk) in links.into_iter().take(40) {
            let r = resolve_link(&lnk);
            if r.is_none() {
                crate::log(&format!("home: cannot resolve {}", lnk));
            }
            if let Some(target) = r {
                let tp = std::path::Path::new(&target);
                if tp.is_dir() || !tp.exists() {
                    continue;
                }
                let name = tp.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                let folder = tp.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let size = std::fs::metadata(&target).map(|m| m.len()).unwrap_or(0);
                v.push(Entry { ext: ext_of(&name, false), name, path: target, dir: false, mtime: t, size, icon: -2, group: 1, folder, ..Default::default() });
                if v.iter().filter(|e| e.group == 1).count() >= 20 {
                    break;
                }
            }
        }
    }
    v
}

pub fn resolve_link(lnk: &str) -> Option<String> {
    unsafe {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = sl.cast().ok()?;
        pf.Load(&HSTRING::from(lnk), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        sl.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let s = wstr(&buf);
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
}

/// Any shell namespace folder (Recycle Bin, Network, zip files, Control Panel...).
pub fn list_shell(parsing: &str) -> Vec<Entry> {
    let mut v = vec![];
    unsafe {
        let Ok(folder) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(parsing), None) else { return v };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return v };
        loop {
            let mut items = [None];
            let mut got = 0u32;
            if en.Next(&mut items, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(it) = items[0].take() else { break };
            let name = it.GetDisplayName(SIGDN_NORMALDISPLAY).map(crate::apps::pwstr_take).unwrap_or_default();
            let path = it.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).map(crate::apps::pwstr_take).unwrap_or_default();
            let attrs = it.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM | SFGAO_FILESYSTEM).unwrap_or(SFGAO_FLAGS(0));
            let isdir = attrs.0 & SFGAO_FOLDER.0 != 0 && attrs.0 & SFGAO_STREAM.0 == 0;
            let mut e = Entry { ext: ext_of(&name, isdir), name, path, dir: isdir, icon: -2, ..Default::default() };
            if let Ok(i2) = it.cast::<IShellItem2>() {
                e.size = i2.GetUInt64(&windows::Win32::Storage::EnhancedStorage::PKEY_Size).unwrap_or(0);
                if let Ok(ft) = i2.GetFileTime(&windows::Win32::Storage::EnhancedStorage::PKEY_DateModified) {
                    e.mtime = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
                }
            }
            v.push(e);
        }
    }
    v
}

/// Load a location on a worker thread; the window receives WM_FS_DONE(gen, Box<(Vec<Entry>, Option<String>)>).
pub fn load(hwnd: HWND, gen: u64, loc: Loc, hidden: bool) {
    let h = hwnd.0 as isize;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let v = match &loc {
            Loc::Home => list_home(),
            Loc::ThisPc => list_drives(),
            Loc::Dir(p) => list_dir(p, hidden),
            Loc::Shell(p) => list_shell(p),
            Loc::Search(..) => vec![],
        };
        let err = if v.is_empty() { load_error(&loc) } else { None };
        let b = Box::into_raw(Box::new((v, err)));
        if PostMessageW(HWND(h as _), WM_FS_DONE, WPARAM(gen as usize), LPARAM(b as isize)).is_err() {
            drop(Box::from_raw(b));
        }
        CoUninitialize();
    });
}

// ------------------------------------------------------------------ search

pub struct Search {
    pub cancel: Arc<AtomicBool>,
    pub results: Arc<Mutex<Vec<Entry>>>,
    pub done: Arc<AtomicBool>,
    pub taken: usize,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn wild(pat: &[char], s: &[char]) -> bool {
    match (pat.first(), s.first()) {
        (None, None) => true,
        (Some('*'), _) => wild(&pat[1..], s) || (!s.is_empty() && wild(pat, &s[1..])),
        (Some('?'), Some(_)) => wild(&pat[1..], &s[1..]),
        (Some(a), Some(b)) => a == b && wild(&pat[1..], &s[1..]),
        _ => false,
    }
}

/// Parallel recursive name search under `roots`. Matches stream into `results`.
pub fn search(roots: Vec<String>, query: &str, hidden: bool) -> Search {
    let q = query.trim().to_lowercase();
    let globbed = q.contains('*') || q.contains('?');
    let pat: Vec<char> = q.chars().collect();
    let cancel = Arc::new(AtomicBool::new(false));
    let results = Arc::new(Mutex::new(Vec::new()));
    let done = Arc::new(AtomicBool::new(false));
    let queue = Arc::new(Mutex::new(VecDeque::from(roots)));
    let active = Arc::new(AtomicUsize::new(0));
    let found = Arc::new(AtomicUsize::new(0));
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 6);
    let mut handles = vec![];
    for _ in 0..n {
        let (queue, active, cancel, results, found, q, pat) = (queue.clone(), active.clone(), cancel.clone(), results.clone(), found.clone(), q.clone(), pat.clone());
        handles.push(std::thread::spawn(move || loop {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let dir = {
                let mut qu = queue.lock().unwrap();
                match qu.pop_front() {
                    Some(d) => {
                        active.fetch_add(1, Ordering::SeqCst);
                        d
                    }
                    None => {
                        if active.load(Ordering::SeqCst) == 0 {
                            break;
                        }
                        drop(qu);
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        continue;
                    }
                }
            };
            let mut subs = vec![];
            let mut hits = vec![];
            find(&dir, |fd| {
                if !hidden && fd.dwFileAttributes & FILE_ATTRIBUTE_HIDDEN.0 != 0 {
                    return;
                }
                let name = wstr(&fd.cFileName);
                let isdir = fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                if isdir && fd.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
                    subs.push(if dir.ends_with('\\') { format!("{}{}", dir, name) } else { format!("{}\\{}", dir, name) });
                }
                let ln = name.to_lowercase();
                let ok = if globbed { wild(&pat, &ln.chars().collect::<Vec<_>>()) } else { ln.contains(&q) };
                if ok {
                    let mut e = entry_from(&dir, fd);
                    e.folder = dir.clone();
                    hits.push(e);
                }
            });
            if !hits.is_empty() {
                let k = found.fetch_add(hits.len(), Ordering::Relaxed) + hits.len();
                results.lock().unwrap().extend(hits);
                if k > 20000 {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            if !subs.is_empty() {
                queue.lock().unwrap().extend(subs);
            }
            active.fetch_sub(1, Ordering::SeqCst);
        }));
    }
    let d = done.clone();
    std::thread::spawn(move || {
        for h in handles {
            let _ = h.join();
        }
        d.store(true, Ordering::SeqCst);
    });
    Search { cancel, results, done, taken: 0 }
}

// ------------------------------------------------------------------ icons & thumbnails

pub enum Req {
    Icon { hwnd: isize, gen: u64, idx: usize, path: String, attrs: u32 },
    Thumb { hwnd: isize, gen: u64, idx: usize, path: String, px: i32 },
}

pub struct IconRes {
    pub gen: u64,
    pub idx: usize,
    pub icon: i32,
    pub thumb: isize, // HBITMAP or 0
    pub is_thumb: bool,
}

static mut TX: Option<mpsc::Sender<Req>> = None;

pub fn request(r: Req) {
    unsafe {
        if TX.is_none() {
            let (tx, rx) = mpsc::channel::<Req>();
            TX = Some(tx);
            std::thread::spawn(move || {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                while let Ok(r) = rx.recv() {
                    let (hwnd, res) = match r {
                        Req::Icon { hwnd, gen, idx, path, attrs } => {
                            let mut fi = SHFILEINFOW::default();
                            let ok = SHGetFileInfoW(&HSTRING::from(path), FILE_FLAGS_AND_ATTRIBUTES(attrs), Some(&mut fi), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX) != 0;
                            (hwnd, IconRes { gen, idx, icon: if ok { fi.iIcon } else { 0 }, thumb: 0, is_thumb: false })
                        }
                        Req::Thumb { hwnd, gen, idx, path, px } => {
                            let mut hb = 0isize;
                            if let Ok(f) = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(&HSTRING::from(path), None) {
                                if let Ok(b) = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK) {
                                    hb = b.0 as isize;
                                }
                            }
                            (hwnd, IconRes { gen, idx, icon: 0, thumb: hb, is_thumb: true })
                        }
                    };
                    let b = Box::into_raw(Box::new(res));
                    if PostMessageW(HWND(hwnd as _), WM_FS_ICON, WPARAM(0), LPARAM(b as isize)).is_err() {
                        let r = Box::from_raw(b);
                        if r.thumb != 0 {
                            let _ = DeleteObject(HBITMAP(r.thumb as _));
                        }
                    }
                }
            });
        }
        if let Some(tx) = &TX {
            let _ = tx.send(r);
        }
    }
}

struct Caches {
    types: HashMap<String, String>,
    generic: HashMap<String, i32>,
    lists: HashMap<i32, Option<IImageList>>,
    bitmaps: HashMap<(i32, i32), Option<IWICBitmap>>,
}

static mut C: Option<Caches> = None;

fn c() -> &'static mut Caches {
    unsafe { C.get_or_insert_with(|| Caches { types: HashMap::new(), generic: HashMap::new(), lists: HashMap::new(), bitmaps: HashMap::new() }) }
}

pub const SIL_SMALL: i32 = 1;
pub const SIL_EXTRALARGE: i32 = 2;
pub const SIL_JUMBO: i32 = 4;

/// System image list icon as a WIC bitmap (cached).
pub fn sys_icon(list: i32, idx: i32) -> Option<IWICBitmap> {
    if idx < 0 {
        return None;
    }
    let cc = c();
    if let Some(b) = cc.bitmaps.get(&(list, idx)) {
        return b.clone();
    }
    let il = cc.lists.entry(list).or_insert_with(|| unsafe { SHGetImageList::<IImageList>(list).ok() }).clone();
    let b = il.and_then(|il| unsafe {
        let h = il.GetIcon(idx, 1 /* ILD_TRANSPARENT */).ok()?;
        let b = crate::gfx::from_hicon(h);
        let _ = DestroyIcon(h);
        b
    });
    cc.bitmaps.insert((list, idx), b.clone());
    b
}

/// Shared icon for a folder or an extension (no disk access).
pub fn generic_icon(dir: bool, ext: &str) -> i32 {
    let key = if dir { "<dir>".to_string() } else { ext.to_string() };
    if let Some(&i) = c().generic.get(&key) {
        return i;
    }
    let i = unsafe {
        let mut fi = SHFILEINFOW::default();
        let name = if dir { "folder".to_string() } else { format!("file{}", ext) };
        let attrs = if dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
        SHGetFileInfoW(&HSTRING::from(name), attrs, Some(&mut fi), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES);
        fi.iIcon
    };
    c().generic.insert(key, i);
    i
}

/// Files whose icon lives in the file itself (or customised folders).
pub fn needs_own_icon(e: &Entry) -> bool {
    if e.dir {
        return e.path.len() <= 3 || e.attrs & (FILE_ATTRIBUTE_READONLY.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0 || e.attrs == 0;
    }
    matches!(e.ext.as_str(), ".exe" | ".lnk" | ".ico" | ".url" | ".cur" | ".ani" | ".msc" | ".scr" | ".appref-ms" | ".cpl" | ".website" | ".dll" | "")
}

pub fn is_image(e: &Entry) -> bool {
    matches!(e.ext.as_str(), ".jpg" | ".jpeg" | ".png" | ".gif" | ".bmp" | ".webp" | ".heic" | ".tif" | ".tiff" | ".jfif" | ".mp4" | ".mov" | ".mkv" | ".avi" | ".wmv")
}

pub fn type_name(e: &Entry) -> String {
    if e.dir {
        return if e.path.len() <= 3 { "Local Disk".into() } else { "File folder".into() };
    }
    if let Some(t) = c().types.get(&e.ext) {
        return t.clone();
    }
    let t = unsafe {
        let mut fi = SHFILEINFOW::default();
        let name = format!("file{}", e.ext);
        if SHGetFileInfoW(&HSTRING::from(name), FILE_ATTRIBUTE_NORMAL, Some(&mut fi), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES) != 0 {
            wstr(&fi.szTypeName)
        } else {
            String::new()
        }
    };
    let t = if t.is_empty() { if e.ext.is_empty() { "File".into() } else { format!("{} File", e.ext.trim_start_matches('.').to_uppercase()) } } else { t };
    c().types.insert(e.ext.clone(), t.clone());
    t
}

pub fn fmt_kb(n: u64) -> String {
    unsafe {
        let mut buf = [0u16; 64];
        StrFormatKBSizeW(n as i64, &mut buf);
        wstr(&buf)
    }
}

pub fn fmt_bytes(n: u64) -> String {
    unsafe {
        let mut buf = [0u16; 64];
        if StrFormatByteSizeEx(n, SFBS_FLAGS_ROUND_TO_NEAREST_DISPLAYED_DIGIT, &mut buf).is_ok() {
            return wstr(&buf);
        }
        format!("{} bytes", n)
    }
}

pub fn fmt_date(ft: u64) -> String {
    if ft == 0 {
        return String::new();
    }
    unsafe {
        let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
        let mut lf = FILETIME::default();
        let _ = FileTimeToLocalFileTime(&f, &mut lf);
        let mut st = SYSTEMTIME::default();
        if windows::Win32::System::Time::FileTimeToSystemTime(&lf, &mut st).is_err() {
            return String::new();
        }
        let mut d = [0u16; 64];
        let mut t = [0u16; 64];
        use windows::Win32::Globalization::*;
        GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(&st), PCWSTR::null(), Some(&mut d), PCWSTR::null());
        GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&st), PCWSTR::null(), Some(&mut t));
        format!("{} {}", wstr(&d), wstr(&t))
    }
}

pub fn logical_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    unsafe {
        let r = StrCmpLogicalW(&HSTRING::from(a), &HSTRING::from(b));
        r.cmp(&0)
    }
}

// ------------------------------------------------------------------ shell operations

pub struct Pidl(pub *mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { ILFree(Some(self.0)) };
        }
    }
}

pub fn pidl(parsing: &str) -> Option<Pidl> {
    unsafe {
        let mut p: *mut ITEMIDLIST = std::ptr::null_mut();
        SHParseDisplayName(&HSTRING::from(parsing), None, &mut p, 0, None).ok()?;
        if p.is_null() {
            None
        } else {
            Some(Pidl(p))
        }
    }
}

pub fn item(parsing: &str) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok() }
}

pub fn item_array(paths: &[String]) -> Option<IShellItemArray> {
    let pidls: Vec<Pidl> = paths.iter().filter_map(|p| pidl(p)).collect();
    if pidls.is_empty() {
        return None;
    }
    let raw: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| p.0 as *const _).collect();
    unsafe { SHCreateShellItemArrayFromIDLists(&raw).ok() }
}

pub fn context_menu(hwnd: HWND, paths: &[String]) -> Option<IContextMenu> {
    let arr = item_array(paths)?;
    unsafe { arr.BindToHandler(None, &BHID_SFUIObject).ok() }
}

/// Run a canonical verb ("copy", "cut", "properties", "openas", "delete"...) on items.
pub fn invoke_verb(hwnd: HWND, paths: &[String], verb: &str) -> bool {
    let Some(cm) = context_menu(hwnd, paths) else { return false };
    invoke_on(hwnd, &cm, verb)
}

fn invoke_on(hwnd: HWND, cm: &IContextMenu, verb: &str) -> bool {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return false };
        let _ = cm.QueryContextMenu(m, 0, 1, 0x7FFF, CMF_NORMAL);
        let v = std::ffi::CString::new(verb).unwrap();
        let info = CMINVOKECOMMANDINFO {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd,
            lpVerb: PCSTR(v.as_ptr() as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let ok = crate::files::waiting("verb", || cm.InvokeCommand(&info)).is_ok();
        let _ = DestroyMenu(m);
        ok
    }
}

/// The full classic menu ("Show more options"). Returns the verb when it was one we handle
/// ourselves (rename).
pub fn classic_menu(hwnd: HWND, paths: &[String], pt: POINT, holder: &mut Option<IContextMenu2>) -> Option<String> {
    let cm = context_menu(hwnd, paths)?;
    run_classic(hwnd, &cm, pt, holder, true)
}

pub fn classic_background_menu(hwnd: HWND, folder: &str, pt: POINT, holder: &mut Option<IContextMenu2>) {
    unsafe {
        let Some(p) = pidl(folder) else { return };
        let Ok(desk) = SHGetDesktopFolder() else { return };
        let sf: Result<IShellFolder> = if folder.is_empty() { Ok(desk) } else { desk.BindToObject(p.0, None) };
        let Ok(sf) = sf else { return };
        let Ok(cm) = sf.CreateViewObject::<_, IContextMenu>(hwnd) else { return };
        run_classic(hwnd, &cm, pt, holder, false);
    }
}

fn run_classic(hwnd: HWND, cm: &IContextMenu, pt: POINT, holder: &mut Option<IContextMenu2>, can_rename: bool) -> Option<String> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        let flags = CMF_NORMAL | CMF_EXPLORE | if can_rename { CMF_CANRENAME } else { CMF_NORMAL };
        cm.QueryContextMenu(m, 0, 1, 0x7FFF, flags).ok()?;
        *holder = cm.cast().ok();
        let _ = SetForegroundWindow(hwnd);
        let cmd = crate::files::waiting("windows menu", || TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, None).0);
        *holder = None;
        let mut out = None;
        if cmd > 0 {
            let mut vb = [0u8; 64];
            let _ = cm.GetCommandString((cmd - 1) as usize, GCS_VERBA, None, PSTR(vb.as_mut_ptr()), vb.len() as u32);
            let verb = String::from_utf8_lossy(&vb[..vb.iter().position(|&c| c == 0).unwrap_or(0)]).to_string();
            if verb.eq_ignore_ascii_case("rename") {
                out = Some(verb);
            } else {
                let info = CMINVOKECOMMANDINFO {
                    cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                    hwnd,
                    lpVerb: PCSTR((cmd - 1) as usize as *const u8),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                let _ = crate::files::waiting("menu command", || cm.InvokeCommand(&info));
            }
        }
        let _ = DestroyMenu(m);
        out
    }
}

fn file_op(hwnd: HWND) -> Option<IFileOperation> {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).ok()?;
        let _ = op.SetOwnerWindow(hwnd);
        Some(op)
    }
}

pub fn delete(hwnd: HWND, paths: &[String], permanent: bool) {
    unsafe {
        let (Some(op), Some(arr)) = (file_op(hwnd), item_array(paths)) else { return };
        let flags = if permanent { FOF_ALLOWUNDO.0 as u32 & 0 | FOFX_EARLYFAILURE.0 } else { FOF_ALLOWUNDO.0 as u32 | FOF_NOCONFIRMATION.0 as u32 | FOFX_RECYCLEONDELETE.0 | FOFX_EARLYFAILURE.0 };
        let _ = op.SetOperationFlags(FILEOPERATION_FLAGS(flags));
        if op.DeleteItems(&arr).is_ok() {
            let _ = crate::files::waiting("file operation", || op.PerformOperations());
        }
    }
}

pub fn rename(hwnd: HWND, path: &str, new_name: &str) -> bool {
    unsafe {
        let (Some(op), Some(it)) = (file_op(hwnd), item(path)) else { return false };
        let _ = op.SetOperationFlags(FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 as u32));
        op.RenameItem(&it, &HSTRING::from(new_name), None).is_ok() && crate::files::waiting("file operation", || op.PerformOperations()).is_ok()
    }
}

/// Copies of many local files go to the parallel engine (copy.rs); everything else, and every
/// move, to Windows' own.
pub fn copy_move(hwnd: HWND, paths: &[String], dest: &str, mv: bool) {
    if !mv && crate::copy::candidate(paths, dest) {
        crate::copy::start(hwnd, paths.to_vec(), dest.to_string(), |h, p, d| shell_copy_move(h, p, d, false));
        return;
    }
    shell_copy_move(hwnd, paths, dest, mv);
}

pub fn shell_copy_move(hwnd: HWND, paths: &[String], dest: &str, mv: bool) {
    unsafe {
        let (Some(op), Some(arr), Some(d)) = (file_op(hwnd), item_array(paths), item(dest)) else { return };
        let _ = op.SetOperationFlags(FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 as u32 | FOF_RENAMEONCOLLISION.0 as u32 * 0));
        let ok = if mv { op.MoveItems(&arr, &d) } else { op.CopyItems(&arr, &d) };
        if ok.is_ok() {
            let _ = crate::files::waiting("file operation", || op.PerformOperations());
        }
    }
}

const CF_HDROP: u16 = 15;

fn cf(name: PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

/// Files on the clipboard and whether they were cut.
pub fn clipboard_files() -> Option<(Vec<String>, bool)> {
    unsafe {
        let obj = OleGetClipboard().ok()?;
        let fe = FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let mut med = obj.GetData(&fe).ok()?;
        let hdrop = HDROP(med.u.hGlobal.0);
        let n = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
        let mut v = vec![];
        for i in 0..n {
            let mut buf = [0u16; 1024];
            let len = DragQueryFileW(hdrop, i, Some(&mut buf));
            v.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        ReleaseStgMedium(&mut med);
        let mut cut = false;
        let fe2 = FORMATETC { cfFormat: cf(w!("Preferred DropEffect")), ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        if let Ok(mut m2) = obj.GetData(&fe2) {
            let p = windows::Win32::System::Memory::GlobalLock(m2.u.hGlobal) as *const u32;
            if !p.is_null() {
                cut = *p & DROPEFFECT_MOVE.0 != 0;
                let _ = windows::Win32::System::Memory::GlobalUnlock(m2.u.hGlobal);
            }
            ReleaseStgMedium(&mut m2);
        }
        Some((v, cut))
    }
}

pub fn can_paste() -> bool {
    unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(CF_HDROP as u32).is_ok() }
}

pub fn paste(hwnd: HWND, dest: &str) {
    if let Some((files, cut)) = clipboard_files() {
        if files.is_empty() {
            return;
        }
        copy_move(hwnd, &files, dest, cut);
        if cut {
            unsafe {
                let _ = OleSetClipboard(None);
            }
        }
    }
}

pub fn copy_paths_text(hwnd: HWND, paths: &[String]) {
    let text = paths.iter().map(|p| format!("\"{}\"", p)).collect::<Vec<_>>().join("\r\n");
    unsafe {
        use windows::Win32::System::DataExchange::*;
        use windows::Win32::System::Memory::*;
        if OpenClipboard(hwnd).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
            let _ = GlobalUnlock(h);
            let _ = SetClipboardData(13 /* CF_UNICODETEXT */, HANDLE(h.0));
        }
        let _ = CloseClipboard();
    }
}

pub fn open_item(hwnd: HWND, path: &str, verb: Option<&str>) {
    unsafe {
        let p = HSTRING::from(path);
        let v = verb.map(HSTRING::from);
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_FLAG_LOG_USAGE,
            hwnd,
            lpVerb: v.as_ref().map(|v| PCWSTR(v.as_ptr())).unwrap_or(PCWSTR::null()),
            lpFile: PCWSTR(p.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = crate::files::waiting("open", || ShellExecuteExW(&mut sei));
    }
}

static DRAGGING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Start a drag of these items (Explorer's own drag images and drop handling).
pub fn drag_out(hwnd: HWND, paths: &[String]) {
    unsafe {
        let Some(arr) = item_array(paths) else { return };
        let Ok(data) = arr.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) else { return };
        *DRAGGING.lock().unwrap() = paths.to_vec();
        let _ = crate::files::waiting("drag", || SHDoDragDrop(hwnd, &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK));
        DRAGGING.lock().unwrap().clear();
    }
}

/// A drop of our own dragged items onto their own folder (a no-op move) or onto one of themselves.
fn pointless_drop(folder: &str, keys: MODIFIERKEYS_FLAGS) -> bool {
    let d = DRAGGING.lock().unwrap();
    let f = folder.trim_end_matches('\\').to_lowercase();
    d.iter().any(|p| {
        let p = p.trim_end_matches('\\').to_lowercase();
        let parent = std::path::Path::new(&p).parent().map(|x| x.to_string_lossy().trim_end_matches('\\').to_string()).unwrap_or_default();
        f == p || f.starts_with(&format!("{}\\", p)) || (f == parent && keys.0 & MK_CONTROL.0 == 0)
    })
}

pub fn drop_target_for(hwnd: HWND, folder: &str) -> Option<IDropTarget> {
    unsafe {
        let p = pidl(folder)?;
        let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
        let parent: IShellFolder = SHBindToParent(p.0, Some(&mut child)).ok()?;
        parent.GetUIObjectOf(hwnd, &[child as *const _], None).ok()
    }
}

/// Our window's IDropTarget: forwards to the folder under the cursor (or the open folder).
#[windows::core::implement(IDropTarget)]
pub struct DropTarget {
    pub hwnd: HWND,
    pub resolve: fn(HWND, POINT) -> Option<String>,
    pub state: std::cell::RefCell<(Option<IDropTarget>, Option<String>, Option<IDataObject>)>,
    pub helper: Option<IDropTargetHelper>,
    pub right: std::cell::Cell<bool>, // dragging with the right button: the drop shows a menu
}

impl DropTarget {
    pub fn create(hwnd: HWND, resolve: fn(HWND, POINT) -> Option<String>) -> IDropTarget {
        let helper: Option<IDropTargetHelper> = unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() };
        DropTarget { hwnd, resolve, state: Default::default(), helper, right: Default::default() }.into()
    }

    fn retarget(&self, pt: &POINTL, keys: MODIFIERKEYS_FLAGS, effect: *mut DROPEFFECT) {
        let folder = (self.resolve)(self.hwnd, POINT { x: pt.x, y: pt.y }).filter(|f| !pointless_drop(f, keys));
        let mut st = self.state.borrow_mut();
        if st.1 != folder {
            if let Some(t) = st.0.take() {
                unsafe {
                    let _ = t.DragLeave();
                }
            }
            st.1 = folder.clone();
            if let (Some(f), Some(data)) = (folder, st.2.clone()) {
                if let Some(t) = drop_target_for(self.hwnd, &f) {
                    let mut e = unsafe { *effect };
                    unsafe {
                        let _ = t.DragEnter(&data, keys, *pt, &mut e);
                    }
                    st.0 = Some(t);
                }
            }
        }
        unsafe {
            match &st.0 {
                Some(t) => {
                    if t.DragOver(keys, *pt, effect).is_err() {
                        *effect = DROPEFFECT_NONE;
                    }
                }
                None => *effect = DROPEFFECT_NONE,
            }
        }
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Option<&IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        {
            let mut st = self.state.borrow_mut();
            st.2 = data.cloned();
            st.1 = None;
            st.0 = None;
        }
        if let (Some(h), Some(d)) = (&self.helper, data) {
            let mut p = POINT { x: pt.x, y: pt.y };
            unsafe {
                let _ = h.DragEnter(self.hwnd, d, &mut p, *effect);
            }
        }
        self.retarget(pt, keys, effect);
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.right.set(keys.0 & MK_RBUTTON.0 != 0);
        self.retarget(pt, keys, effect);
        if let Some(h) = &self.helper {
            let mut p = POINT { x: pt.x, y: pt.y };
            unsafe {
                let _ = h.DragOver(&mut p, *effect);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        let mut st = self.state.borrow_mut();
        if let Some(t) = st.0.take() {
            unsafe {
                let _ = t.DragLeave();
            }
        }
        st.1 = None;
        st.2 = None;
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        Ok(())
    }
    fn Drop(&self, data: Option<&IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.retarget(pt, keys, effect);
        // hide the drag image first: the target's Drop can show dialogs or menus
        if let (Some(h), Some(d)) = (&self.helper, data) {
            let mut p = POINT { x: pt.x, y: pt.y };
            unsafe {
                let _ = h.Drop(d, &mut p, *effect);
            }
        }
        let (t, folder) = {
            let mut st = self.state.borrow_mut();
            (st.0.take(), st.1.clone())
        };
        // a plain copy of our own items: these are real files that stay put, so the parallel engine
        // may take it. Drags from other apps can be temporary files: Windows handles those.
        let own = DRAGGING.lock().unwrap().clone();
        if let (Some(t), Some(f)) = (&t, &folder) {
            if !own.is_empty() && !self.right.get() && unsafe { *effect } == DROPEFFECT_COPY && crate::copy::candidate(&own, f) {
                unsafe {
                    let _ = t.DragLeave();
                }
                copy_move(self.hwnd, &own, f, false);
                let mut st = self.state.borrow_mut();
                st.1 = None;
                st.2 = None;
                return Ok(());
            }
        }
        match (t, data) {
            (Some(t), Some(d)) => unsafe {
                let _ = t.Drop(d, keys, *pt, effect);
            },
            _ => unsafe { *effect = DROPEFFECT_NONE },
        }
        let mut st = self.state.borrow_mut();
        st.1 = None;
        st.2 = None;
        Ok(())
    }
}

/// Watch a folder for changes (WM_FS_CHANGED). Returns the registration id.
pub fn watch(hwnd: HWND, parsing: &str) -> u32 {
    unsafe {
        let Some(p) = pidl(parsing) else { return 0 };
        let e = SHChangeNotifyEntry { pidl: p.0, fRecursive: FALSE };
        let ev = SHCNE_ALLEVENTS.0 as i32;
        SHChangeNotifyRegister(hwnd, SHCNRF_ShellLevel | SHCNRF_InterruptLevel | SHCNRF_NewDelivery, ev, WM_FS_CHANGED, 1, &e)
    }
}

pub fn unwatch(id: u32) {
    if id != 0 {
        unsafe {
            let _ = SHChangeNotifyDeregister(id);
        }
    }
}
