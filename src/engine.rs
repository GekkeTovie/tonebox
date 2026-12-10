//! Tonebox runs the official Spotify app as its hidden playback engine.
//!
//! Spotify keeps streaming, the account, the free plan's ads and Spicetify's extensions (that is
//! what keeps this within Spotify's terms); Tonebox starts it without a window, keeps its windows
//! out of sight and the taskbar, and closes it again when Tonebox closes if Tonebox started it.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Windows Tonebox hid, so "show" only brings back the ones it took away.
static HIDDEN: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Where each Spotify window was before Tonebox moved it off the screen: (window, x, y).
static PARKED: Mutex<Vec<(isize, i32, i32)>> = Mutex::new(Vec::new());
const PARK_AT: i32 = -32000;

#[cfg(target_os = "windows")]
mod win {
    use std::ffi::c_void;
    pub type Hwnd = *mut c_void;
    pub type EnumProc = unsafe extern "system" fn(Hwnd, isize) -> i32;
    pub type WinEventProc = unsafe extern "system" fn(*mut c_void, u32, Hwnd, i32, i32, u32, u32);
    #[repr(C)]
    pub struct Msg {
        pub hwnd: Hwnd,
        pub message: u32,
        pub wparam: usize,
        pub lparam: isize,
        pub time: u32,
        pub pt: [i32; 2],
        pub private: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn EnumWindows(f: EnumProc, l: isize) -> i32;
        pub fn GetWindowThreadProcessId(h: Hwnd, pid: *mut u32) -> u32;
        pub fn IsWindowVisible(h: Hwnd) -> i32;
        pub fn ShowWindow(h: Hwnd, cmd: i32) -> i32;
        pub fn GetClassNameW(h: Hwnd, buf: *mut u16, len: i32) -> i32;
        pub fn GetWindow(h: Hwnd, cmd: u32) -> Hwnd;
        pub fn GetWindowLongPtrW(h: Hwnd, index: i32) -> isize;
        pub fn UnhookWinEvent(hook: *mut c_void) -> i32;
        pub fn SetWinEventHook(min: u32, max: u32, module: *mut c_void, f: WinEventProc, pid: u32, tid: u32, flags: u32) -> *mut c_void;
        pub fn MsgWaitForMultipleObjects(n: u32, handles: *const *mut c_void, all: i32, ms: u32, mask: u32) -> u32;
        pub fn PeekMessageW(m: *mut Msg, h: Hwnd, min: u32, max: u32, remove: u32) -> i32;
        pub fn TranslateMessage(m: *const Msg) -> i32;
        pub fn DispatchMessageW(m: *const Msg) -> isize;
        pub fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
        pub fn SetForegroundWindow(h: Hwnd) -> i32;
        pub fn IsIconic(h: Hwnd) -> i32;
        pub fn GetForegroundWindow() -> Hwnd;
        pub fn AttachThreadInput(from: u32, to: u32, attach: i32) -> i32;
        pub fn GetWindowTextW(h: Hwnd, buf: *mut u16, len: i32) -> i32;
        pub fn SetWindowPos(h: Hwnd, after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        pub fn GetWindowRect(h: Hwnd, r: *mut [i32; 4]) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        pub fn CloseHandle(h: *mut c_void) -> i32;
        pub fn QueryFullProcessImageNameW(h: *mut c_void, flags: u32, buf: *mut u16, len: *mut u32) -> i32;
        pub fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
        pub fn Process32FirstW(snap: *mut c_void, e: *mut ProcessEntry) -> i32;
        pub fn Process32NextW(snap: *mut c_void, e: *mut ProcessEntry) -> i32;
        pub fn K32EmptyWorkingSet(h: *mut c_void) -> i32;
        pub fn SetProcessWorkingSetSizeEx(h: *mut c_void, min: usize, max: usize, flags: u32) -> i32;
        pub fn K32GetProcessMemoryInfo(h: *mut c_void, c: *mut MemCounters, cb: u32) -> i32;
        pub fn GetCurrentProcess() -> *mut c_void;
        pub fn CreateMutexW(attr: *mut c_void, owner: i32, name: *const u16) -> *mut c_void;
        pub fn GetLastError() -> u32;
        pub fn GetCurrentThreadId() -> u32;
        pub fn GetCurrentProcessId() -> u32;
    }
    #[repr(C)]
    pub struct ProcessEntry {
        pub size: u32,
        pub usage: u32,
        pub pid: u32,
        pub heap: usize,
        pub module: u32,
        pub threads: u32,
        pub parent: u32,
        pub pri: i32,
        pub flags: u32,
        pub exe: [u16; 260],
    }
    #[repr(C)]
    #[derive(Default)]
    pub struct MemCounters {
        pub cb: u32,
        pub faults: u32,
        pub peak_ws: usize,
        pub ws: usize,
        pub quota: [usize; 4],
        pub pagefile: usize,
        pub peak_pagefile: usize,
    }
    pub const TH32CS_SNAPPROCESS: u32 = 2;
    pub const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    pub const PROCESS_SET_QUOTA: u32 = 0x0100;

    /// Every running process: (id, parent id, program name).
    pub fn processes() -> Vec<(u32, u32, String)> {
        let mut out = vec![];
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return out;
            }
            let mut e: ProcessEntry = std::mem::zeroed();
            e.size = std::mem::size_of::<ProcessEntry>() as u32;
            let mut ok = Process32FirstW(snap, &mut e) != 0;
            while ok {
                let n = e.exe.iter().position(|&c| c == 0).unwrap_or(260);
                out.push((e.pid, e.parent, String::from_utf16_lossy(&e.exe[..n])));
                ok = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        out
    }

