//! What installing and removing Tonebox does, step by step, without any window: the setup window
//! (gui.rs) and the silent mode both use it. After Tonebox is in place it also gets the player
//! ready (Spotify, Spicetify, its patch and the Marketplace), so a new person can start Tonebox
//! and it works.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Tonebox itself, built before this installer (target/release/tonebox.exe).
const PAYLOAD: &[u8] = include_bytes!("../../target/release/tonebox.exe");
pub const VERSION: &str = env!("TONEBOX_VERSION");
/// Settings > Apps entry, under HKEY_CURRENT_USER.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Tonebox";
pub const EXE_NAME: &str = "Tonebox.exe";
const UNINSTALLER_NAME: &str = "Uninstall Tonebox.exe";
/// Windows' flag to start a console program without a window.
const NO_WINDOW: u32 = 0x0800_0000;

/// Set by an uninstall: the program folder is removed once this program has closed (it runs
/// from that folder, so it can't remove it while open).
pub static REMOVE_FOLDER_ON_EXIT: AtomicBool = AtomicBool::new(false);

#[allow(non_snake_case)]
mod win {
    use std::ffi::c_void;
    pub type Hkey = *mut c_void;
    pub const HKCU: Hkey = 0x8000_0001u32 as i32 as isize as Hkey;
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        pub fn PostMessageW(h: *mut c_void, msg: u32, w: usize, l: isize) -> i32;
    }
    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn RegCreateKeyExW(key: Hkey, sub: *const u16, reserved: u32, class: *const u16, options: u32, sam: u32, sa: *mut c_void, out: *mut Hkey, disposition: *mut u32) -> i32;
        pub fn RegSetValueExW(key: Hkey, name: *const u16, reserved: u32, kind: u32, data: *const u8, len: u32) -> i32;
        pub fn RegDeleteTreeW(key: Hkey, sub: *const u16) -> i32;
        pub fn RegCloseKey(key: Hkey) -> i32;
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn install_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("AppData").join("Local"));
    base.join("Programs").join("Tonebox")
}

pub fn is_installed() -> bool {
    install_dir().join(EXE_NAME).exists()
}

fn tonebox_window() -> *mut std::ffi::c_void {
    let title = wide("Tonebox");
    unsafe { win::FindWindowW(std::ptr::null(), title.as_ptr()) }
}

/// Whether Tonebox is open right now.
pub fn tonebox_open() -> bool {
    !tonebox_window().is_null()
}

/// Asks the open Tonebox to close (as its close button would) and waits for it.
fn close_tonebox() -> Result<(), String> {
    if !tonebox_open() {
        return Ok(());
    }
    unsafe {
        win::PostMessageW(tonebox_window(), 0x0010, 0, 0); // WM_CLOSE
    }
    let t = Instant::now();
    while tonebox_open() {
        if t.elapsed() > Duration::from_secs(15) {
            return Err("Tonebox didn't close. Close it yourself and try again.".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // Give the program a moment to finish exiting after its window is gone.
    std::thread::sleep(Duration::from_millis(800));
    Ok(())
}

/// Writes a file, trying again for a few seconds while the old one is still being let go.
fn write_retry(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("new");
    let t = Instant::now();
    loop {
        match std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, path)) {
            Ok(()) => return Ok(()),
            Err(e) if t.elapsed() > Duration::from_secs(8) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("Couldn't write {}: {e}", path.display()));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(300)),
        }
    }
}

/// Text for a PowerShell single-quoted string.
fn ps_quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

