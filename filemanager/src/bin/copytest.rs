//! copytest DIR check        safety and fidelity tests of copy.rs, compared with the Windows engine
//! copytest DIR bench N      timings against the Windows engine, N rounds
//! copytest DIR ui SRC       one copy with the progress window (for looking at it)
#![allow(dead_code)]
#[path = "../copy.rs"]
mod copy;

use std::collections::BTreeMap;
use std::fs;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

fn s(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

fn shell(src: &Path, dest: &Path, silent: bool) {
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).unwrap();
        let f = if silent { FOF_NOCONFIRMATION.0 | FOF_SILENT.0 | FOF_NOERRORUI.0 } else { FOF_ALLOWUNDO.0 };
        op.SetOperationFlags(FILEOPERATION_FLAGS(f as u32)).unwrap();
        let a: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(src), None).unwrap();
        let b: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(dest), None).unwrap();
        op.CopyItem(&a, &b, None, None).unwrap();
        op.PerformOperations().unwrap();
    }
}

fn fast(src: &Path, dest: &Path) -> copy::Report {
    let job = copy::plan(&[s(src)], &s(dest)).expect("plan");
    copy::make_dirs(&job).expect("dirs");
    copy::run_with_ui(&job, &copy::Ctl::default())
}

fn fresh(p: &Path) -> PathBuf {
    let _ = Command::new("cmd").args(["/c", "rd", "/s", "/q"]).arg(p).output();
    assert!(!p.exists(), "could not clear {:?}", p);
    fs::create_dir_all(p).unwrap();
    p.to_path_buf()
}

/// relative path -> (attributes, modified time, size, content, zone stream)
type Snap = BTreeMap<String, (u32, u64, u64, Vec<u8>, Option<Vec<u8>>)>;
fn snap(root: &Path) -> Snap {
    fn go(root: &Path, d: &Path, m: &mut Snap) {
        for e in fs::read_dir(d).unwrap() {
            let e = e.unwrap();
            let md = fs::symlink_metadata(e.path()).unwrap();
            let body = if md.is_dir() { vec![] } else { fs::read(e.path()).unwrap() };
            let zone = fs::read(format!("{}:Zone.Identifier", s(&e.path()))).ok();
            m.insert(s(e.path().strip_prefix(root).unwrap()), (md.file_attributes(), md.last_write_time(), md.len(), body, zone));
            if md.is_dir() {
                go(root, &e.path(), m);
            }
        }
    }
    let mut m = Snap::new();
    go(root, root, &mut m);
    m
}

fn diff(a: &Snap, b: &Snap) -> Vec<String> {
    let mut v = vec![];
    for (k, x) in a {
        match b.get(k) {
            None => v.push(format!("missing: {k}")),
            Some(y) => {
                if x.0 != y.0 { v.push(format!("attributes {:#x} / {:#x}: {k}", x.0, y.0)) }
                if x.1 != y.1 { v.push(format!("modified time differs by {} ms{}: {k}", (y.1 as i64 - x.1 as i64) / 10000, if x.0 & 0x10 != 0 { " (folder)" } else { "" })) }
                if x.2 != y.2 || x.3 != y.3 { v.push(format!("CONTENT: {k}")) }
                if x.4 != y.4 { v.push(format!("zone stream: {k}")) }
            }
        }
    }
    v.extend(b.keys().filter(|k| !a.contains_key(*k)).map(|k| format!("extra: {k}")));
    v
}

fn attrib(p: &Path, flags: &[&str]) {
    assert!(Command::new("attrib").args(flags).arg(p).status().unwrap().success());
}