    /// Process ids of every running Spotify.exe (engine, renderer, utilities).
    pub fn spotify_pids() -> Vec<u32> {
        let mut out = vec![];
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap as isize == -1 {
                return out;
            }
            let mut e: ProcessEntry = std::mem::zeroed();
            e.size = std::mem::size_of::<ProcessEntry>() as u32;
            let mut ok = Process32FirstW(snap, &mut e) != 0;
            while ok {
                let n = e.exe.iter().position(|&c| c == 0).unwrap_or(260);
                if String::from_utf16_lossy(&e.exe[..n]).eq_ignore_ascii_case("spotify.exe") {
                    out.push(e.pid);
                }
                ok = Process32NextW(snap, &mut e) != 0;
            }
            CloseHandle(snap);
        }
        out
    }

    /// Working set (RAM actually in use) of one process, in bytes.
    pub fn working_set(h: *mut c_void) -> usize {
        let mut c = MemCounters { cb: std::mem::size_of::<MemCounters>() as u32, ..Default::default() };
        unsafe { if K32GetProcessMemoryInfo(h, &mut c, c.cb) != 0 { c.ws } else { 0 } }
    }
    pub const SW_HIDE: i32 = 0;
    pub const SW_SHOWNOACTIVATE: i32 = 4;
    pub const SW_RESTORE: i32 = 9;
    pub const GW_OWNER: u32 = 4;
    pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    /// True when the process behind `pid` is a Spotify.exe. Answers are remembered for
    /// PID_CACHE_S: the watchdog asks about every browser-style window several times a second,
    /// and opening each process to read its name was most of its CPU time.
    pub fn is_spotify(pid: u32) -> bool {
        use std::sync::Mutex;
        use std::time::{Duration, Instant};
        const PID_CACHE_S: u64 = 30;
        static SEEN: Mutex<Vec<(u32, bool, Instant)>> = Mutex::new(Vec::new());
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        seen.retain(|e| e.2.elapsed() < Duration::from_secs(PID_CACHE_S));
        if let Some(e) = seen.iter().find(|e| e.0 == pid) {
            return e.1;
        }
        let yes = is_spotify_uncached(pid);
        seen.push((pid, yes, Instant::now()));
        yes
    }

    fn is_spotify_uncached(pid: u32) -> bool {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return false;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
            CloseHandle(h);
            ok && String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase().ends_with("\\spotify.exe")
        }
    }

    /// Spotify's visible top-level app windows (Chromium frames without an owner).
    /// True for one of Spotify's own top-level app windows (an unowned Chromium frame, not a child).
    pub fn is_spotify_frame(h: Hwnd) -> bool {
        unsafe {
            if !GetWindow(h, GW_OWNER).is_null() || GetWindowLongPtrW(h, GWL_STYLE) & WS_CHILD != 0 {
                return false;
            }
            let mut cls = [0u16; 64];
            let n = GetClassNameW(h, cls.as_mut_ptr(), cls.len() as i32);
            if !String::from_utf16_lossy(&cls[..n.max(0) as usize]).starts_with("Chrome_WidgetWin") {
                return false;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, &mut pid);
            is_spotify(pid)
        }
    }
    pub const GWL_STYLE: i32 = -16;
    pub const WS_CHILD: isize = 0x4000_0000;
    pub const EVENT_OBJECT_SHOW: u32 = 0x8002;
    pub const WINEVENT_SKIPOWNPROCESS: u32 = 2;

    /// Called by Windows the moment any window is shown: a Spotify window is hidden again before
    /// it is ever drawn on screen (no grey flash), as long as Tonebox wants the engine out of sight.
    pub unsafe extern "system" fn on_show(_hook: *mut c_void, _event: u32, h: Hwnd, object: i32, _child: i32, _thread: u32, _time: u32) {
        if object != 0 || h.is_null() || !super::KEEP_HIDDEN.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        if is_spotify_frame(h) {
            unsafe {
                ShowWindow(h, SW_HIDE);
            }
            super::park(h as isize);
            let mut hidden = super::HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
            if !hidden.contains(&(h as isize)) {
                hidden.push(h as isize);
            }
        }
    }

    pub const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;

    /// Called by Windows whenever another window becomes the active one: if that is a hidden
    /// Spotify window (Spotify activates its own window as it starts), the keyboard focus goes
    /// straight back to Tonebox, so typing never disappears into the invisible engine.
    pub unsafe extern "system" fn on_foreground(_hook: *mut c_void, _event: u32, h: Hwnd, object: i32, _child: i32, _thread: u32, _time: u32) {
        if object != 0 || h.is_null() || !super::KEEP_HIDDEN.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        refocus_if_engine(h);
    }

    /// Gives the focus back to Tonebox when this window is one of the hidden engine's windows.
    pub fn refocus_if_engine(fg: Hwnd) {
        unsafe {
            if fg.is_null() || IsWindowVisible(fg) != 0 || !is_spotify_frame(fg) {
                return;
            }
            let Some(me) = own_window() else {
                return;
            };
            let theirs = GetWindowThreadProcessId(fg, std::ptr::null_mut());
            let ours = GetCurrentThreadId();
            AttachThreadInput(ours, theirs, 1);
            SetForegroundWindow(me);
            AttachThreadInput(ours, theirs, 0);
        }
    }

    /// Tonebox's own main window.
    fn own_window() -> Option<Hwnd> {
        unsafe extern "system" fn each(h: Hwnd, l: isize) -> i32 {
            unsafe {
                let out = &mut *(l as *mut Option<isize>);
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, &mut pid);
                if pid != GetCurrentProcessId() || IsWindowVisible(h) == 0 || !GetWindow(h, GW_OWNER).is_null() {
                    return 1;
                }
                let mut t = [0u16; 16];
                let n = GetWindowTextW(h, t.as_mut_ptr(), t.len() as i32);
                if String::from_utf16_lossy(&t[..n.max(0) as usize]) == "Tonebox" {
                    *out = Some(h as isize);
                    return 0;
                }
                1
            }
        }
        let mut out: Option<isize> = None;
        unsafe {
            EnumWindows(each, &mut out as *mut Option<isize> as isize);
        }
        out.map(|h| h as Hwnd)
    }

    /// Sleeps for `ms` while handing Windows' window events to `on_show`.
    pub fn pump(ms: u64) {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        loop {
            let left = end.saturating_duration_since(std::time::Instant::now());
            if left.is_zero() {
                break;
            }
            unsafe {
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, left.as_millis().max(1) as u32, 0x04FF);
                let mut m: Msg = std::mem::zeroed();
                while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, 1) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
        }
    }

    pub fn spotify_windows(visible_only: bool) -> Vec<isize> {
        struct Acc {
            out: Vec<isize>,
            visible_only: bool,
        }
        unsafe extern "system" fn each(h: Hwnd, l: isize) -> i32 {
            let acc = unsafe { &mut *(l as *mut Acc) };
            unsafe {
                if acc.visible_only && IsWindowVisible(h) == 0 {
                    return 1;
                }
                if is_spotify_frame(h) {
                    acc.out.push(h as isize);
                }
            }
            1
        }
        let mut acc = Acc { out: vec![], visible_only };
        unsafe {
            EnumWindows(each, &mut acc as *mut Acc as isize);
        }
        acc.out
    }
}

