//! Parallel copy engine for folders with many files.
//!
//! Windows' own engine (IFileOperation) spends most of a many-file copy on per-file shell work, so
//! this copies several files at once with CopyFileExW instead. It is deliberately narrow:
//!   * copies only, never moves, so it never deletes a source file;
//!   * never overwrites: every create is "fail if it exists";
//!   * `plan` refuses anything unusual before a single byte is written (name conflicts, links, cloud,
//!     encrypted or sparse files, drives that aren't local and fixed, unreadable folders, paths too
//!     long for other apps, not enough space) and the caller uses the Windows engine instead;
//!   * files that fail midway are handed to the Windows engine, which shows its usual prompts.
//! There is no undo record for these copies.

use std::collections::HashSet;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the window that asked for a copy when the files are there.
pub const WM_COPY_DONE: u32 = WM_APP + 45;
/// Posted to the window when a copy has to go through the Windows engine: LPARAM = Box<Request>.
pub const WM_COPY_FALLBACK: u32 = WM_APP + 43;
/// Sources, destination folder, and why this engine wouldn't do it.
pub type Request = (Vec<String>, String, &'static str);

/// Below this the Windows engine takes a fraction of a second, and its copies can be undone.
const MIN_FILES: usize = 100;
/// Files this big are limited by the disk: they go one at a time, with progress inside the file.
const BIG: u64 = 8 << 20;
/// Links and cloud files, encrypted, sparse, offline, recall-on-open, recall-on-data-access.
const ODD: u32 = 0x400 | 0x4000 | 0x200 | 0x1000 | 0x40000 | 0x400000;

const CLSID_PROGRESS: GUID = GUID::from_u128(0xF8383852_FCD3_11D1_A6B9_006097DF5BD4);

static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// A copy is still running: the process must not exit yet.
pub fn active() -> bool {
    ACTIVE.load(SeqCst) > 0
}

struct Running;
impl Drop for Running {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, SeqCst);
    }
}

#[derive(Debug)]
pub struct FileJob {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub size: u64,
}

#[derive(Debug)]
pub struct Job {
    dirs: Vec<(PathBuf, PathBuf)>, // parents first
    pub files: Vec<FileJob>,
    tops: Vec<(PathBuf, bool)>, // new items in the destination folder, and whether each is a folder
    dest: PathBuf,
    pub bytes: u64,
    pub threads: usize,
}

#[derive(Default)]
pub struct Ctl {
    pub cancel: AtomicI32, // a BOOL that CopyFileExW polls
    pub paused: AtomicBool,
    pub bytes: AtomicU64,
    pub files: AtomicUsize,
    full: AtomicBool,
    current: Mutex<Option<usize>>,
}

#[derive(Default, Debug)]
pub struct Report {
    pub failed: Vec<usize>, // indexes into Job::files
}

fn wide(p: &Path) -> HSTRING {
    HSTRING::from(p)
}

/// "C:\x" -> "\\?\C:\x": no MAX_PATH limit and no name rewriting.
fn verbatim(p: &str) -> PathBuf {
    PathBuf::from(format!("\\\\?\\{}", p))
}

/// The path as people and the shell write it.
fn plain(p: &Path) -> PathBuf {
    let s = p.as_os_str().to_string_lossy();
    s.strip_prefix("\\\\?\\").map(PathBuf::from).unwrap_or_else(|| p.to_path_buf())
}

fn drive_of(p: &str) -> Option<char> {
    let b = p.as_bytes();
    (b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then(|| b[0].to_ascii_uppercase() as char)
}

fn is_fixed(d: char) -> bool {
    unsafe { GetDriveTypeW(&HSTRING::from(format!("{}:\\", d))) == 3 }
}

/// Spinning disks get slower with parallel access; unknown counts as spinning.
fn seeks(d: char) -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(h: *mut c_void, code: u32, inp: *const c_void, ilen: u32, out: *mut c_void, olen: u32, ret: *mut u32, ov: *mut c_void) -> i32;
    }
    unsafe {
        let Ok(h) = CreateFileW(&HSTRING::from(format!("\\\\.\\{}:", d)), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { return true };
        let query = [7u32, 0, 0]; // StorageDeviceSeekPenaltyProperty
        let mut out = [0u32; 3]; // version, size, IncursSeekPenalty
        let mut ret = 0u32;
        let ok = DeviceIoControl(h.0, 0x2D1400, query.as_ptr() as _, 12, out.as_mut_ptr() as _, 12, &mut ret, std::ptr::null_mut());
        let _ = CloseHandle(h);
        ok == 0 || out[2] as u8 != 0
    }
}