fn tree(root: &Path) -> PathBuf {
    let t = root.join("tree");
    fs::create_dir_all(t.join("empty").join("deeper")).unwrap();
    for i in 0..300usize {
        let d = t.join(format!("d{}", i % 7)).join("sub");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join(format!("f{i}.bin")), (0..i * 37).map(|x| (x * 31 + i) as u8).collect::<Vec<_>>()).unwrap();
    }
    fs::write(t.join("zero.txt"), b"").unwrap();
    fs::write(t.join("हिन्दी 文件 🚀.txt"), b"unicode").unwrap();
    fs::write(t.join("big.bin"), (0..30usize << 20).map(|x| (x ^ (x >> 9)) as u8).collect::<Vec<_>>()).unwrap();
    for n in ["hidden.txt", "readonly.txt", "system.txt", "web.txt"] {
        fs::write(t.join(n), n).unwrap();
    }
    fs::write(format!("{}:Zone.Identifier", s(&t.join("web.txt"))), b"[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    attrib(&t.join("hidden.txt"), &["+h"]);
    attrib(&t.join("readonly.txt"), &["+r"]);
    attrib(&t.join("system.txt"), &["+s", "+h"]);
    attrib(&t.join("d1"), &["+h"]);
    attrib(&t.join("d2"), &["+r"]);
    std::thread::sleep(Duration::from_millis(1200));
    t
}

static mut BAD: u32 = 0;
fn check(name: &str, ok: bool, more: String) {
    println!("{} {name}{}", if ok { "PASS" } else { "FAIL" }, if more.is_empty() { String::new() } else { format!("  [{more}]") });
    if !ok {
        unsafe { BAD += 1 }
    }
}

fn refused(name: &str, paths: &[String], dest: &Path, want: &str) {
    let before = snap(dest);
    match copy::plan(paths, &s(dest)) {
        Err(e) => check(name, e == want && diff(&before, &snap(dest)).is_empty(), e.to_string()),
        Ok(_) => check(name, false, "was accepted".into()),
    }
}