/// Hides Spotify's own windows (they leave the screen and the taskbar; music keeps playing).
/// Returns how many it hid this time.
pub fn hide_windows() -> usize {
    #[cfg(target_os = "windows")]
    {
        let wins = win::spotify_windows(true);
        let mut hidden = HIDDEN.lock().unwrap();
        for &h in &wins {
            unsafe {
                win::ShowWindow(h as win::Hwnd, win::SW_HIDE);
            }
            park(h);
            if !hidden.contains(&h) {
                hidden.push(h);
            }
        }
        wins.len()
    }
    #[cfg(not(target_os = "windows"))]
    {
        0
    }
}

/// Brings back the windows Tonebox hid.
pub fn show_windows() {
    KEEP_HIDDEN.store(false, Ordering::SeqCst);
    unpark_all();
    #[cfg(target_os = "windows")]
    {
        let hidden: Vec<isize> = std::mem::take(&mut *HIDDEN.lock().unwrap());
        for h in hidden {
            unsafe {
                win::ShowWindow(h as win::Hwnd, win::SW_SHOWNOACTIVATE);
                win::ShowWindow(h as win::Hwnd, win::SW_RESTORE);
            }
        }
    }
}

/// Gives back the windows Tonebox hid, minimized to the taskbar (used when Tonebox closes but
/// Spotify keeps running).
pub fn release_windows() {
    KEEP_HIDDEN.store(false, Ordering::SeqCst);
    unpark_all();
    #[cfg(target_os = "windows")]
    {
        let hidden: Vec<isize> = std::mem::take(&mut *HIDDEN.lock().unwrap());
        for h in hidden {
            unsafe {
                win::ShowWindow(h as win::Hwnd, 7); // SW_SHOWMINNOACTIVE
            }
        }
    }
}

/// Whether a Spotify process is running at all (with or without Tonebox's connection).
pub fn spotify_running() -> bool {
    #[cfg(target_os = "windows")]
    {
        !win::spotify_pids().is_empty()
    }
    #[cfg(not(target_os = "windows"))]
    {
        !linux_spotify_pids().is_empty()
    }
}

/// Every process named `spotify` (a Snap and a Flatpak copy run one too).
#[cfg(not(target_os = "windows"))]
fn linux_spotify_pids() -> Vec<u32> {
    let mut pids = vec![];
    let Ok(dir) = std::fs::read_dir("/proc") else { return pids };
    for e in dir.flatten() {
        let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>() else { continue };
        if std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| c.trim() == "spotify") {
            pids.push(pid);
        }
    }
    pids
}

/// A process's memory in bytes: `VmRSS` from `/proc/<pid>/status`, the closest thing to Windows'
/// working set. A process that ended in the meantime counts as nothing.
#[cfg(not(target_os = "windows"))]
fn linux_rss(pid: u32) -> u64 {
    let Ok(text) = std::fs::read_to_string(format!("/proc/{pid}/status")) else { return 0 };
    text.lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.split_whitespace().next())
        .and_then(|kb| kb.parse::<u64>().ok())
        .map_or(0, |kb| kb * 1024)
}

/// Asks the running engine to quit cleanly over its debugging port (Browser.close), so the
/// session, queue and ad state are saved the way Spotify saves them.
pub fn quit(port: u16) -> bool {
    KEEP_HIDDEN.store(false, Ordering::SeqCst);
    unpark_all();
    let Some(v) = get_json(port, "/json/version") else {
        return false;
    };
    v["webSocketDebuggerUrl"].as_str().is_some_and(|ws| send_once(port, ws, r#"{"id":1,"method":"Browser.close"}"#))
}

/// Puts the engine's page back the way Spotify draws it (used when Tonebox closes and leaves a
/// Spotify running that it didn't start).
pub fn unlean(port: u16) -> bool {
    let Some(list) = get_json(port, "/json") else {
        return false;
    };
    let Some(page) = list.as_array().and_then(|a| a.iter().find(|t| t["url"].as_str().is_some_and(|u| u.contains("xpui")))) else {
        return false;
    };
    let js = "document.getElementById('tonebox-lean')?.remove();try{const H=Spicetify.Platform.History;if(H.location.pathname==='/search')H.push('/')}catch(e){}";
    let msg = serde_json::json!({"id": 1, "method": "Runtime.evaluate", "params": {"expression": js}}).to_string();
    page["webSocketDebuggerUrl"].as_str().is_some_and(|ws| send_once(port, ws, &msg))
}

fn get_json(port: u16, path: &str) -> Option<serde_json::Value> {
    let t = Duration::from_millis(1500);
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), t).ok()?;
    let _ = s.set_read_timeout(Some(t));
    let _ = s.set_write_timeout(Some(t));
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").ok()?;
    let mut resp = String::new();
    let _ = s.read_to_string(&mut resp);
    serde_json::from_str(resp.split("\r\n\r\n").nth(1)?.trim()).ok()
}

