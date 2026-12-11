//! Sets up what Tonebox plays through: Spotify's normal desktop app, Spicetify, Spicetify's patch
//! on Spotify, and the Spicetify Marketplace.
//!
//! Tonebox Setup and Tonebox's own first start both use this, so a new person gets the same result
//! either way. Both can run it again at any time: every part that is already there is left alone,
//! and a part that fails is reported with its reason.
//!
//! It needs no administrator rights: Spotify's desktop app, Spicetify and Spicetify's own files all
//! live in the person's own folders. Downloads go through PowerShell and the patch through the
//! `spicetify` command, so neither program needs extra libraries.
//!
//! This file lives here, outside both programs, because each of them includes it as a module.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The parts this prepares, in the order `prepare` does them.
pub const STEPS: &[&str] = &["Spotify", "Spicetify", "Spotify's patch", "Marketplace"];

/// Spotify's own Windows installer: the normal desktop app, not the Microsoft Store one.
pub const SPOTIFY_SETUP_URL: &str = "https://download.scdn.co/SpotifySetup.exe";
/// The latest Spicetify release (its tag and its files).
pub const SPICETIFY_LATEST: &str = "https://api.github.com/repos/spicetify/cli/releases/latest";
/// The latest Marketplace build; it unpacks to the `marketplace` custom app.
pub const MARKETPLACE_ZIP: &str = "https://github.com/spicetify/marketplace/releases/latest/download/marketplace.zip";

/// What to do on Linux, where Spotify and Spicetify come from the distribution.
pub const LINUX_HINT: &str = "On Linux, install Spotify from your distribution (spotify, spotify-launcher, Flatpak or Snap) and then Spicetify (spicetify.app), and start Tonebox again.";

const SPICETIFY_EXE: &str = "spicetify.exe";

/// A part of the setup that is still missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    Spotify,
    Spicetify,
    Patch,
    Marketplace,
}

/// What is on this computer right now, and what Tonebox would still have to do.
#[derive(Clone, Debug, Default)]
pub struct Player {
    /// Spotify's folder: `%APPDATA%\Spotify`, where the normal desktop app installs itself.
    pub spotify_dir: PathBuf,
    /// Spotify's own program is there.
    pub spotify: bool,
    /// A Microsoft Store copy is on this PC. Spicetify can't change that copy.
    pub store: bool,
    /// Spicetify's command.
    pub spicetify: Option<PathBuf>,
    /// The Marketplace custom app is there.
    pub marketplace: bool,
    /// Spotify carries Spicetify's patch.
    pub patched: bool,
    /// That patch belongs to the Spotify that is installed now (Spotify updates undo it).
    pub patch_current: bool,
}

/// How a setup ended: what it did, and anything the person should know.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub message: String,
    pub warning: Option<String>,
}

impl Player {
    /// Reads the real folders of this computer.
    pub fn detect() -> Player {
        #[cfg(windows)]
        {
            Player::at(&env_path("APPDATA"), &env_path("LOCALAPPDATA"))
        }
        #[cfg(not(windows))]
        {
            Player::linux()
        }
    }