fn checks(root: &Path) {
    let root = fresh(&root.join("check"));
    let t = tree(&root);
    let original = snap(&t);

    // fidelity, next to what Windows produces
    let (a, b) = (fresh(&root.join("win")), fresh(&root.join("fast")));
    shell(&t, &a, true);
    let r = fast(&t, &b);
    check("no failures on a healthy tree", r.failed.is_empty(), String::new());
    let d = diff(&snap(&a), &snap(&b));
    check("same result as the Windows engine", d.iter().all(|x| x.contains("(folder)")), format!("{} differences, first: {:?}", d.len(), &d[..d.len().min(6)]));
    check("same content as the source", !diff(&original, &snap(&b.join("tree"))).iter().any(|x| !x.contains("time")), String::new());

    // refusals: nothing may be written
    refused("name conflict", &[s(&t)], &b, "name already exists in the destination");
    refused("copy into the same folder", &[s(&t)], &root, "name already exists in the destination");
    refused("copy into itself", &[s(&t)], &t.join("empty"), "destination is inside the source");
    let e = fresh(&root.join("e"));
    refused("few files", &[s(&t.join("d0"))], &e, "few files");
    fs::create_dir_all(root.join("other")).unwrap();
    fs::create_dir_all(root.join("other").join("TREE")).unwrap();
    refused("same name twice", &[s(&t), s(&root.join("other").join("TREE"))], &e, "two items with the same name");
    refused("missing source", &[s(&root.join("nope"))], &e, "source not readable");
    let j = t.join("junction");
    Command::new("cmd").args(["/c", "mklink", "/j"]).arg(&j).arg(root.join("other")).output().unwrap();
    assert!(j.exists());
    refused("tree with a junction", &[s(&t)], &e, "link, cloud, encrypted or sparse item");
    fs::remove_dir(&j).unwrap();
    let sp = t.join("sparse.bin");
    fs::write(&sp, b"x").unwrap();
    Command::new("fsutil").args(["sparse", "setflag"]).arg(&sp).output().unwrap();
    if fs::metadata(&sp).unwrap().file_attributes() & 0x200 != 0 {
        refused("tree with a sparse file", &[s(&t)], &e, "link, cloud, encrypted or sparse item");
    } else {
        println!("SKIP sparse file (could not make one)");
    }
    fs::remove_file(&sp).unwrap();
    let long = fresh(&root.join("l".repeat(230 - s(&root).len())));
    refused("destination path too long", &[s(&t)], &long, "path too long");
    let locked_dir = t.join("d3");
    let user = std::env::var("USERNAME").unwrap();
    Command::new("icacls").arg(&locked_dir).args(["/deny", &format!("{user}:(RD)")]).output().unwrap();
    refused("unreadable folder", &[s(&t)], &e, "unreadable folder");
    Command::new("icacls").arg(&locked_dir).args(["/remove:d", &user]).output().unwrap();

    // a folder appears between planning and copying: everything is rolled back
    let g = fresh(&root.join("g"));
    let job = copy::plan(&[s(&t)], &s(&g)).unwrap();
    fs::create_dir_all(g.join("tree").join("d5")).unwrap();
    fs::write(g.join("tree").join("d5").join("mine.txt"), b"mine").unwrap();
    let before = snap(&g);
    check("folder conflict after planning", copy::make_dirs(&job).is_err() && diff(&before, &snap(&g)).is_empty(), String::new());

    // a file appears: it must not be overwritten. Another is locked: it must be reported.
    let h = fresh(&root.join("h"));
    let job = copy::plan(&[s(&t)], &s(&h)).unwrap();
    copy::make_dirs(&job).unwrap();
    fs::write(h.join("tree").join("zero.txt"), b"precious").unwrap();
    let lock = fs::OpenOptions::new().read(true).share_mode(0).open(t.join("hidden.txt")).unwrap();
    let r = copy::run(&job, &copy::Ctl::default());
    drop(lock);
    let mut f: Vec<String> = r.failed.iter().map(|&i| s(Path::new(job.files[i].dst.file_name().unwrap()))).collect();
    f.sort();
    check("conflict and locked file reported", f == ["hidden.txt", "zero.txt"], format!("{f:?}"));
    check("existing file not overwritten", fs::read(h.join("tree").join("zero.txt")).unwrap() == b"precious", String::new());
    check("the rest was copied", snap(&h.join("tree")).len() == original.len() - 1, String::new());

    // cancel at many moments: no partial files, source untouched
    let mut bad = vec![];
    let mut stopped = 0;
    for k in 0..40u64 {
        let c = fresh(&root.join("c"));
        let job = copy::plan(&[s(&t)], &s(&c)).unwrap();
        copy::make_dirs(&job).unwrap();
        let ctl = copy::Ctl::default();
        std::thread::scope(|sc| {
            sc.spawn(|| {
                std::thread::sleep(Duration::from_micros(k * 1500));
                ctl.cancel.store(1, SeqCst);
            });
            let r = copy::run(&job, &ctl);
            if !r.failed.is_empty() { bad.push(format!("{} failed", r.failed.len())) }
        });
        let got = snap(&c.join("tree"));
        if got.len() < original.len() { stopped += 1 }
        bad.extend(got.iter().filter(|(k, v)| v.0 & 0x10 == 0 && original[*k].3 != v.3).map(|(k, _)| format!("partial {k}")));
    }
    check("40 cancels leave no partial files", bad.is_empty() && stopped > 5, format!("{stopped} stopped early; {bad:?}"));

    // pause really stops, resume finishes
    let p = fresh(&root.join("p"));
    let job = copy::plan(&[s(&t)], &s(&p)).unwrap();
    copy::make_dirs(&job).unwrap();
    let ctl = copy::Ctl::default();
    ctl.paused.store(true, SeqCst);
    std::thread::scope(|sc| {
        let w = sc.spawn(|| copy::run(&job, &ctl));
        std::thread::sleep(Duration::from_millis(300));
        let held = ctl.files.load(SeqCst) == 0;
        ctl.paused.store(false, SeqCst);
        let r = w.join().unwrap();
        check("pause and resume", held && r.failed.is_empty() && ctl.files.load(SeqCst) == job.files.len() && ctl.bytes.load(SeqCst) == job.bytes, String::new());
    });

    check("source unchanged after everything", diff(&original, &snap(&t)).iter().all(|x| x.contains("(folder)")), String::new());
    fresh(&root);
    println!("{} failed", unsafe { BAD });
}