/// Runs JavaScript in the engine's page and returns its result as text, so Tonebox can read what
/// the page knows (the Marketplace's install list, for one).
pub fn eval_page(port: u16, js: &str) -> Option<String> {
    let list = get_json(port, "/json")?;
    let page = list.as_array()?.iter().find(|t| t["url"].as_str().is_some_and(|u| u.contains("xpui")))?;
    let ws = page["webSocketDebuggerUrl"].as_str()?;
    let t = Duration::from_millis(3000);
    let stream = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), t).ok()?;
    let _ = stream.set_read_timeout(Some(t));
    let (mut sock, _) = tungstenite::client(ws, stream).ok()?;
    let msg = serde_json::json!({"id": 1, "method": "Runtime.evaluate", "params": {"expression": js, "awaitPromise": true, "returnByValue": true}}).to_string();
    sock.send(tungstenite::Message::text(msg)).ok()?;
    loop {
        let m = sock.read().ok()?;
        let tungstenite::Message::Text(txt) = m else { continue };
        let v: serde_json::Value = serde_json::from_str(txt.as_str()).ok()?;
        if v["id"].as_u64() == Some(1) {
            let r = &v["result"]["result"];
            return Some(r["value"].as_str().map(str::to_string).unwrap_or_else(|| r.to_string()));
        }
    }
}

fn send_once(port: u16, ws: &str, msg: &str) -> bool {
    let t = Duration::from_millis(1500);
    let Ok(stream) = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), t) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(t));
    let Ok((mut sock, _)) = tungstenite::client(ws, stream) else {
        return false;
    };
    let ok = sock.send(tungstenite::Message::text(msg)).is_ok();
    let _ = sock.read();
    ok
}

/// Stops a Spotify that is running without Tonebox's connection, so Tonebox can start it as its
/// engine. Only used when the person presses the button that says so.
pub fn stop_unconnected() {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("taskkill").args(["/IM", "Spotify.exe", "/F"]).creation_flags(CREATE_NO_WINDOW).output();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("pkill").args(["-x", "spotify"]).output();
    }
}

/// Chromium switches that make Spotify's engine lighter without touching playback, the account
/// or ads: no GPU (nothing is drawn while hidden), the GPU work folded into the main process, and
/// one page process. Measured: 7 processes / 1046 MB became 6 processes / 965 MB.
pub const LEAN_FLAGS: [&str; 6] = [
    "--disable-gpu",
    "--in-process-gpu",
    "--renderer-process-limit=1",
    "--enable-features=NetworkServiceInProcess,NetworkServiceInProcess2",
    // Chromium's own low-memory mode (smaller caches, V8 saves memory) and a small young
    // generation for the page's JavaScript: the hidden page needs neither speed nor big caches.
    "--enable-low-end-device-mode",
    "--js-flags=--optimize-for-size --max-semi-space-size=1",
];