/// Cheap test for the UI thread: could this copy be worth planning at all?
pub fn candidate(paths: &[String], dest: &str) -> bool {
    let local = |p: &str| drive_of(p).is_some();
    if !(local(dest) || (dest.len() == 3 && dest.ends_with(":\\"))) || paths.is_empty() || !paths.iter().all(|p| local(p)) {
        return false;
    }
    let mut drives: HashSet<char> = paths.iter().filter_map(|p| drive_of(p)).collect();
    drives.insert(dest.as_bytes()[0].to_ascii_uppercase() as char);
    drives.into_iter().all(is_fixed) && (paths.len() >= MIN_FILES || paths.iter().any(|p| Path::new(p).is_dir()))
}

/// List everything to copy, or say why the Windows engine has to do it. Writes nothing.
pub fn plan(paths: &[String], dest: &str) -> std::result::Result<Job, &'static str> {
    let lower = |s: &str| s.trim_end_matches('\\').to_lowercase();
    let dest = dest.trim_end_matches('\\');
    let dv = if dest.len() == 2 { verbatim(&format!("{}\\", dest)) } else { verbatim(dest) };
    if !dv.is_dir() {
        return Err("destination is not a folder");
    }
    let mut job = Job { dirs: vec![], files: vec![], tops: vec![], dest: dv.clone(), bytes: 0, threads: 1 };
    let mut names = HashSet::new();
    let mut stack: Vec<(PathBuf, PathBuf)> = vec![];
    let too_long = |p: &Path, max: usize| p.as_os_str().encode_wide().count() - 4 >= max;
    let add = |job: &mut Job, stack: &mut Vec<(PathBuf, PathBuf)>, src: PathBuf, dst: PathBuf, md: &std::fs::Metadata| {
        if md.file_attributes() & ODD != 0 {
            return Err("link, cloud, encrypted or sparse item");
        }
        if md.is_dir() {
            if too_long(&dst, 248) {
                return Err("path too long");
            }
            job.dirs.push((src.clone(), dst.clone()));
            stack.push((src, dst));
        } else {
            if too_long(&dst, 260) {
                return Err("path too long");
            }
            job.bytes += md.len();
            job.files.push(FileJob { src, dst, size: md.len() });
        }
        Ok(())
    };
    for p in paths {
        let p = p.trim_end_matches('\\');
        let src = verbatim(p);
        let name = src.file_name().ok_or("no file name")?.to_os_string();
        if !names.insert(name.to_string_lossy().to_lowercase()) {
            return Err("two items with the same name");
        }
        if format!("{}\\", lower(dest)).starts_with(&format!("{}\\", lower(p))) {
            return Err("destination is inside the source");
        }
        let md = std::fs::symlink_metadata(&src).map_err(|_| "source not readable")?;
        let dst = dv.join(&name);
        match std::fs::symlink_metadata(&dst) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err("name already exists in the destination"),
        }
        job.tops.push((dst.clone(), md.is_dir()));
        add(&mut job, &mut stack, src, dst, &md)?;
    }
    while let Some((s, d)) = stack.pop() {
        for e in std::fs::read_dir(&s).map_err(|_| "unreadable folder")? {
            let e = e.map_err(|_| "unreadable folder")?;
            let md = e.metadata().map_err(|_| "unreadable item")?; // from the listing, no extra disk access
            add(&mut job, &mut stack, e.path(), d.join(e.file_name()), &md)?;
        }
    }
    if job.files.len() < MIN_FILES {
        return Err("few files");
    }
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&wide(&dv), Some(&mut free), None, None) }.map_err(|_| "free space unknown")?;
    // a cluster per item on top of the data, plus some room to spare
    if free < job.bytes + (job.files.len() + job.dirs.len()) as u64 * 4096 + (64 << 20) {
        return Err("not enough space");
    }
    // FAT drives can't hold alternate streams ("downloaded from the internet" marks): let Windows ask
    let mut fs = 0u32;
    let root = HSTRING::from(format!("{}\\", &dest[..2]));
    unsafe { GetVolumeInformationW(&root, None, None, None, Some(&mut fs), None) }.map_err(|_| "file system unknown")?;
    if fs & 0x40000 == 0 {
        return Err("destination can't hold extra file data");
    }
    let mut drives: HashSet<char> = paths.iter().filter_map(|p| drive_of(p)).collect();
    drives.insert(dest.as_bytes()[0].to_ascii_uppercase() as char);
    if !drives.into_iter().any(seeks) {
        job.threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(2, 4);
    }
    Ok(job)
}

struct Tick<'a> {
    ctl: &'a Ctl,
    seen: u64,
}