    /// The same reading against given folders, so a test can use its own.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn at(appdata: &Path, local: &Path) -> Player {
        let config = appdata.join("spicetify").join("config-xpui.ini");
        // Spicetify's own `spotify_path` wins: Spotify can also be installed somewhere else (Scoop).
        let spotify_dir = config_value(&config, "Setting", "spotify_path")
            .map(PathBuf::from)
            .filter(|d| d.join("Spotify.exe").is_file())
            .unwrap_or_else(|| appdata.join("Spotify"));
        let exe = spotify_dir.join("Spotify.exe");
        let apps = spotify_dir.join("Apps");
        let spotify = exe.is_file();
        let patched = apps.join("xpui").is_dir() && !apps.join("xpui.spa").is_file() && config_value(&config, "Backup", "version").is_some();
        // Spicetify's own record of the patch is written after Spotify's program, so an older one
        // means Spotify was updated since.
        let patch_current = patched && mtime(&exe).zip(mtime(&apps.join("xpui"))).is_none_or(|(exe, patched)| patched >= exe);
        Player {
            store: !spotify && store_copy(local),
            spotify,
            spicetify: Some(local.join("spicetify").join(SPICETIFY_EXE)).filter(|p| p.is_file()),
            marketplace: appdata.join("spicetify").join("CustomApps").join("marketplace").join("index.js").is_file(),
            patched,
            patch_current,
            spotify_dir,
        }
    }

    /// The parts still missing, in the order they have to be done.
    pub fn plan(&self) -> Vec<Task> {
        let mut plan = Vec::new();
        if !self.spotify {
            plan.push(Task::Spotify);
        }
        if self.spicetify.is_none() {
            plan.push(Task::Spicetify);
        }
        if !self.patch_current {
            plan.push(Task::Patch);
        }
        if !self.marketplace {
            plan.push(Task::Marketplace);
        }
        plan
    }

    /// Everything Tonebox needs to read the player is in place.
    pub fn ready(&self) -> bool {
        self.spotify && self.spicetify.is_some() && self.patch_current
    }

    /// The first thing that stops Tonebox, in one sentence, and what to do about it.
    pub fn problem(&self) -> Option<String> {
        if !self.spotify {
            return Some(if self.store {
                "Spotify on this PC came from the Microsoft Store. Spicetify cannot change that copy, so the normal Spotify app has to be installed beside it.".into()
            } else {
                "Spotify is not on this computer yet.".into()
            });
        }
        if self.spicetify.is_none() {
            return Some("Spicetify is not installed yet, so Tonebox cannot read the player.".into());
        }
        if !self.patched {
            return Some("Spotify is not patched by Spicetify yet, so Tonebox cannot read the player.".into());
        }
        if !self.patch_current {
            return Some("Spotify was updated after Spicetify patched it. It has to be patched again.".into());
        }
        if !self.marketplace {
            return Some("The Spicetify Marketplace is not installed yet.".into());
        }
        None
    }
}

/// Where Linux packages put Spotify's program: the distribution package (and the AUR), Snap and
/// Flatpak.
#[cfg(not(windows))]
pub const LINUX_SPOTIFY_DIRS: &[&str] = &[
    "/opt/spotify",
    "/usr/share/spotify",
    "/usr/lib/spotify",
    "/snap/spotify/current/usr/share/spotify",
    "/var/lib/flatpak/app/com.spotify.Client/current/active/files/extra/share/spotify",
    "/var/lib/flatpak/app/com.spotify.Client/x86_64/stable/active/files/extra/share/spotify",
];

#[cfg(not(windows))]
impl Player {
    /// The same reading on Linux, where nothing lives in `%APPDATA%`: Spicetify's config and its
    /// folders are in `$XDG_CONFIG_HOME/spicetify` (usually `~/.config/spicetify`), its command is
    /// in `~/.spicetify` or on the PATH, and Spotify's folder comes from Spicetify's own
    /// `spotify_path` or from wherever its package put it. The patch is read the same way as on
    /// Windows: Spotify's `Apps/xpui` folder is the patched copy, and `xpui.spa` is the file
    /// Spotify itself ships. A Microsoft Store copy does not exist here.
    pub fn linux() -> Player {
        let config_dir = linux_config_dir();
        let spicetify_dir = config_dir.join("spicetify");
        let config = spicetify_dir.join("config-xpui.ini");
        let has_program = |d: &Path| d.join("spotify").is_file();
        let spotify_dir = config_value(&config, "Setting", "spotify_path")
            .map(PathBuf::from)
            .map(expand_home)
            .filter(|d| has_program(d))
            .or_else(|| LINUX_SPOTIFY_DIRS.iter().map(PathBuf::from).find(|d| has_program(d)))
            .or_else(|| {
                // The per-user installs: Flatpak and Arch's `spotify-launcher` keep Spotify in the
                // person's own folder.
                [
                    ".local/share/flatpak/app/com.spotify.Client/current/active/files/extra/share/spotify",
                    ".local/share/flatpak/app/com.spotify.Client/x86_64/stable/active/files/extra/share/spotify",
                    ".local/share/spotify-launcher/install/usr/share/spotify",
                ]
                .iter()
                .map(|d| home_dir().join(d))
                .find(|d| has_program(d))
            })
            .unwrap_or_else(|| PathBuf::from(LINUX_SPOTIFY_DIRS[0]));
        let exe = spotify_dir.join("spotify");
        let apps = spotify_dir.join("Apps");
        let spotify = exe.is_file() || on_path("spotify").is_some();
        let patched = apps.join("xpui").is_dir() && !apps.join("xpui.spa").is_file() && config_value(&config, "Backup", "version").is_some();
        // Spicetify writes its record after Spotify's own files, so an older record means Spotify
        // was updated since (the package manager rewrote its program).
        let patch_current = patched && mtime(&exe).zip(mtime(&apps.join("xpui"))).is_none_or(|(exe, patched)| patched >= exe);
        Player {
            spotify_dir,
            spotify,
            store: false,
            spicetify: Some(home_dir().join(".spicetify").join("spicetify")).filter(|p| p.is_file()).or_else(|| on_path("spicetify")),
            marketplace: spicetify_dir.join("CustomApps").join("marketplace").join("index.js").is_file(),
            patched,
            patch_current,
        }
    }
}