/// RAM in use right now: (Spotify engine processes, engine MB, Tonebox MB).
pub fn memory() -> (usize, f32, f32) {
    #[cfg(target_os = "windows")]
    {
        let pids = win::spotify_pids();
        let mut total = 0usize;
        for &pid in &pids {
            unsafe {
                let h = win::OpenProcess(win::PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if !h.is_null() {
                    total += win::working_set(h);
                    win::CloseHandle(h);
                }
            }
        }
        let own = win::working_set(unsafe { win::GetCurrentProcess() });
        (pids.len(), total as f32 / 1048576.0, own as f32 / 1048576.0)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let pids = linux_spotify_pids();
        let total: u64 = pids.iter().map(|p| linux_rss(*p)).sum();
        let own = linux_rss(std::process::id());
        (pids.len(), total as f32 / 1048576.0, own as f32 / 1048576.0)
    }
}

/// Hands the engine's idle memory back to Windows (EmptyWorkingSet on every Spotify process).
/// Pages it still needs come back on their own. Measured: 986 MB in use became 94 MB, and
/// 128 MB twenty seconds later.
pub fn trim() {
    #[cfg(target_os = "windows")]
    {
        for pid in win::spotify_pids() {
            unsafe {
                let h = win::OpenProcess(win::PROCESS_QUERY_INFORMATION | win::PROCESS_SET_QUOTA, 0, pid);
                if !h.is_null() {
                    win::K32EmptyWorkingSet(h);
                    win::CloseHandle(h);
                }
            }
        }
    }
}

/// RAM a hidden engine's page process may keep in use (MB). Measured without a ceiling: 26-39 MB
/// normally, 105-131 MB for ~20 s while the next song downloads and decodes. At 48 MB its CPU use
/// doubled (11% -> 22% of one core, pages moving in and out); at 56 and 64 MB it stayed at 11%.
pub const CAP_RENDERER_MB: usize = 56;
/// The same for Spotify's main process (with the network built in) and its helpers: 3-19 MB
/// normally, up to 86 MB while a song downloads.
pub const CAP_OTHER_MB: usize = 40;

/// Puts a hard ceiling on how much RAM each engine process keeps in use while it is hidden, or
/// lifts it (`on` false) before the engine window is shown. Pages above the ceiling move to
/// Windows' standby list (still in RAM, handed back on the next touch), so playback carries on;
/// this is what keeps Task Manager's figure from jumping to 200 MB when a song loads.
/// Returns how many processes were changed.
pub fn cap_engine(on: bool) -> usize {
    #[cfg(target_os = "windows")]
    {
        use std::sync::Mutex;
        static CAPPED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        const MIN_DISABLE: u32 = 0x2;
        const MAX_ENABLE: u32 = 0x4;
        const MAX_DISABLE: u32 = 0x8;
        let mut capped = CAPPED.lock().unwrap_or_else(|p| p.into_inner());
        let pids = win::spotify_pids();
        capped.retain(|p| pids.contains(p));
        let mut changed = 0;
        for pid in pids {
            let done = capped.contains(&pid);
            if on == done {
                continue;
            }
            let mb = if command_line(pid).is_some_and(|c| c.contains("--type=renderer")) { CAP_RENDERER_MB } else { CAP_OTHER_MB };
            unsafe {
                let h = win::OpenProcess(win::PROCESS_QUERY_INFORMATION | win::PROCESS_SET_QUOTA, 0, pid);
                if h.is_null() {
                    continue;
                }
                let ok = if on {
                    win::SetProcessWorkingSetSizeEx(h, 1 << 20, mb << 20, MIN_DISABLE | MAX_ENABLE)
                } else {
                    win::SetProcessWorkingSetSizeEx(h, 1 << 20, 512 << 20, MIN_DISABLE | MAX_DISABLE)
                };
                win::CloseHandle(h);
                if ok != 0 {
                    changed += 1;
                    if on { capped.push(pid) } else { capped.retain(|p| *p != pid) }
                }
            }
        }
        changed
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = on;
        0
    }
}

/// Tonebox trims its own idle memory too (start-up memory it won't touch again).
pub fn trim_self() {
    #[cfg(target_os = "windows")]
    unsafe {
        win::K32EmptyWorkingSet(win::GetCurrentProcess());
    }
}

/// Whether the official Spotify engine is installed where Tonebox looks for it.
pub fn installed(spotify_dir: &std::path::Path) -> bool {
    spotify_exe(spotify_dir).is_some()
}

/// Folders Spotify's Linux packages put it in (distribution package / AUR, Snap, Flatpak).
#[cfg(not(target_os = "windows"))]
pub const LINUX_SPOTIFY_DIRS: &[&str] = &[
    "/opt/spotify",
    "/usr/share/spotify",
    "/usr/lib/spotify",
    "/snap/spotify/current/usr/share/spotify",
    "/var/lib/flatpak/app/com.spotify.Client/current/active/files/extra/share/spotify",
    "/var/lib/flatpak/app/com.spotify.Client/x86_64/stable/active/files/extra/share/spotify",
];

/// Spotify's program: `Spotify.exe` in its folder on Windows; on Linux `spotify` in its folder,
/// one of the usual folders, or on the PATH.
pub fn spotify_exe(spotify_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let exe = spotify_dir.join("Spotify.exe");
        exe.exists().then_some(exe)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let in_dir = |d: &std::path::Path| Some(d.join("spotify")).filter(|p| p.is_file());
        in_dir(spotify_dir)
            .or_else(|| LINUX_SPOTIFY_DIRS.iter().find_map(|d| in_dir(std::path::Path::new(d))))
            .or_else(|| {
                // The per-user installs: Flatpak and Arch's `spotify-launcher` keep Spotify in the
                // person's own folder.
                let home = std::env::var_os("HOME").map(std::path::PathBuf::from)?;
                [
                    ".local/share/flatpak/app/com.spotify.Client/current/active/files/extra/share/spotify",
                    ".local/share/flatpak/app/com.spotify.Client/x86_64/stable/active/files/extra/share/spotify",
                    ".local/share/spotify-launcher/install/usr/share/spotify",
                ]
                .iter()
                .find_map(|d| in_dir(&home.join(d)))
            })
            .or_else(|| std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).find_map(|d| in_dir(&d))))
    }
}

/// Gets the player ready: Spotify's normal desktop app, Spicetify, Spicetify's patch on Spotify and
/// the Marketplace (`player_setup`, the same code the setup program runs). Everything already
/// there is skipped, and a failure comes back with its reason. Blocking: run it on a thread.
/// Returns a line for the person.
pub fn install(step: &dyn Fn(usize)) -> Result<String, String> {
    let out = crate::player_setup::prepare(step)?;
    Ok(match out.warning {
        Some(w) => format!("{} {w}", out.message),
        None => out.message,
    })
}

/// What to do on Linux, where Spotify comes from the distribution.
pub const LINUX_INSTALL_HINT: &str = crate::player_setup::LINUX_HINT;

/// Keep Spotify's windows hidden. Spotify shows its window again by itself now and then (that was
/// the grey window behind Tonebox), so a watchdog keeps checking instead of only at start-up.
pub static KEEP_HIDDEN: AtomicBool = AtomicBool::new(false);
/// Keep the engine's memory small (trim when it grows).
pub static KEEP_LEAN: AtomicBool = AtomicBool::new(false);
/// Set from the TONEBOX_NO_CAP environment variable, to compare with and without the RAM ceiling.
pub static NO_CAP: AtomicBool = AtomicBool::new(false);
/// Milliseconds since the watchdog started at which a trim is wanted (0 = none); set a few seconds
/// after the track changes, when the new song has loaded.
static TRIM_AT_MS: AtomicU64 = AtomicU64::new(0);
/// The second clean-up after a track change (a new song keeps loading for a few seconds).
static TRIM_AT2_MS: AtomicU64 = AtomicU64::new(0);
static WATCH_T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// How often the watchdog looks for Spotify windows that showed themselves (ms).
pub const WATCH_MS: u64 = 250;
/// The same sweep while the engine runs on its own invisible desktop (ms).
pub const WATCH_HIDDEN_DESKTOP_MS: u64 = 1000;
/// Trim the engine when its RAM in use grows past this (MB)...
pub const TRIM_ABOVE_MB: f32 = 80.0;
/// ...but not more often than this (s), as pages it still needs have to come back afterwards.
pub const TRIM_MIN_GAP_S: u64 = 10;
/// Trim this long after a track change (ms): the new song and its cover have loaded by then.
pub const TRIM_AFTER_TRACK_MS: u64 = 4000;
pub const TRIM_AFTER_TRACK_2_MS: u64 = 12000;
/// How often the engine's RAM is looked at.
pub const MEM_CHECK_MS: u64 = 2500;
/// How often new engine processes are looked for to give them their memory ceiling (ms); each
/// look lists every process on the computer.
pub const CAP_CHECK_MS: u64 = 7500;