unsafe extern "system" fn on_progress(_: i64, done: i64, _: i64, _: i64, _: u32, _: LPPROGRESS_ROUTINE_CALLBACK_REASON, _: HANDLE, _: HANDLE, data: *const c_void) -> u32 {
    let t = &mut *(data as *mut Tick);
    t.ctl.bytes.fetch_add((done as u64).saturating_sub(t.seen), SeqCst);
    t.seen = t.seen.max(done as u64);
    wait_while_paused(t.ctl);
    if t.ctl.cancel.load(SeqCst) != 0 { 1 } else { 0 } // PROGRESS_CANCEL, PROGRESS_CONTINUE
}

fn wait_while_paused(ctl: &Ctl) {
    while ctl.paused.load(SeqCst) && ctl.cancel.load(SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Create all the folders, or none of them.
pub fn make_dirs(job: &Job) -> std::result::Result<(), &'static str> {
    for (i, (s, d)) in job.dirs.iter().enumerate() {
        // the source as template carries its attributes over, like the Windows engine does
        if unsafe { CreateDirectoryExW(&wide(s), &wide(d), None) }.is_err() {
            for (_, d) in job.dirs[..i].iter().rev() {
                unsafe {
                    // a read-only folder can't be removed; these are ours and still empty
                    let _ = SetFileAttributesW(&wide(d), FILE_ATTRIBUTE_NORMAL);
                }
                let _ = std::fs::remove_dir(d);
            }
            return Err("could not create a folder");
        }
    }
    Ok(())
}

/// Copy the files. Blocks until done, cancelled or the disk is full.
pub fn run(job: &Job, ctl: &Ctl) -> Report {
    let next = AtomicUsize::new(0);
    let big = Mutex::new(());
    let failed = Mutex::new(vec![]);
    std::thread::scope(|sc| {
        for _ in 0..job.threads {
            sc.spawn(|| loop {
                wait_while_paused(ctl);
                if ctl.cancel.load(SeqCst) != 0 {
                    break;
                }
                let i = next.fetch_add(1, SeqCst);
                let Some(f) = job.files.get(i) else { break };
                if ctl.full.load(SeqCst) {
                    failed.lock().unwrap().push(i);
                    continue;
                }
                let _one = (f.size >= BIG).then(|| big.lock().unwrap());
                *ctl.current.lock().unwrap() = Some(i);
                let mut tick = Tick { ctl, seen: 0 };
                let cb: LPPROGRESS_ROUTINE = if f.size >= BIG { Some(on_progress) } else { None };
                const COPY_FILE_FAIL_IF_EXISTS: u32 = 1;
                let r = unsafe { CopyFileExW(&wide(&f.src), &wide(&f.dst), cb, Some(&mut tick as *mut _ as *const c_void), Some(ctl.cancel.as_ptr() as *mut BOOL), COPY_FILE_FAIL_IF_EXISTS) };
                match r {
                    Ok(()) => {
                        ctl.bytes.fetch_add(f.size.saturating_sub(tick.seen), SeqCst);
                        ctl.files.fetch_add(1, SeqCst);
                    }
                    Err(_) if ctl.cancel.load(SeqCst) != 0 => break,
                    Err(e) => {
                        if e.code() == ERROR_DISK_FULL.to_hresult() || e.code() == ERROR_HANDLE_DISK_FULL.to_hresult() {
                            ctl.full.store(true, SeqCst);
                        }
                        failed.lock().unwrap().push(i);
                    }
                }
            });
        }
    });
    let mut failed = failed.into_inner().unwrap();
    failed.sort();
    Report { failed }
}

fn shell_item(p: &Path) -> Option<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&wide(&plain(p)), None).ok() }
}

fn notify(job: &Job) {
    unsafe {
        // one message per item is only worth it for a few; for many, "this folder changed" says it all
        for (p, dir) in job.tops.iter().filter(|_| job.tops.len() <= 50) {
            SHChangeNotify(if *dir { SHCNE_MKDIR } else { SHCNE_CREATE }, SHCNF_PATHW, Some(wide(&plain(p)).as_ptr() as *const _), None);
        }
        SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW, Some(wide(&plain(&job.dest)).as_ptr() as *const _), None);
    }
}

/// Windows' progress window (the one File Explorer shows), with pause and cancel.
struct Dialog(IOperationsProgressDialog);