#[cfg(not(windows))]
fn home_dir() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default()
}

/// `~/.config`, unless `XDG_CONFIG_HOME` says where it is.
#[cfg(not(windows))]
fn linux_config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home_dir().join(".config"))
}

/// Spicetify's `spotify_path` may start with `~`.
#[cfg(not(windows))]
fn expand_home(p: PathBuf) -> PathBuf {
    match p.strip_prefix("~") {
        Ok(rest) => home_dir().join(rest),
        Err(_) => p,
    }
}

#[cfg(not(windows))]
fn on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(name)).find(|c| c.is_file()))
}

/// Does everything the plan still needs, calling `step(i)` as each of `STEPS` starts.
/// Blocking (a first install downloads Spotify): run it on its own thread.
pub fn prepare(step: &dyn Fn(usize)) -> Result<Outcome, String> {
    #[cfg(not(windows))]
    {
        // On Linux the distribution installs Spotify and Spicetify, so there is nothing to download
        // here; the reason Tonebox cannot read the player is named instead.
        let _ = step;
        Err(LINUX_HINT.into())
    }
    #[cfg(windows)]
    {
        // 1. Spotify's normal desktop app.
        step(0);
        let mut p = Player::detect();
        if !p.spotify {
            install_spotify()?;
            p = Player::detect();
            if !p.spotify {
                return Err(format!("Spotify's installer finished, but Spotify.exe is not in {}.", p.spotify_dir.display()));
            }
        }

        // 2. Spicetify: its command, which Tonebox also uses to read the player.
        step(1);
        if p.spicetify.is_none() {
            install_spicetify()?;
            p = Player::detect();
            if p.spicetify.is_none() {
                return Err(format!("Spicetify's installer finished, but {SPICETIFY_EXE} is not in %LOCALAPPDATA%\\spicetify."));
            }
        }

        // 3. The patch. Spotify updates undo it, so this also runs after one.
        step(2);
        if !p.patch_current {
            run_spicetify(&p, &["backup", "apply"])?;
            p = Player::detect();
            if !p.patch_current {
                return Err(format!(
                    "Spicetify ran, but Spotify in {} still does not carry its patch. Start Spotify once, then try again.",
                    p.spotify_dir.display()
                ));
            }
        }

        // 4. The Marketplace, and apply it so it shows up in Spotify's sidebar.
        step(3);
        if !p.marketplace {
            install_marketplace()?;
            p = Player::detect();
            if !p.marketplace {
                return Err("The Marketplace was downloaded, but it is not in %APPDATA%\\spicetify\\CustomApps\\marketplace.".into());
            }
            run_spicetify(&p, &["apply"])?;
            p = Player::detect();
            if !p.patch_current {
                return Err("Adding the Marketplace made Spotify lose Spicetify's patch. Try again.".into());
            }
        }

        let mut warning = None;
        let message = if p.store {
            warning = Some("The Spotify app from the Microsoft Store is still on this PC. Spicetify cannot change that copy, so remove it if Spotify keeps opening without Tonebox's setup.".to_string());
            "Spotify, Spicetify, Spotify's patch and the Marketplace are ready. The Microsoft Store copy of Spotify is left alone."
        } else {
            "Spotify, Spicetify, Spotify's patch and the Marketplace are ready."
        };
        Ok(Outcome { message: message.into(), warning })
    }
}