fn bench(root: &Path, rounds: usize) {
    for (name, n, size) in [("3000x32K", 3000usize, 32768usize), ("10000x4K", 10000, 4096)] {
        let src = root.join(name);
        if !src.exists() {
            let mut x = 0x9E3779B97F4A7C15u64;
            for i in 0..n {
                let d = src.join(format!("d{:03}", i / 100));
                fs::create_dir_all(&d).unwrap();
                let mut b = Vec::with_capacity(size + 8);
                while b.len() < size { x ^= x << 13; x ^= x >> 7; x ^= x << 17; b.extend_from_slice(&x.to_le_bytes()); }
                b.truncate(size);
                fs::write(d.join(format!("f{i:05}.bin")), b).unwrap();
            }
        }
        let modes = ["Windows engine", "QuantOS engine"];
        let mut t = [vec![], vec![]];
        for r in 0..rounds + 1 {
            for j in 0..2 {
                let m = (j + r) % 2;
                let dst = fresh(&root.join("dst"));
                std::thread::sleep(Duration::from_secs(2));
                let at = Instant::now();
                if m == 0 { shell(&src, &dst, false) } else { assert!(fast(&src, &dst).failed.is_empty()) }
                let ms = at.elapsed().as_millis();
                assert_eq!(snap(&dst).iter().filter(|(_, v)| v.0 & 0x10 == 0 && v.2 == size as u64).count(), n);
                if r > 0 { t[m].push(ms) }
            }
        }
        println!("== {name}");
        for (m, v) in modes.iter().zip(&t) {
            let mut o = v.clone();
            o.sort();
            println!("{m}: median {} ms  {v:?}", o[o.len() / 2]);
        }
        fresh(&root.join("dst"));
    }
}

fn main() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let a: Vec<String> = std::env::args().collect();
    let root = PathBuf::from(a[1].replace('/', "\\"));
    match a[2].as_str() {
        "check" => checks(&root),
        "bench" => bench(&root, a[3].parse().unwrap()),
        "threads" => {
            let src = root.join(&a[3]);
            println!("engine would use {} thread(s)", copy::plan(&[s(&src)], &s(&fresh(&root.join("dst")))).unwrap().threads);
            for round in 0..4 {
                for n in [1usize, 2, 4, 8, 0] {
                    let dst = fresh(&root.join("dst"));
                    std::thread::sleep(Duration::from_secs(1));
                    let at = Instant::now();
                    if n == 0 {
                        Command::new("robocopy").arg(&src).arg(dst.join("x")).args(["/e", "/nfl", "/ndl", "/njh", "/njs", "/np"]).output().unwrap();
                    } else {
                        let mut job = copy::plan(&[s(&src)], &s(&dst)).unwrap();
                        let p = at.elapsed().as_millis();
                        job.threads = n;
                        copy::make_dirs(&job).unwrap();
                        let d = at.elapsed().as_millis();
                        assert!(copy::run(&job, &copy::Ctl::default()).failed.is_empty());
                        if round == 3 { println!("  (plan {p} ms, folders {} ms)", d - p) }
                    }
                    if round > 0 { println!("{}: {} ms", if n == 0 { "robocopy".into() } else { format!("{n} threads") }, at.elapsed().as_millis()) }
                }
            }
            fresh(&root.join("dst"));
        }
        // the whole background path, as the app starts it: does it finish and let the process go?
        "start" => {
            let dst = fresh(&root.join("dst"));
            let at = Instant::now();
            copy::start(Default::default(), vec![s(&root.join(&a[3]))], s(&dst), |_, _, _| println!("fell back"));
            while copy::active() && at.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(10));
            }
            println!("still active: {}  after {} ms, {} items", copy::active(), at.elapsed().as_millis(), snap(&dst).len());
        }
        "ui" => {
            let r = fast(Path::new(&a[3].replace('/', "\\")), &fresh(&root.join("dst")));
            println!("{} failed", r.failed.len());
        }
        _ => {}
    }
}