/// Ask for a trim once the new track has loaded.
pub fn trim_after_track_change() {
    let t0 = *WATCH_T0.get_or_init(Instant::now);
    let now = t0.elapsed().as_millis() as u64;
    TRIM_AT_MS.store(now + TRIM_AFTER_TRACK_MS, Ordering::SeqCst);
    TRIM_AT2_MS.store(now + TRIM_AFTER_TRACK_2_MS, Ordering::SeqCst);
}

/// One small background thread: hides Spotify's windows the moment they show up, and keeps the
/// engine's RAM down. It sleeps between checks; nothing here wakes Tonebox's window.
pub fn start_watchdog() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let t0 = *WATCH_T0.get_or_init(Instant::now);
    NO_CAP.store(std::env::var_os("TONEBOX_NO_CAP").is_some(), Ordering::SeqCst);
    std::thread::Builder::new()
        .name("engine-watchdog".into())
        .spawn(move || {
            let mut last_trim = Instant::now() - Duration::from_secs(TRIM_MIN_GAP_S);
            let mut last_mem = Instant::now();
            let mut sweep = 0u32;
            let mut was_lean = false;
            let mut last_cap = Instant::now();
            // Windows tells this thread about every window being shown, so Spotify's are hidden
            // before they are drawn; the sweep below stays as a safety net. Those hooks hear about
            // every window on the person's screen, so they're only on while Spotify could appear
            // there: not while it runs on its own invisible desktop (measured: they were most of
            // the watchdog's 1.5% of a core).
            #[cfg(target_os = "windows")]
            let mut hooks: Option<(usize, usize)> = None;
            loop {
                #[cfg(target_os = "windows")]
                {
                    let want = KEEP_HIDDEN.load(Ordering::SeqCst) && !on_hidden_desktop();
                    match (want, hooks) {
                        (true, None) => unsafe {
                            let show = win::SetWinEventHook(win::EVENT_OBJECT_SHOW, win::EVENT_OBJECT_SHOW, std::ptr::null_mut(), win::on_show, 0, 0, win::WINEVENT_SKIPOWNPROCESS);
                            let focus = win::SetWinEventHook(win::EVENT_SYSTEM_FOREGROUND, win::EVENT_SYSTEM_FOREGROUND, std::ptr::null_mut(), win::on_foreground, 0, 0, win::WINEVENT_SKIPOWNPROCESS);
                            hooks = Some((show as usize, focus as usize));
                        },
                        (false, Some((show, focus))) => unsafe {
                            win::UnhookWinEvent(show as *mut std::ffi::c_void);
                            win::UnhookWinEvent(focus as *mut std::ffi::c_void);
                            hooks = None;
                        },
                        _ => {}
                    }
                }
                // On its own desktop the engine's windows never reach the screen (and the hooks
                // above still answer at once), so the safety sweep can be calm.
                let every = if on_hidden_desktop() { WATCH_HIDDEN_DESKTOP_MS } else { WATCH_MS };
                #[cfg(target_os = "windows")]
                win::pump(every);
                #[cfg(not(target_os = "windows"))]
                std::thread::sleep(Duration::from_millis(every));
                sweep += 1;
                // On the invisible desktop the sweep only runs every 8 s, as a last safety net.
                if KEEP_HIDDEN.load(Ordering::SeqCst) && (!on_hidden_desktop() || sweep % 8 == 1) {
                    hide_windows();
                    #[cfg(target_os = "windows")]
                    win::refocus_if_engine(unsafe { win::GetForegroundWindow() });
                    if on_hidden_desktop() || sweep % 8 == 1 {
                        park_all();
                    }
                }
                let lean = KEEP_LEAN.load(Ordering::SeqCst);
                if lean != was_lean || (lean && last_cap.elapsed() >= Duration::from_millis(CAP_CHECK_MS)) {
                    // New engine processes appear while it starts; give each its ceiling once.
                    cap_engine(lean && !NO_CAP.load(Ordering::SeqCst));
                    last_cap = Instant::now();
                    was_lean = lean;
                }
                if !lean {
                    continue;
                }
                let now_ms = t0.elapsed().as_millis() as u64;
                let due = |slot: &AtomicU64| {
                    let want = slot.load(Ordering::SeqCst);
                    want != 0 && now_ms >= want && slot.swap(0, Ordering::SeqCst) != 0
                };
                let mut trim_now = due(&TRIM_AT_MS) | due(&TRIM_AT2_MS);
                if !trim_now && last_mem.elapsed() >= Duration::from_millis(MEM_CHECK_MS) && last_trim.elapsed() >= Duration::from_secs(TRIM_MIN_GAP_S) {
                    last_mem = Instant::now();
                    trim_now = memory().1 > TRIM_ABOVE_MB;
                }
                if trim_now {
                    trim();
                    last_trim = Instant::now();
                }
            }
        })
        .ok();
}

/// Only one Tonebox at a time: a second start brings the open one to the front and returns true
/// (two copies would fight over the one engine and its window).
pub fn already_running() -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        let name: Vec<u16> = "Local\\ToneboxSingleInstance\0".encode_utf16().collect();
        let h = win::CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
        if !h.is_null() && win::GetLastError() == 183 {
            let title: Vec<u16> = "Tonebox\0".encode_utf16().collect();
            let w = win::FindWindowW(std::ptr::null(), title.as_ptr());
            if !w.is_null() {
                if win::IsIconic(w) != 0 {
                    win::ShowWindow(w, win::SW_RESTORE);
                }
                win::SetForegroundWindow(w);
            }
            return true;
        }
        // The mutex stays open for as long as this Tonebox runs.
        false
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Linux has no named mutex: a pid file in the per-user runtime folder does the same job.
        // A file left behind by a crash is ignored, because its process is gone.
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let file = dir.join("tonebox.pid");
        let alive = |pid: u32| std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "tonebox");
        if let Ok(text) = std::fs::read_to_string(&file) {
            if let Ok(pid) = text.trim().parse::<u32>() {
                if pid != std::process::id() && alive(pid) {
                    return true;
                }
            }
        }
        let _ = std::fs::write(&file, std::process::id().to_string());
        false
    }
}