// ----------------------------------------------------------------------------------- the parts

#[cfg(windows)]
fn install_spotify() -> Result<(), String> {
    let dir = std::env::temp_dir().join("tonebox-setup");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make {}: {e}", dir.display()))?;
    let setup = dir.join("SpotifySetup.exe");
    let _ = std::fs::remove_file(&setup);
    let script = format!(
        "$ProgressPreference = 'SilentlyContinue'; \
         [Net.ServicePointManager]::SecurityProtocol = 'Tls12'; \
         Invoke-WebRequest -UseBasicParsing -Uri '{SPOTIFY_SETUP_URL}' -OutFile {}",
        ps_path(&setup)
    );
    powershell(&script).map_err(|e| format!("Spotify's installer couldn't be downloaded: {e}"))?;
    let status = std::process::Command::new(&setup).arg("/silent").status().map_err(|e| format!("Spotify's installer couldn't be started: {e}"))?;
    if !status.success() {
        return Err(format!("Spotify's installer stopped ({status})."));
    }
    // It opens Spotify at the end. Spotify writes its `prefs` file on that first run, and Spicetify
    // needs that file, so wait for it before closing Spotify again.
    let appdata = env_path("APPDATA").join("Spotify");
    wait_for(&appdata.join("Spotify.exe"), Duration::from_secs(150))?;
    let _ = wait_for(&appdata.join("prefs"), Duration::from_secs(90));
    close_spotify();
    Ok(())
}

#[cfg(windows)]
fn install_spicetify() -> Result<(), String> {
    // Spicetify's own install.ps1 asks questions (fix an installation? install the Marketplace?),
    // so its files are fetched here instead, the same way that script fetches them.
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $ProgressPreference = 'SilentlyContinue'; \
         [Net.ServicePointManager]::SecurityProtocol = 'Tls12'; \
         $r = Invoke-RestMethod -UseBasicParsing -Uri '{SPICETIFY_LATEST}' -Headers @{{ 'User-Agent' = 'Tonebox' }}; \
         $v = ($r.tag_name -replace '^v', ''); \
         $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') {{ 'arm64' }} else {{ 'x64' }}; \
         $zip = Join-Path $env:TEMP 'tonebox-spicetify.zip'; \
         Invoke-WebRequest -UseBasicParsing -Uri \"https://github.com/spicetify/cli/releases/download/v$v/spicetify-$v-windows-$arch.zip\" -OutFile $zip; \
         $dir = Join-Path $env:LOCALAPPDATA 'spicetify'; \
         New-Item -ItemType Directory -Force -Path $dir | Out-Null; \
         Expand-Archive -Path $zip -DestinationPath $dir -Force; \
         Remove-Item -Path $zip -Force"
    );
    powershell(&script).map(|_| ()).map_err(|e| format!("Spicetify couldn't be installed: {e}"))
}

#[cfg(windows)]
fn install_marketplace() -> Result<(), String> {
    // The Marketplace ships as a zip that unpacks to one app folder. Its own install.ps1 asks
    // whether to replace the person's theme, so the folder is put in place here instead.
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         $ProgressPreference = 'SilentlyContinue'; \
         [Net.ServicePointManager]::SecurityProtocol = 'Tls12'; \
         $zip = Join-Path $env:TEMP 'tonebox-marketplace.zip'; \
         $tmp = Join-Path $env:TEMP 'tonebox-marketplace'; \
         $dest = Join-Path $env:APPDATA 'spicetify\\CustomApps\\marketplace'; \
         Invoke-WebRequest -UseBasicParsing -Uri '{MARKETPLACE_ZIP}' -OutFile $zip; \
         Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue; \
         Expand-Archive -Path $zip -DestinationPath $tmp -Force; \
         $app = Get-ChildItem -Path $tmp -Recurse -Filter 'index.js' -File | Select-Object -First 1; \
         if (-not $app) {{ throw 'The Marketplace zip has no index.js.' }}; \
         New-Item -ItemType Directory -Force -Path $dest | Out-Null; \
         Copy-Item -Path (Join-Path $app.Directory.FullName '*') -Destination $dest -Recurse -Force; \
         Remove-Item -Path $zip -Force; \
         Remove-Item -Path $tmp -Recurse -Force"
    );
    powershell(&script)?;
    // Tell Spicetify about the app (the two `config` calls are what its own script does).
    let cli = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("spicetify").join(SPICETIFY_EXE);
    run_command(&cli, &["config", "custom_apps", "marketplace", "-q"])?;
    Ok(())
}