impl Dialog {
    fn open(job: &Job) -> Option<Dialog> {
        unsafe {
            let d: IOperationsProgressDialog = CoCreateInstance(&CLSID_PROGRESS, None, CLSCTX_INPROC_SERVER).ok()?;
            const ENABLE_PAUSE: u32 = 0x80;
            d.StartProgressDialog(HWND::default(), ENABLE_PAUSE).ok()?;
            let _ = d.SetOperation(SPACTION_COPYING);
            let _ = d.SetMode(1); // PDM_RUN
            let from = job.dirs.first().map(|x| &x.0).or(job.files.first().map(|f| &f.src)).and_then(|p| p.parent()).and_then(shell_item);
            let _ = d.UpdateLocations(from.as_ref(), shell_item(&job.dest).as_ref(), None);
            Some(Dialog(d))
        }
    }
    fn update(&self, job: &Job, ctl: &Ctl) {
        unsafe {
            let (b, n) = (ctl.bytes.load(SeqCst), ctl.files.load(SeqCst) as u64);
            // files count as well as bytes, so thousands of tiny files still move the bar
            let per = 64 * 1024;
            let total = job.bytes + job.files.len() as u64 * per;
            let _ = self.0.UpdateProgress(b + n * per, total, b, job.bytes, n, job.files.len() as u64);
            let current = *ctl.current.lock().unwrap();
            if let Some(it) = current.and_then(|i| shell_item(&job.files[i].src)) {
                let _ = self.0.UpdateLocations(None, None, &it);
            }
            match self.0.GetOperationStatus() {
                Ok(PDOPS_CANCELLED) | Ok(PDOPS_STOPPED) => ctl.cancel.store(1, SeqCst),
                Ok(s) => ctl.paused.store(s == PDOPS_PAUSED, SeqCst),
                _ => {}
            }
        }
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.StopProgressDialog();
        }
    }
}

fn pump() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

/// Run the copy with a progress window once it has taken more than a moment.
pub fn run_with_ui(job: &Job, ctl: &Ctl) -> Report {
    std::thread::scope(|sc| {
        let worker = sc.spawn(|| run(job, ctl));
        let start = Instant::now();
        let mut dialog: Option<Dialog> = None;
        let mut tried = false;
        while !worker.is_finished() {
            std::thread::sleep(Duration::from_millis(if tried { 60 } else { 5 }));
            pump();
            if !tried && start.elapsed() > Duration::from_millis(700) {
                tried = true;
                dialog = Dialog::open(job);
            }
            if let Some(d) = &dialog {
                d.update(job, ctl);
            }
        }
        drop(dialog);
        worker.join().unwrap_or_default()
    })
}

/// Files that failed: the Windows engine tries them again and asks (retry, skip, admin rights).
fn hand_over(job: &Job, failed: &[usize]) {
    let mut gone = vec![];
    unsafe {
        let op: Option<IFileOperation> = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).ok();
        let mut any = false;
        for &i in failed {
            let f = &job.files[i];
            let queued = match (&op, shell_item(&f.src), f.dst.parent().and_then(shell_item)) {
                (Some(op), Some(s), Some(d)) => op.CopyItem(&s, &d, None, None).is_ok(),
                _ => false,
            };
            any |= queued;
            if !queued {
                gone.push(plain(&f.src).to_string_lossy().to_string());
            }
        }
        if let (Some(op), true) = (&op, any) {
            let _ = op.PerformOperations();
        }
        if !gone.is_empty() {
            let more = if gone.len() > 10 { format!("\n...and {} more", gone.len() - 10) } else { String::new() };
            let text = format!("{} could not be copied, because it was moved, renamed or deleted during the copy:\n\n{}{}", if gone.len() == 1 { "This file".to_string() } else { format!("{} files", gone.len()) }, gone[..gone.len().min(10)].join("\n"), more);
            MessageBoxW(None, &HSTRING::from(text), w!("Copy"), MB_ICONWARNING | MB_SETFOREGROUND);
        }
    }
}

/// Copy `paths` into `dest` on a background thread. Copies this engine won't do come back to the
/// window as WM_COPY_FALLBACK; if the window is gone by then, `windows_engine` runs them here.
pub fn start(hwnd: HWND, paths: Vec<String>, dest: String, windows_engine: fn(HWND, &[String], &str)) {
    ACTIVE.fetch_add(1, SeqCst);
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let _running = Running;
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let job = plan(&paths, &dest).and_then(|j| make_dirs(&j).map(|_| j));
        match job {
            Ok(job) => {
                let ctl = Ctl::default();
                let r = run_with_ui(&job, &ctl);
                unsafe {
                    let _ = PostMessageW(HWND(h as _), WM_COPY_DONE, WPARAM(0), LPARAM(0));
                }
                notify(&job);
                if !r.failed.is_empty() && ctl.cancel.load(SeqCst) == 0 {
                    hand_over(&job, &r.failed);
                    notify(&job);
                }
            }
            Err(why) => unsafe {
                let b: *mut Request = Box::into_raw(Box::new((paths, dest, why)));
                if PostMessageW(HWND(h as _), WM_COPY_FALLBACK, WPARAM(0), LPARAM(b as isize)).is_err() {
                    let b = Box::from_raw(b);
                    windows_engine(HWND::default(), &b.0, &b.1);
                }
            },
        }
        unsafe { CoUninitialize() };
    });
}