// ------------------------------------------------------------------ one app: Tonebox and its engine
//
// Spotify is always started by Tonebox itself, so it sits under Tonebox in the process tree, and is
// put in a job that Windows closes together with Tonebox: even if Tonebox is ended by force, its
// engine goes with it instead of staying behind as a separate, window-showing Spotify.

#[cfg(target_os = "windows")]
mod job {
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Default)]
    pub struct BasicLimits {
        pub per_process_time: i64,
        pub per_job_time: i64,
        pub flags: u32,
        pub min_ws: usize,
        pub max_ws: usize,
        pub active_processes: u32,
        pub affinity: usize,
        pub priority: u32,
        pub scheduling: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    pub struct ExtendedLimits {
        pub basic: BasicLimits,
        pub io: [u64; 6],
        pub process_memory: usize,
        pub job_memory: usize,
        pub peak_process_memory: usize,
        pub peak_job_memory: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateJobObjectW(attr: *mut c_void, name: *const u16) -> *mut c_void;
        pub fn SetInformationJobObject(job: *mut c_void, class: u32, info: *const c_void, len: u32) -> i32;
        pub fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        pub fn NtResumeProcess(process: *mut c_void) -> i32;
        pub fn NtQueryInformationProcess(process: *mut c_void, class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
    }
    pub const KILL_ON_JOB_CLOSE: u32 = 0x2000;
    pub const BREAKAWAY_OK: u32 = 0x0800;
    pub const EXTENDED_LIMIT_INFORMATION: u32 = 9;
    pub const CREATE_SUSPENDED: u32 = 0x4;

    #[repr(C)]
    pub struct StartupInfo {
        pub cb: u32,
        pub reserved: *mut u16,
        pub desktop: *mut u16,
        pub title: *mut u16,
        pub dims: [u32; 7],
        pub flags: u32,
        pub show_window: u16,
        pub cb_reserved2: u16,
        pub reserved2: *mut u8,
        pub std: [*mut c_void; 3],
    }
    #[repr(C)]
    pub struct ProcessInformation {
        pub process: *mut c_void,
        pub thread: *mut c_void,
        pub pid: u32,
        pub tid: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn CreateProcessW(app: *const u16, cmd: *mut u16, pa: *mut c_void, ta: *mut c_void, inherit: i32, flags: u32, env: *mut c_void, cwd: *const u16, si: *const StartupInfo, pi: *mut ProcessInformation) -> i32;
        pub fn ResumeThread(thread: *mut c_void) -> u32;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn CreateDesktopW(name: *const u16, device: *const u16, mode: *mut c_void, flags: u32, access: u32, sa: *mut c_void) -> *mut c_void;
    }
}

/// True while the engine runs on Tonebox's own, invisible desktop.
static ON_HIDDEN_DESKTOP: AtomicBool = AtomicBool::new(false);
static ENGINE_DESKTOP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
const ENGINE_DESKTOP_NAME: &str = "ToneboxEngine";

pub fn on_hidden_desktop() -> bool {
    ON_HIDDEN_DESKTOP.load(Ordering::SeqCst)
}

/// Starts Spotify on a desktop of its own that is never shown. Its windows are drawn there, not on
/// the person's screen: nothing flashes, nothing grey stays behind, it can't take the keyboard
/// focus, and the window manager never sees it. Paused first, so it is in Tonebox's job before it
/// starts any helper.
#[cfg(target_os = "windows")]
pub fn spawn_hidden(exe: &std::path::Path, args: &[String], tie: bool) -> Result<(), String> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    unsafe {
        if ENGINE_DESKTOP.load(Ordering::SeqCst) == 0 {
            let name = wide(ENGINE_DESKTOP_NAME);
            let d = job::CreateDesktopW(name.as_ptr(), std::ptr::null(), std::ptr::null_mut(), 0, 0x1000_0000, std::ptr::null_mut());
            if d.is_null() {
                return Err("couldn't make the engine's desktop".into());
            }
            ENGINE_DESKTOP.store(d as usize, Ordering::SeqCst);
        }
        let mut line = quote_arg(&exe.to_string_lossy());
        for a in args {
            line.push(' ');
            line.push_str(&quote_arg(a));
        }
        let mut cmd = wide(&line);
        let mut desktop = wide(&format!("WinSta0\\{ENGINE_DESKTOP_NAME}"));
        let cwd = wide(&exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
        let si = job::StartupInfo {
            cb: std::mem::size_of::<job::StartupInfo>() as u32,
            reserved: std::ptr::null_mut(),
            desktop: desktop.as_mut_ptr(),
            title: std::ptr::null_mut(),
            dims: [0; 7],
            flags: 0,
            show_window: 0,
            cb_reserved2: 0,
            reserved2: std::ptr::null_mut(),
            std: [std::ptr::null_mut(); 3],
        };
        let mut pi: job::ProcessInformation = std::mem::zeroed();
        if job::CreateProcessW(std::ptr::null(), cmd.as_mut_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), 0, job::CREATE_SUSPENDED, std::ptr::null_mut(), cwd.as_ptr(), &si, &mut pi) == 0 {
            return Err(format!("Spotify couldn't be started (error {})", win::GetLastError()));
        }
        tie_process(pi.process, tie);
        job::ResumeThread(pi.thread);
        win::CloseHandle(pi.thread);
        win::CloseHandle(pi.process);
        ON_HIDDEN_DESKTOP.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// One command-line argument, quoted the way Windows programs read it back.
fn quote_arg(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

/// The job holding the engine; it stays open for as long as Tonebox runs (closing it ends Spotify).
static ENGINE_JOB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Creation flags for starting the engine: paused, so it is in Tonebox's job before it can start
/// any helper process of its own.
#[cfg(target_os = "windows")]
pub const START_PAUSED: u32 = job::CREATE_SUSPENDED;

/// Puts a just-started (paused) engine into Tonebox's job, then lets it run. `tie` = close it
/// together with Tonebox (the "quit Spotify with Tonebox" setting); otherwise it only runs.
#[cfg(target_os = "windows")]
pub fn tie_and_run(child: &std::process::Child, tie: bool) {
    use std::os::windows::io::AsRawHandle;
    ON_HIDDEN_DESKTOP.store(false, Ordering::SeqCst);
    tie_process(child.as_raw_handle() as *mut std::ffi::c_void, tie);
    unsafe {
        job::NtResumeProcess(child.as_raw_handle() as *mut std::ffi::c_void);
    }
}

/// Puts a paused engine process into Tonebox's job (when `tie`).
#[cfg(target_os = "windows")]
fn tie_process(process: *mut std::ffi::c_void, tie: bool) {
    unsafe {
        if tie {
            let mut handle = ENGINE_JOB.load(Ordering::SeqCst) as *mut std::ffi::c_void;
            if handle.is_null() {
                handle = job::CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
                if !handle.is_null() {
                    let mut limits = job::ExtendedLimits::default();
                    limits.basic.flags = job::KILL_ON_JOB_CLOSE | job::BREAKAWAY_OK;
                    job::SetInformationJobObject(handle, job::EXTENDED_LIMIT_INFORMATION, &limits as *const _ as *const _, std::mem::size_of::<job::ExtendedLimits>() as u32);
                    ENGINE_JOB.store(handle as usize, Ordering::SeqCst);
                }
            }
            if !handle.is_null() {
                job::AssignProcessToJobObject(handle, process);
            }
        }
    }
}

/// The command line another process was started with.
#[cfg(target_os = "windows")]
fn command_line(pid: u32) -> Option<String> {
    unsafe {
        let h = win::OpenProcess(win::PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u64; 8192];
        let mut ret = 0u32;
        let ok = job::NtQueryInformationProcess(h, 60, buf.as_mut_ptr() as *mut _, (buf.len() * 8) as u32, &mut ret) >= 0;
        win::CloseHandle(h);
        if !ok {
            return None;
        }
        // A UNICODE_STRING (length in bytes, then a pointer to the text, which follows it).
        let len = (buf[0] & 0xffff) as usize / 2;
        let ptr = buf[1] as *const u16;
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)))
    }
}