/// Runs the spicetify command; Spotify has to be closed for a patch.
///
/// `-n` (no restart) is always passed: Spicetify would otherwise start Spotify itself, and its
/// window would appear on the person's screen in the middle of an update. Tonebox starts Spotify
/// itself, on its own invisible desktop.
#[cfg(windows)]
fn run_spicetify(p: &Player, args: &[&str]) -> Result<(), String> {
    let cli = p.spicetify.clone().ok_or_else(|| "Spicetify's command is not there.".to_string())?;
    close_spotify();
    let mut all: Vec<&str> = vec!["-n"];
    all.extend_from_slice(args);
    run_command(&cli, &all).map_err(|e| format!("Spicetify couldn't do `{}`: {e}", args.join(" ")))?;
    // Give Spotify's files a moment to settle before they are read again.
    std::thread::sleep(Duration::from_millis(800));
    Ok(())
}

#[cfg(windows)]
fn run_command(exe: &Path, args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Without this flag Windows opens a console window for every spicetify run, and the person
    // sees a terminal appear and vanish during an update.
    const NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new(exe).args(args).creation_flags(NO_WINDOW).output().map_err(|e| format!("{e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let mut text: Vec<String> = String::from_utf8_lossy(&out.stdout).lines().chain(String::from_utf8_lossy(&out.stderr).lines()).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    text.truncate(3);
    Err(if text.is_empty() { format!("{}", out.status) } else { text.join(" ") })
}

/// Asks Spotify to close, then makes sure it did: a patch needs it closed.
#[cfg(windows)]
fn close_spotify() {
    let _ = powershell(
        "Get-Process -Name Spotify -ErrorAction SilentlyContinue | ForEach-Object { $_.CloseMainWindow() | Out-Null }; \
         Start-Sleep -Milliseconds 1500; \
         Get-Process -Name Spotify -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue",
    );
}

#[cfg(windows)]
fn powershell(script: &str) -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    /// Windows' flag to start a console program without a window.
    const NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| format!("Couldn't run PowerShell: {e}"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
    Err(if line.is_empty() { "PowerShell stopped without a reason.".into() } else { line })
}

/// Text for a PowerShell single-quoted string.
#[cfg(windows)]
fn ps_path(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "''"))
}

#[cfg(windows)]
fn wait_for(path: &Path, limit: Duration) -> Result<(), String> {
    let t = Instant::now();
    while !path.exists() {
        if t.elapsed() > limit {
            return Err(format!("{} did not appear.", path.display()));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(())
}

// ------------------------------------------------------------------------------------ reading

fn env_path(name: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_default()
}

fn mtime(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

/// One value from Spicetify's config. `version` in `[Backup]` is the Spotify build its backup came
/// from; `spotify_path` in `[Setting]` is where Spotify is.
fn config_value(config: &Path, want_section: &str, want_key: &str) -> Option<String> {
    let text = std::fs::read_to_string(config).ok()?;
    let mut section = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_string();
            continue;
        }
        if section == want_section {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim() == want_key {
                    return Some(v.split(" ;").next().unwrap_or(v).trim().to_string()).filter(|v| !v.is_empty());
                }
            }
        }
    }
    None
}