fn powershell(script: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| format!("Couldn't run PowerShell: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

/// Start-menu (and, if wanted, desktop) shortcut, made by Windows' own shortcut maker.
fn make_shortcuts(exe: &Path, dir: &Path, desktop: bool) -> Result<(), String> {
    let folders = if desktop { "@([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))" } else { "@([Environment]::GetFolderPath('Programs'))" };
    let script = format!(
        "$w = New-Object -ComObject WScript.Shell; \
         foreach ($f in {folders}) {{ \
           if (-not $f) {{ continue }}; \
           $s = $w.CreateShortcut((Join-Path $f 'Tonebox.lnk')); \
           $s.TargetPath = {exe}; $s.WorkingDirectory = {dir}; $s.IconLocation = {exe} + ',0'; \
           $s.Description = 'Tonebox music player'; $s.Save() }}",
        exe = ps_quote(exe),
        dir = ps_quote(dir)
    );
    powershell(&script)
}

fn remove_shortcuts() {
    let _ = powershell(
        "foreach ($f in @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop'))) { \
           if ($f) { Remove-Item -LiteralPath (Join-Path $f 'Tonebox.lnk') -Force -ErrorAction SilentlyContinue } }",
    );
}

fn register(dir: &Path, exe: &Path, uninstaller: &Path) -> Result<(), String> {
    unsafe {
        let mut key: win::Hkey = std::ptr::null_mut();
        // KEY_WRITE.
        if win::RegCreateKeyExW(win::HKCU, wide(UNINSTALL_KEY).as_ptr(), 0, std::ptr::null(), 0, 0x20006, std::ptr::null_mut(), &mut key, std::ptr::null_mut()) != 0 {
            return Err("Couldn't register Tonebox with Windows.".into());
        }
        let text = |name: &str, value: &str| {
            let v = wide(value);
            win::RegSetValueExW(key, wide(name).as_ptr(), 0, 1, v.as_ptr() as *const u8, (v.len() * 2) as u32);
        };
        let number = |name: &str, value: u32| {
            win::RegSetValueExW(key, wide(name).as_ptr(), 0, 4, &value as *const u32 as *const u8, 4);
        };
        text("DisplayName", "Tonebox");
        text("DisplayVersion", VERSION);
        text("Publisher", "Tonebox");
        text("DisplayIcon", &format!("{},0", exe.display()));
        text("InstallLocation", &dir.display().to_string());
        text("UninstallString", &format!("\"{}\" --uninstall", uninstaller.display()));
        text("QuietUninstallString", &format!("\"{}\" --uninstall --silent", uninstaller.display()));
        let bytes = std::fs::metadata(exe).map(|m| m.len()).unwrap_or(0) + std::fs::metadata(uninstaller).map(|m| m.len()).unwrap_or(0);
        number("EstimatedSize", (bytes / 1024) as u32);
        number("NoModify", 1);
        number("NoRepair", 1);
        win::RegCloseKey(key);
    }
    Ok(())
}

/// The steps an install goes through, in order (the window lists them).
pub const INSTALL_STEPS: &[&str] = &[
    "Closing Tonebox",
    "Copying Tonebox",
    "Adding the uninstaller",
    "Registering with Windows",
    "Making shortcuts",
    "Installing Spotify",
    "Installing Spicetify",
    "Patching Spotify",
    "Adding the Marketplace",
];
pub const UNINSTALL_STEPS: &[&str] = &["Closing Tonebox", "Removing shortcuts", "Unregistering from Windows", "Removing Tonebox", "Tidying up"];

/// Installs (or updates) Tonebox, calling `step(i)` as each of INSTALL_STEPS starts. Returns a
/// warning when it worked apart from something small.
///
/// The player setup comes last: if it fails, Tonebox stays installed and the reason is returned,
/// so the setup window shows it with Try again instead of opening a Tonebox that can't play.
pub fn install(desktop: bool, step: &dyn Fn(usize)) -> Result<Option<String>, String> {
    let dir = install_dir();
    let exe = dir.join(EXE_NAME);
    step(0);
    close_tonebox()?;
    step(1);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make {}: {e}", dir.display()))?;
    write_retry(&exe, PAYLOAD)?;
    // A copy of this program stays beside Tonebox to remove it later (Settings > Apps).
    step(2);
    let uninstaller = dir.join(UNINSTALLER_NAME);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me != uninstaller {
        let bytes = std::fs::read(&me).map_err(|e| format!("Couldn't read the installer: {e}"))?;
        write_retry(&uninstaller, &bytes)?;
    }
    step(3);
    register(&dir, &exe, &uninstaller)?;
    step(4);
    if !desktop {
        // An earlier install may have made one.
        let _ = powershell("$f = [Environment]::GetFolderPath('Desktop'); if ($f) { Remove-Item -LiteralPath (Join-Path $f 'Tonebox.lnk') -Force -ErrorAction SilentlyContinue }");
    }
    let mut warning = make_shortcuts(&exe, &dir, desktop).err().map(|e| format!("The shortcuts couldn't be made ({e}). Tonebox is in {}", dir.display()));
    // What Tonebox plays through, before it first opens. Everything already there is skipped.
    let prep = crate::player_setup::prepare(&|i| step(5 + i)).map_err(|e| format!("Tonebox is installed, but its player isn't ready: {e}"))?;
    if let Some(w) = prep.warning {
        warning = Some(match warning {
            Some(first) => format!("{first} {w}"),
            None => w,
        });
    }
    Ok(warning)
}

/// What the player setup would do right now, as text: what is in place, what is missing, and why.
pub fn check_report() -> String {
    let p = crate::player_setup::Player::detect();
    let mut out = String::new();
    out.push_str(&format!("Tonebox {VERSION} (installed: {})\n", if is_installed() { "yes" } else { "no" }));
    out.push_str(&format!("Spotify folder: {}\n", p.spotify_dir.display()));
    out.push_str(&format!("Spotify (normal desktop app): {}\n", if p.spotify { "yes" } else { "no" }));
    out.push_str(&format!("Spotify from the Microsoft Store: {}\n", if p.store { "yes (it can't be patched)" } else { "no" }));
    out.push_str(&format!("Spicetify: {}\n", p.spicetify.as_ref().map(|c| c.display().to_string()).unwrap_or_else(|| "no".into())));
    out.push_str(&format!("Spotify patched by Spicetify: {}\n", if p.patched { "yes" } else { "no" }));
    out.push_str(&format!("Patch belongs to this Spotify: {}\n", if p.patch_current { "yes" } else { "no" }));
    out.push_str(&format!("Marketplace: {}\n", if p.marketplace { "yes" } else { "no" }));
    let plan: Vec<&str> = p.plan().iter().map(|t| crate::player_setup::STEPS[*t as usize]).collect();
    out.push_str(&format!("Still to do: {}\n", if plan.is_empty() { "nothing, the player is ready".to_string() } else { plan.join(", ") }));
    if let Some(problem) = p.problem() {
        out.push_str(&format!("Reason: {problem}\n"));
    }
    out
}

/// Removes Tonebox, calling `step(i)` as each of UNINSTALL_STEPS starts. Spotify and Spicetify
/// are left alone; the settings go only when asked.
pub fn uninstall(delete_settings: bool, step: &dyn Fn(usize)) -> Result<Option<String>, String> {
    let dir = install_dir();
    step(0);
    close_tonebox()?;
    step(1);
    remove_shortcuts();
    step(2);
    unsafe {
        win::RegDeleteTreeW(win::HKCU, wide(UNINSTALL_KEY).as_ptr());
    }
    step(3);
    let _ = std::fs::remove_file(dir.join(EXE_NAME));
    step(4);
    if delete_settings {
        let settings = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("tonebox"));
        let cache = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("tonebox"));
        for p in [settings, cache].into_iter().flatten() {
            let _ = std::fs::remove_dir_all(p);
        }
    }
    REMOVE_FOLDER_ON_EXIT.store(true, Ordering::SeqCst);
    Ok(None)
}

/// Called as this program ends: removes the program folder a moment later, when this program
/// (which may be the uninstaller inside it) has let go of it.
pub fn finish() {
    if !REMOVE_FOLDER_ON_EXIT.load(Ordering::SeqCst) {
        return;
    }
    use std::os::windows::process::CommandExt;
    // cmd.exe reads its own quoting, so the command line is passed as written.
    let _ = Command::new("cmd.exe")
        .raw_arg(format!("/d /c \"ping -n 3 127.0.0.1 >nul & rmdir /s /q \"{}\"\"", install_dir().display()))
        .current_dir(std::env::temp_dir())
        .creation_flags(NO_WINDOW)
        .spawn();
}

pub fn launch() -> Result<(), String> {
    let dir = install_dir();
    Command::new(dir.join(EXE_NAME)).current_dir(&dir).spawn().map(|_| ()).map_err(|e| format!("Couldn't start Tonebox: {e}"))
}