/// A Spotify engine left behind by an earlier Tonebox that ended without closing it (it was
/// started with Tonebox's flags, and the Tonebox that started it is gone). It then runs on its own,
/// outside Tonebox, and its windows aren't anybody's to hide. Returns its main process id.
pub fn orphaned_engine() -> Option<u32> {
    #[cfg(target_os = "windows")]
    {
        let procs = win::processes();
        let name_of = |pid: u32| procs.iter().find(|p| p.0 == pid).map(|p| p.2.to_ascii_lowercase());
        for (pid, parent, name) in &procs {
            if !name.eq_ignore_ascii_case("spotify.exe") || name_of(*parent).as_deref() == Some("spotify.exe") {
                continue;
            }
            let ours = command_line(*pid).is_some_and(|c| LEAN_FLAGS.iter().all(|f| c.contains(f)));
            let parent_alive = name_of(*parent).as_deref() == Some("tonebox.exe");
            if ours && !parent_alive {
                return Some(*pid);
            }
        }
        None
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Closes a left-behind engine (cleanly when it answers, otherwise by force) and waits until it
/// has gone, so a fresh one can start under this Tonebox.
pub fn close_orphan(port: u16) {
    if !quit(port) {
        stop_unconnected();
    }
    let t = Instant::now();
    while spotify_running() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(100));
    }
    if spotify_running() {
        stop_unconnected();
        std::thread::sleep(Duration::from_millis(400));
    }
}

/// Moves a hidden Spotify window off the screen. Hiding alone isn't always enough: a window
/// manager that draws windows itself (this PC's macOS-style shell) kept showing the hidden window's
/// last, blank picture as a grey area at its old place. Off the screen, nothing of it is visible.
pub fn park(h: isize) {
    #[cfg(target_os = "windows")]
    unsafe {
        let mut r = [0i32; 4];
        if win::GetWindowRect(h as win::Hwnd, &mut r) == 0 || r[0] <= PARK_AT + 1000 {
            return;
        }
        {
            let mut parked = PARKED.lock().unwrap_or_else(|e| e.into_inner());
            if !parked.iter().any(|p| p.0 == h) {
                parked.push((h, r[0], r[1]));
            }
        }
        // No size change, no z-order change, no activation.
        win::SetWindowPos(h as win::Hwnd, std::ptr::null_mut(), PARK_AT, PARK_AT, 0, 0, 0x0001 | 0x0004 | 0x0010);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = h;
}

/// Moves every hidden Spotify window off the screen (Spotify may move one back by itself).
fn park_all() {
    #[cfg(target_os = "windows")]
    for h in win::spotify_windows(false) {
        park(h);
    }
}

/// Puts Spotify's windows back where they were (when they are shown again, or Spotify is handed
/// back or closed, so it never remembers an off-screen spot).
pub fn unpark_all() {
    let parked: Vec<(isize, i32, i32)> = std::mem::take(&mut *PARKED.lock().unwrap_or_else(|e| e.into_inner()));
    #[cfg(target_os = "windows")]
    for (h, x, y) in parked {
        unsafe {
            win::SetWindowPos(h as win::Hwnd, std::ptr::null_mut(), x, y, 0, 0, 0x0001 | 0x0004 | 0x0010);
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = parked;
}