/// A Microsoft Store copy of Spotify: its package folder in `%LOCALAPPDATA%\Packages`.
fn store_copy(local: &Path) -> bool {
    let Ok(dir) = std::fs::read_dir(local.join("Packages")) else { return false };
    dir.flatten().any(|e| e.file_name().to_string_lossy().starts_with("SpotifyAB.SpotifyMusic"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test.
    fn root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tonebox-player-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }

    /// A computer where everything is in place already.
    fn finished(appdata: &Path, local: &Path) {
        write(&appdata.join("Spotify").join("Spotify.exe"));
        write(&appdata.join("Spotify").join("Apps").join("xpui").join("index.js"));
        std::fs::create_dir_all(appdata.join("spicetify")).unwrap();
        std::fs::write(
            appdata.join("spicetify").join("config-xpui.ini"),
            "[Setting]\r\ncurrent_theme = TOVIE-Prism\r\n\r\n; DO NOT CHANGE!\r\n[Backup]\r\nversion = 1.3.13.2972.g6a2b09afd11e\r\nwith    = 2.46.7\r\n",
        )
        .unwrap();
        write(&appdata.join("spicetify").join("CustomApps").join("marketplace").join("index.js"));
        write(&local.join("spicetify").join("spicetify.exe"));
    }

    #[test]
    fn a_computer_without_spotify_gets_everything() {
        let (appdata, local) = (root("none-a"), root("none-l"));
        let p = Player::at(&appdata, &local);
        assert!(!p.spotify && !p.store);
        assert_eq!(p.plan(), vec![Task::Spotify, Task::Spicetify, Task::Patch, Task::Marketplace]);
        assert!(!p.ready());
        assert!(p.problem().unwrap().contains("not on this computer"));
    }

    #[test]
    fn a_store_copy_is_named_as_one() {
        let (appdata, local) = (root("store-a"), root("store-l"));
        write(&local.join("Packages").join("SpotifyAB.SpotifyMusic_zpdnekdrzrea0").join("LocalCache").join("x"));
        let p = Player::at(&appdata, &local);
        assert!(!p.spotify && p.store);
        assert_eq!(p.plan().first(), Some(&Task::Spotify));
        assert!(p.problem().unwrap().contains("Microsoft Store"));
    }

    #[test]
    fn a_patched_computer_is_left_alone() {
        let (appdata, local) = (root("done-a"), root("done-l"));
        finished(&appdata, &local);
        let p = Player::at(&appdata, &local);
        assert!(p.spotify && p.patched && p.patch_current && p.marketplace);
        assert!(p.plan().is_empty(), "nothing to do: {:?}", p.plan());
        assert!(p.ready());
        assert!(p.problem().is_none());
    }

    #[test]
    fn a_spotify_update_asks_for_the_patch_again() {
        let (appdata, local) = (root("stale-a"), root("stale-l"));
        finished(&appdata, &local);
        // Spotify writes its program after Spicetify wrote the patched files.
        std::thread::sleep(Duration::from_millis(1100));
        write(&appdata.join("Spotify").join("Spotify.exe"));
        let p = Player::at(&appdata, &local);
        assert!(p.patched && !p.patch_current);
        assert_eq!(p.plan(), vec![Task::Patch]);
        assert!(p.problem().unwrap().contains("updated"));
    }

    #[test]
    fn spotify_in_another_folder_is_found_through_spicetifys_config() {
        let (appdata, local) = (root("scoop-a"), root("scoop-l"));
        let scoop = appdata.join("scoop").join("apps").join("spotify").join("current");
        write(&scoop.join("Spotify.exe"));
        write(&scoop.join("Apps").join("xpui").join("index.js"));
        std::fs::create_dir_all(appdata.join("spicetify")).unwrap();
        std::fs::write(
            appdata.join("spicetify").join("config-xpui.ini"),
            format!("[Setting]\r\nspotify_path = {}\r\n\r\n[Backup]\r\nversion = 1.2.3\r\n", scoop.display()),
        )
        .unwrap();
        write(&appdata.join("spicetify").join("CustomApps").join("marketplace").join("index.js"));
        write(&local.join("spicetify").join("spicetify.exe"));
        let p = Player::at(&appdata, &local);
        assert_eq!(p.spotify_dir, scoop);
        assert!(p.patch_current, "nothing to patch: {:?}", p.plan());
        assert!(p.ready());
    }

    #[test]
    fn an_unpatched_spotify_is_not_ready() {
        let (appdata, local) = (root("plain-a"), root("plain-l"));
        write(&appdata.join("Spotify").join("Spotify.exe"));
        write(&appdata.join("Spotify").join("Apps").join("xpui.spa"));
        write(&local.join("spicetify").join("spicetify.exe"));
        let p = Player::at(&appdata, &local);
        assert!(p.spotify && p.spicetify.is_some() && !p.patched);
        assert_eq!(p.plan(), vec![Task::Patch, Task::Marketplace]);
        assert!(p.problem().unwrap().contains("not patched"));
    }
}
